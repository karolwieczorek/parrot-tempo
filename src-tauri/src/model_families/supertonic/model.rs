//! Supertonic 3 inference: four ONNX sessions (duration predictor, text
//! encoder, flow-matching vector estimator, vocoder) and the preset voices.
//!
//! Ported from `rust/src/helper.rs` of Supertone's Supertonic example
//! (<https://github.com/supertone-oss-archive/supertonic>, MIT License,
//! Copyright (c) 2025 Supertone Inc.), without its text chunker, its batch
//! mode and its speed control: one sentence at a time, at the model's own
//! pace.

use std::path::{Path, PathBuf};

use ndarray::{Array1, Array2, Array3, Ix3};
use ort::inputs;
use ort::session::Session;
use ort::value::TensorRef;
use serde::Deserialize;

use super::text::{model_language, UnicodeIndexer};

/// The preset voices, in the order they are listed. Each reads every language.
pub const VOICES: &[&str] = &["F1", "F2", "F3", "F4", "F5", "M1", "M2", "M3", "M4", "M5"];

/// Denoising steps of the vector estimator. Upstream's default.
const DENOISING_STEPS: usize = 8;

#[derive(thiserror::Error, Debug)]
pub enum SupertonicError {
    #[error("ONNX runtime error: {0}")]
    Ort(#[from] ort::Error),
    #[error("Array shape error: {0}")]
    Shape(#[from] ndarray::ShapeError),
    #[error(
        "Couldn't read {path}: {source}. Download Supertonic again in Settings \u{2192} Models."
    )]
    File {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("Couldn't parse {path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("No voice styles found in {0}")]
    NoVoices(PathBuf),
    #[error("Voice '{0}' isn't one of Supertonic's voices")]
    VoiceNotFound(String),
    #[error("Supertonic doesn't read the language '{0}'")]
    UnsupportedLanguage(String),
    #[error("The model returned no {0}")]
    MissingOutput(&'static str),
}

impl SupertonicError {
    pub fn file(path: &Path, source: std::io::Error) -> Self {
        Self::File {
            path: path.to_path_buf(),
            source,
        }
    }

    pub fn parse(path: &Path, error: impl std::fmt::Display) -> Self {
        Self::Parse {
            path: path.to_path_buf(),
            message: error.to_string(),
        }
    }
}

/// The parts of `tts.json` inference needs.
#[derive(Deserialize)]
struct Config {
    ae: AutoencoderConfig,
    ttl: TextToLatentConfig,
}

#[derive(Deserialize)]
struct AutoencoderConfig {
    sample_rate: u32,
    base_chunk_size: usize,
}

#[derive(Deserialize)]
struct TextToLatentConfig {
    chunk_compress_factor: usize,
    latent_dim: usize,
}

/// A voice style file: `voice_styles/F1.json`.
#[derive(Deserialize)]
struct VoiceStyleFile {
    style_ttl: StyleComponent,
    style_dp: StyleComponent,
}

#[derive(Deserialize)]
struct StyleComponent {
    data: Vec<Vec<Vec<f32>>>,
    dims: Vec<usize>,
}

impl StyleComponent {
    fn into_array(self, path: &Path) -> Result<Array3<f32>, SupertonicError> {
        let &[batch, rows, columns] = self.dims.as_slice() else {
            return Err(SupertonicError::parse(path, "a style isn't 3-dimensional"));
        };
        let flat: Vec<f32> = self.data.into_iter().flatten().flatten().collect();
        if batch != 1 {
            return Err(SupertonicError::parse(path, "a style holds several voices"));
        }
        Array3::from_shape_vec((batch, rows, columns), flat)
            .map_err(|e| SupertonicError::parse(path, e))
    }
}

/// One voice: its style for the text-to-latent models and for the duration
/// predictor.
struct Voice {
    name: String,
    ttl: Array3<f32>,
    dp: Array3<f32>,
}

impl Voice {
    fn load(name: &str, path: &Path) -> Result<Self, SupertonicError> {
        let json = std::fs::read(path).map_err(|e| SupertonicError::file(path, e))?;
        let file: VoiceStyleFile =
            serde_json::from_slice(&json).map_err(|e| SupertonicError::parse(path, e))?;
        Ok(Self {
            name: name.to_string(),
            ttl: file.style_ttl.into_array(path)?,
            dp: file.style_dp.into_array(path)?,
        })
    }
}

pub struct SupertonicModel {
    indexer: UnicodeIndexer,
    duration_predictor: Session,
    text_encoder: Session,
    vector_estimator: Session,
    vocoder: Session,
    voices: Vec<Voice>,
    sample_rate: u32,
    /// Audio samples one latent frame decodes to.
    samples_per_latent: usize,
    latent_channels: usize,
}

impl SupertonicModel {
    /// Loads the model from its folder, laid out as in the Hugging Face
    /// repository (`onnx/*.onnx`, `onnx/*.json`, `voice_styles/*.json`) or
    /// with every file directly in the folder.
    pub fn load(model_dir: &Path) -> Result<Self, SupertonicError> {
        let onnx = |name: &str| find_file(model_dir, "onnx", name);
        log::info!("Loading Supertonic model from {}", model_dir.display());

        let config_path = onnx("tts.json");
        let config_json =
            std::fs::read(&config_path).map_err(|e| SupertonicError::file(&config_path, e))?;
        let config: Config = serde_json::from_slice(&config_json)
            .map_err(|e| SupertonicError::parse(&config_path, e))?;

        let session = |name: &str| {
            let path = onnx(name);
            if !path.is_file() {
                return Err(SupertonicError::file(
                    &path,
                    std::io::ErrorKind::NotFound.into(),
                ));
            }
            Ok(crate::model_families::onnx::cpu_session(&path)?)
        };

        let mut voices = Vec::new();
        for name in VOICES {
            let path = find_file(model_dir, "voice_styles", &format!("{name}.json"));
            if path.is_file() {
                voices.push(Voice::load(name, &path)?);
            }
        }
        if voices.is_empty() {
            return Err(SupertonicError::NoVoices(model_dir.to_path_buf()));
        }

        Ok(Self {
            indexer: UnicodeIndexer::load(&onnx("unicode_indexer.json"))?,
            duration_predictor: session("duration_predictor.onnx")?,
            text_encoder: session("text_encoder.onnx")?,
            vector_estimator: session("vector_estimator.onnx")?,
            vocoder: session("vocoder.onnx")?,
            voices,
            sample_rate: config.ae.sample_rate,
            samples_per_latent: (config.ae.base_chunk_size * config.ttl.chunk_compress_factor)
                .max(1),
            latent_channels: config.ttl.latent_dim * config.ttl.chunk_compress_factor,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn list_voices(&self) -> Vec<String> {
        self.voices.iter().map(|v| v.name.clone()).collect()
    }

    /// Synthesizes `text` in `language` (a code such as "pl" or "en-US") at
    /// the model's own pace. Text with nothing to say gives no audio.
    pub fn synthesize(
        &mut self,
        text: &str,
        voice_name: &str,
        language: &str,
    ) -> Result<Vec<f32>, SupertonicError> {
        let language = model_language(language)
            .ok_or_else(|| SupertonicError::UnsupportedLanguage(language.to_string()))?;
        let voice = self
            .voices
            .iter()
            .find(|v| v.name.eq_ignore_ascii_case(voice_name))
            .ok_or_else(|| SupertonicError::VoiceNotFound(voice_name.to_string()))?;

        let ids = self.indexer.encode(text, language);
        if ids.is_empty() {
            log::warn!(
                "Nothing for Supertonic to say in a text of {} chars",
                text.chars().count()
            );
            return Ok(Vec::new());
        }
        // The same sentence in the same voice always sounds the same.
        let mut noise = Noise::seeded(&ids, &voice.name);

        let text_len = ids.len();
        let text_ids = Array2::from_shape_vec((1, text_len), ids)?;
        let text_mask = Array3::<f32>::ones((1, 1, text_len));

        let duration_secs = {
            let outputs = self.duration_predictor.run(inputs![
                "text_ids" => TensorRef::from_array_view(text_ids.view())?,
                "style_dp" => TensorRef::from_array_view(voice.dp.view())?,
                "text_mask" => TensorRef::from_array_view(text_mask.view())?,
            ])?;
            let duration = outputs
                .get("duration")
                .ok_or(SupertonicError::MissingOutput("duration"))?
                .try_extract_array::<f32>()?;
            duration.iter().next().copied().unwrap_or(0.0)
        };
        let wav_len = (duration_secs.max(0.0) * self.sample_rate as f32) as usize;
        if wav_len == 0 {
            return Ok(Vec::new());
        }

        let text_emb = {
            let outputs = self.text_encoder.run(inputs![
                "text_ids" => TensorRef::from_array_view(text_ids.view())?,
                "style_ttl" => TensorRef::from_array_view(voice.ttl.view())?,
                "text_mask" => TensorRef::from_array_view(text_mask.view())?,
            ])?;
            outputs
                .get("text_emb")
                .ok_or(SupertonicError::MissingOutput("text_emb"))?
                .try_extract_array::<f32>()?
                .to_owned()
        };

        // Flow matching: start from noise and denoise it step by step.
        let latent_len = wav_len.div_ceil(self.samples_per_latent);
        let mut latent =
            Array3::from_shape_fn((1, self.latent_channels, latent_len), |_| noise.next());
        let latent_mask = Array3::<f32>::ones((1, 1, latent_len));
        let total_step = Array1::from_elem(1, DENOISING_STEPS as f32);
        for step in 0..DENOISING_STEPS {
            let current_step = Array1::from_elem(1, step as f32);
            let outputs = self.vector_estimator.run(inputs![
                "noisy_latent" => TensorRef::from_array_view(latent.view())?,
                "text_emb" => TensorRef::from_array_view(text_emb.view())?,
                "style_ttl" => TensorRef::from_array_view(voice.ttl.view())?,
                "latent_mask" => TensorRef::from_array_view(latent_mask.view())?,
                "text_mask" => TensorRef::from_array_view(text_mask.view())?,
                "current_step" => TensorRef::from_array_view(current_step.view())?,
                "total_step" => TensorRef::from_array_view(total_step.view())?,
            ])?;
            let denoised = outputs
                .get("denoised_latent")
                .ok_or(SupertonicError::MissingOutput("denoised_latent"))?
                .try_extract_array::<f32>()?
                .to_owned()
                .into_dimensionality::<Ix3>()?;
            drop(outputs);
            latent = denoised;
        }

        let outputs = self.vocoder.run(inputs![
            "latent" => TensorRef::from_array_view(latent.view())?,
        ])?;
        let wav = outputs
            .get("wav_tts")
            .ok_or(SupertonicError::MissingOutput("wav_tts"))?
            .try_extract_array::<f32>()?;
        // The vocoder decodes whole latent frames; the predicted duration
        // says where the speech ends.
        Ok(wav.iter().take(wav_len).copied().collect())
    }
}

/// `dir/subdir/name` as the Hugging Face repository has it, or `dir/name`
/// when the files were downloaded without their folders.
fn find_file(dir: &Path, subdir: &str, name: &str) -> PathBuf {
    let nested = dir.join(subdir).join(name);
    if nested.is_file() {
        nested
    } else {
        let flat = dir.join(name);
        if flat.is_file() {
            flat
        } else {
            nested
        }
    }
}

/// Standard normal noise for the starting latent, seeded by what is said, so
/// reading a sentence again (after a seek or a speed change) gives the same
/// audio. A SplitMix64 generator with the Box-Muller transform.
struct Noise {
    state: u64,
    spare: Option<f32>,
}

impl Noise {
    fn seeded(ids: &[i64], voice: &str) -> Self {
        // FNV-1a over the token ids and the voice name.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let bytes = ids
            .iter()
            .flat_map(|id| id.to_le_bytes())
            .chain(voice.bytes());
        for byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        Self {
            state: hash,
            spare: None,
        }
    }

    /// A uniform number in (0, 1].
    fn uniform(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        ((z >> 11) as f64 + 1.0) / (1u64 << 53) as f64
    }

    fn next(&mut self) -> f32 {
        if let Some(spare) = self.spare.take() {
            return spare;
        }
        let radius = (-2.0 * self.uniform().ln()).sqrt();
        let angle = std::f64::consts::TAU * self.uniform();
        self.spare = Some((radius * angle.sin()) as f32);
        (radius * angle.cos()) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_standard_normal() {
        let mut noise = Noise::seeded(&[1, 2, 3], "F1");
        let samples: Vec<f32> = (0..100_000).map(|_| noise.next()).collect();
        let mean = samples.iter().sum::<f32>() / samples.len() as f32;
        let variance =
            samples.iter().map(|s| (s - mean).powi(2)).sum::<f32>() / samples.len() as f32;
        assert!(mean.abs() < 0.02, "mean {mean}");
        assert!((variance - 1.0).abs() < 0.03, "variance {variance}");
        assert!(samples.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn noise_depends_only_on_text_and_voice() {
        let draw = |ids: &[i64], voice: &str| {
            let mut noise = Noise::seeded(ids, voice);
            (0..8).map(|_| noise.next()).collect::<Vec<_>>()
        };
        assert_eq!(draw(&[1, 2, 3], "F1"), draw(&[1, 2, 3], "F1"));
        assert_ne!(draw(&[1, 2, 3], "F1"), draw(&[1, 2, 4], "F1"));
        assert_ne!(draw(&[1, 2, 3], "F1"), draw(&[1, 2, 3], "M1"));
    }

    #[test]
    fn finds_files_nested_or_flat() {
        let dir =
            std::env::temp_dir().join(format!("parrot-supertonic-find-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("onnx")).unwrap();
        std::fs::write(dir.join("onnx").join("tts.json"), b"{}").unwrap();
        std::fs::write(dir.join("F1.json"), b"{}").unwrap();

        let nested = find_file(&dir, "onnx", "tts.json");
        let flat = find_file(&dir, "voice_styles", "F1.json");
        let missing = find_file(&dir, "onnx", "vocoder.onnx");
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(nested, dir.join("onnx").join("tts.json"));
        assert_eq!(flat, dir.join("F1.json"));
        assert_eq!(missing, dir.join("onnx").join("vocoder.onnx"));
    }
}
