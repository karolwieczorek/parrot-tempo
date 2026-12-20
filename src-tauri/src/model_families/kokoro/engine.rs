use std::path::Path;

use super::model::{KokoroError, KokoroModel, SAMPLE_RATE};
use super::phonemizer::EspeakConfig;
use crate::model_families::audio::time_stretch;
use crate::model_families::{SpeechEngine, SynthesisResult};

/// A loaded Kokoro model, ready to synthesize.
pub struct KokoroEngine {
    model: KokoroModel,
    espeak: EspeakConfig,
}

impl KokoroEngine {
    pub fn load(model_dir: &Path, espeak: EspeakConfig) -> Result<Self, KokoroError> {
        Ok(Self {
            model: KokoroModel::load(model_dir)?,
            espeak,
        })
    }
}

impl SpeechEngine for KokoroEngine {
    fn list_voices(&self) -> Vec<String> {
        self.model
            .list_voices()
            .into_iter()
            .map(String::from)
            .collect()
    }

    fn default_voice(&self) -> String {
        "af_heart".to_string()
    }

    fn synthesize(
        &mut self,
        text: &str,
        voice: &str,
        // The voice implies the language.
        _language: &str,
        speed: f32,
    ) -> Result<SynthesisResult, String> {
        // Kokoro renders at 1.0 and other speeds are time-stretched, because
        // Kokoro's own speed control distorts phoneme timing.
        let mut samples = self
            .model
            .synthesize_text(text, voice, 1.0, &self.espeak)
            .map_err(|e| e.to_string())?;
        if speed != 1.0 {
            samples = time_stretch(samples, speed, SAMPLE_RATE).map_err(|e| e.to_string())?;
        }
        Ok(SynthesisResult {
            samples,
            sample_rate: SAMPLE_RATE,
        })
    }
}
