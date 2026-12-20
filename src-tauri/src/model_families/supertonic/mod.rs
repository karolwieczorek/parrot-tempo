//! Supertonic 3: an ONNX model that reads raw text in 31 languages with ten
//! preset voices (F1 to F5, M1 to M5), each of which speaks every language.
//! Its files are listed in the model catalog (`managers/model.rs`).

mod model;
pub mod text;

use super::audio::time_stretch;
use super::{LoadContext, ModelFamily, SpeechEngine, SynthesisResult};
use crate::managers::model::EngineType;
use model::SupertonicModel;

pub struct Supertonic;

impl ModelFamily for Supertonic {
    fn engine_type(&self) -> EngineType {
        EngineType::Supertonic
    }

    fn load(&self, ctx: &LoadContext) -> Result<Box<dyn SpeechEngine>, String> {
        let model = SupertonicModel::load(ctx.model_dir).map_err(|e| e.to_string())?;
        Ok(Box::new(SupertonicEngine { model }))
    }
}

/// A loaded Supertonic model, ready to synthesize.
struct SupertonicEngine {
    model: SupertonicModel,
}

impl SpeechEngine for SupertonicEngine {
    fn list_voices(&self) -> Vec<String> {
        self.model.list_voices()
    }

    fn synthesize(
        &mut self,
        text: &str,
        voice: &str,
        language: &str,
        speed: f32,
    ) -> Result<SynthesisResult, String> {
        // Like Kokoro, Supertonic renders at its own pace and other speeds
        // are time-stretched, so a speed change sounds the same in both.
        let sample_rate = self.model.sample_rate();
        let mut samples = self
            .model
            .synthesize(text, voice, language)
            .map_err(|e| e.to_string())?;
        if speed != 1.0 {
            samples = time_stretch(samples, speed, sample_rate).map_err(|e| e.to_string())?;
        }
        Ok(SynthesisResult {
            samples,
            sample_rate,
        })
    }
}

#[cfg(test)]
mod tests {
    //! These need the model files, which aren't in the repository, so they
    //! only run when asked for:
    //!
    //! ```text
    //! SUPERTONIC_MODEL_DIR=D:\Projects\supertonic-test-model \
    //!   cargo test --release supertonic -- --ignored --nocapture
    //! ```
    //!
    //! `SUPERTONIC_OUT_DIR` says where the WAV files go (default: `samples`
    //! in the model folder).

    use super::*;
    use std::path::PathBuf;
    use std::time::Instant;

    const SENTENCES: &[(&str, &str)] = &[
        (
            "en",
            "This morning I took a walk in the park, and the sound of the birds was so pleasant that I stopped for a long time just to listen.",
        ),
        (
            "pl",
            "Dziś rano poszedłem na spacer do parku, a śpiew ptaków był tak przyjemny, że zatrzymałem się na dłuższą chwilę, żeby posłuchać.",
        ),
        (
            "de",
            "Heute Morgen bin ich im Park spazieren gegangen, und der Gesang der Vögel war so schön, dass ich lange stehen blieb, um zuzuhören.",
        ),
        (
            "ru",
            "Сегодня утром я гулял в парке, и пение птиц было таким приятным, что я надолго остановился, чтобы просто послушать.",
        ),
    ];

    fn load() -> Option<(Box<dyn SpeechEngine>, PathBuf)> {
        let dir = PathBuf::from(std::env::var_os("SUPERTONIC_MODEL_DIR")?);
        let engine = Supertonic
            .load(&LoadContext {
                model_dir: &dir,
                espeak_bin: None,
                espeak_data: None,
            })
            .expect("the model loads");
        Some((engine, dir))
    }

    fn write_wav(path: &std::path::Path, audio: &SynthesisResult) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: audio.sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for sample in &audio.samples {
            writer
                .write_sample((sample.clamp(-1.0, 1.0) * 32767.0) as i16)
                .unwrap();
        }
        writer.finalize().unwrap();
    }

    #[test]
    #[ignore = "needs the Supertonic model files (SUPERTONIC_MODEL_DIR)"]
    fn synthesizes_test_languages_to_wav() {
        let Some((mut engine, model_dir)) = load() else {
            panic!("set SUPERTONIC_MODEL_DIR to the model folder");
        };
        let out_dir = std::env::var_os("SUPERTONIC_OUT_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| model_dir.join("samples"));
        std::fs::create_dir_all(&out_dir).unwrap();
        assert_eq!(engine.list_voices(), model::VOICES);

        // The first call pays for ONNX Runtime's one-time setup.
        engine.synthesize("Hello.", "F1", "en", 1.0).unwrap();

        for (language, text) in SENTENCES {
            let (mut synth_secs, mut audio_secs) = (0.0, 0.0);
            for voice in ["F1", "M1"] {
                let started = Instant::now();
                let audio = engine.synthesize(text, voice, language, 1.0).unwrap();
                synth_secs += started.elapsed().as_secs_f32();
                audio_secs += audio.samples.len() as f32 / audio.sample_rate as f32;

                assert_eq!(audio.sample_rate, 44_100);
                let seconds = audio.samples.len() as f32 / 44_100.0;
                assert!(
                    (3.0..30.0).contains(&seconds),
                    "{language} {voice}: {seconds}s"
                );
                let peak = audio.samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(
                    peak > 0.05 && peak.is_finite(),
                    "{language} {voice}: peak {peak}"
                );

                let path = out_dir.join(format!("{language}_{voice}.wav"));
                write_wav(&path, &audio);
                println!("wrote {}", path.display());
            }
            println!(
                "{language}: {audio_secs:.2}s audio in {synth_secs:.2}s, rtf={:.3}",
                synth_secs / audio_secs
            );
        }
    }

    #[test]
    #[ignore = "needs the Supertonic model files (SUPERTONIC_MODEL_DIR)"]
    fn speed_stretches_and_markup_is_not_obeyed() {
        let Some((mut engine, _)) = load() else {
            panic!("set SUPERTONIC_MODEL_DIR to the model folder");
        };
        let text = "The quick brown fox jumps over the lazy dog.";
        let normal = engine.synthesize(text, "F2", "en-US", 1.0).unwrap();
        let again = engine.synthesize(text, "F2", "en-US", 1.0).unwrap();
        assert_eq!(
            normal.samples, again.samples,
            "the same text sounds the same"
        );

        let fast = engine.synthesize(text, "F2", "en-US", 2.0).unwrap();
        let ratio = normal.samples.len() as f32 / fast.samples.len() as f32;
        assert!((ratio - 2.0).abs() < 0.1, "2x is {ratio}x shorter");

        assert!(engine
            .synthesize("", "F2", "en", 1.0)
            .unwrap()
            .samples
            .is_empty());
        assert!(engine.synthesize(text, "F2", "zh", 1.0).is_err());
        assert!(engine.synthesize(text, "af_heart", "en", 1.0).is_err());
    }
}
