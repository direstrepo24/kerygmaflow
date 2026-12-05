//! Pluggable 100% offline Spanish STT engine (`WhisperStt` with Metal GPU + `MockStt` for tests).

use crate::error::AudioSttError;

#[derive(Debug, Clone, PartialEq)]
pub struct SttTranscript {
    pub text: String,
    pub confidence: f32,
}

pub trait SttEngine: Send {
    fn transcribe(&mut self, samples_16khz: &[f32]) -> Result<Option<SttTranscript>, AudioSttError>;
}

/// Deterministic mock STT backend for ODD unit tests without model files or mic hardware.
pub struct MockStt {
    responses: Vec<String>,
    cursor: usize,
}

impl MockStt {
    pub fn new(responses: Vec<String>) -> Self {
        Self {
            responses,
            cursor: 0,
        }
    }
}

impl SttEngine for MockStt {
    fn transcribe(&mut self, samples_16khz: &[f32]) -> Result<Option<SttTranscript>, AudioSttError> {
        if samples_16khz.is_empty() || self.cursor >= self.responses.len() {
            return Ok(None);
        }
        let text = self.responses[self.cursor].clone();
        self.cursor += 1;
        Ok(Some(SttTranscript {
            text,
            confidence: 0.95,
        }))
    }
}

#[cfg(feature = "whisper")]
pub struct WhisperStt {
    _ctx: whisper_rs::WhisperContext,
    state: whisper_rs::WhisperState,
}

#[cfg(feature = "whisper")]
impl WhisperStt {
    pub fn load(model_path: &str) -> Result<Self, AudioSttError> {
        if !std::path::Path::new(model_path).exists() {
            return Err(AudioSttError::ModelNotFound(model_path.to_string()));
        }
        let params = whisper_rs::WhisperContextParameters::default();
        let ctx = whisper_rs::WhisperContext::new_with_params(model_path, params)
            .map_err(|e| AudioSttError::SttError(e.to_string()))?;
        let state = ctx
            .create_state()
            .map_err(|e| AudioSttError::SttError(e.to_string()))?;
        Ok(Self { _ctx: ctx, state })
    }
}

#[cfg(feature = "whisper")]
impl SttEngine for WhisperStt {
    fn transcribe(&mut self, samples_16khz: &[f32]) -> Result<Option<SttTranscript>, AudioSttError> {
        if samples_16khz.len() < 3_200 {
            return Ok(None);
        }

        // Whisper requires >= 1000 ms (16,000 samples at 16 kHz); zero-pad short utterances
        // so concise phrases like "Salmo 23:1" or single keywords are never dropped.
        const MIN_WHISPER_SAMPLES: usize = 16_800;
        let padded_buf;
        let input_samples: &[f32] = if samples_16khz.len() < MIN_WHISPER_SAMPLES {
            padded_buf = {
                let mut v = Vec::with_capacity(MIN_WHISPER_SAMPLES);
                v.extend_from_slice(samples_16khz);
                v.resize(MIN_WHISPER_SAMPLES, 0.0);
                v
            };
            &padded_buf
        } else {
            samples_16khz
        };

        let state = &mut self.state;

        let mut params = whisper_rs::FullParams::new(whisper_rs::SamplingStrategy::Greedy {
            best_of: 1,
        });
        params.set_n_threads(4);
        params.set_language(Some("es"));
        params.set_translate(false);
        params.set_no_context(true);
        params.set_single_segment(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_initial_prompt(
            "Adelante, siguiente, atrás, anterior, diapositiva siguiente, diapositiva anterior, volver a la diapositiva, volvamos a la diapositiva. La Biblia, la Escritura dice, escrito está, Génesis, Éxodo, Josué, Rut, Reyes, Nehemías, Job, Salmos, Proverbios, Eclesiastés, Isaías, Daniel, Mateo, Marcos, Lucas, Juan, Hechos, Romanos, Corintios, Gálatas, Efesios, Filipenses, Colosenses, Tesalonicenses, Timoteo, Tito, Filemón, Hebreos, Santiago, Pedro, Judas, Apocalipsis.",
        );

        state
            .full(params, input_samples)
            .map_err(|e| AudioSttError::SttError(e.to_string()))?;

        let num_segments = state
            .full_n_segments()
            .map_err(|e| AudioSttError::SttError(e.to_string()))?;

        let mut combined = String::new();
        for i in 0..num_segments {
            if let Ok(seg) = state.full_get_segment_text(i) {
                let trimmed = seg.trim();
                if !trimmed.is_empty() && !is_whisper_artifact(trimmed) {
                    if !combined.is_empty() {
                        combined.push(' ');
                    }
                    combined.push_str(trimmed);
                }
            }
        }

        if combined.is_empty() {
            Ok(None)
        } else {
            Ok(Some(SttTranscript {
                text: combined,
                confidence: 0.90,
            }))
        }
    }
}

#[cfg(feature = "whisper")]
fn is_whisper_artifact(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    (s.starts_with('[') && s.ends_with(']'))
        || (s.starts_with('(') && s.ends_with(')'))
        || lower == "gracias."
        || lower == "¡gracias!"
        || lower == "gracias"
        || lower == "..."
        || lower.contains("subtítulos realizados")
}
