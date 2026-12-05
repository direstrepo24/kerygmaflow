//! Lightweight deterministic Energy VAD for streaming speech segmentation at 16 kHz.

#[derive(Debug, Clone, Copy)]
pub struct VadConfig {
    /// Frame size in samples (320 = 20ms at 16 kHz).
    pub frame_samples: usize,
    /// RMS threshold above which a frame is considered active speech.
    pub speech_rms_threshold: f32,
    /// Consecutive silent frames required to close a spoken utterance (~440ms = 22 frames).
    pub silence_hangover_frames: usize,
    /// Minimum samples before emitting an utterance (~360ms = 5_760 samples).
    pub min_utterance_samples: usize,
    /// Maximum utterance length before forced flush (5s = 80_000 samples).
    pub max_utterance_samples: usize,
    /// Emit a streaming partial snapshot every N new samples during continuous speech (~1.6s).
    pub partial_emit_interval_samples: usize,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            frame_samples: 320,
            speech_rms_threshold: 0.014,
            silence_hangover_frames: 15,
            min_utterance_samples: 4_800,
            max_utterance_samples: 64_000,
            // Only emit complete utterances (on natural breath pause or 4.0s flush)
            // to avoid re-transcribing partial fragments 6x and spamming Gemma 3 1B.
            partial_emit_interval_samples: usize::MAX,
        }
    }
}

#[derive(Debug, Clone)]
pub struct VadSegment {
    pub samples: Vec<f32>,
    pub is_final: bool,
}

pub struct EnergyVad {
    cfg: VadConfig,
    in_speech: bool,
    silent_frames: usize,
    buffer: Vec<f32>,
    /// 200 ms pre-roll ring so initial syllables ("a-trás", "a-delante", "si-guiente") are never clipped.
    pre_roll: std::collections::VecDeque<f32>,
    samples_since_last_partial: usize,
    last_rms: f32,
}

impl EnergyVad {
    pub fn new(cfg: VadConfig) -> Self {
        Self {
            cfg,
            in_speech: false,
            silent_frames: 0,
            buffer: Vec::with_capacity(cfg.max_utterance_samples),
            pre_roll: std::collections::VecDeque::with_capacity(3_200),
            samples_since_last_partial: 0,
            last_rms: 0.0,
        }
    }

    pub fn last_rms(&self) -> f32 {
        self.last_rms
    }

    /// Feeds 16 kHz mono samples and returns any ready speech segments (partial or final).
    pub fn push_samples(&mut self, samples: &[f32]) -> Vec<VadSegment> {
        const PRE_ROLL_MAX: usize = 3_200; // 200 ms at 16 kHz
        let mut emitted = Vec::new();
        for frame in samples.chunks(self.cfg.frame_samples) {
            if frame.is_empty() {
                continue;
            }
            let rms = compute_rms(frame);
            self.last_rms = rms;
            let is_voice = rms >= self.cfg.speech_rms_threshold;

            if is_voice {
                if !self.in_speech {
                    self.in_speech = true;
                    // Prepend 200ms pre-roll so the attack of short commands is preserved
                    self.buffer.extend(self.pre_roll.iter().copied());
                    self.pre_roll.clear();
                }
                self.silent_frames = 0;
                self.buffer.extend_from_slice(frame);
                self.samples_since_last_partial += frame.len();

                if self.buffer.len() >= self.cfg.max_utterance_samples {
                    emitted.push(VadSegment {
                        samples: std::mem::take(&mut self.buffer),
                        is_final: true,
                    });
                    self.in_speech = false;
                    self.silent_frames = 0;
                    self.samples_since_last_partial = 0;
                } else if self.samples_since_last_partial >= self.cfg.partial_emit_interval_samples
                    && self.buffer.len() >= self.cfg.min_utterance_samples
                {
                    emitted.push(VadSegment {
                        samples: self.buffer.clone(),
                        is_final: false,
                    });
                    self.samples_since_last_partial = 0;
                }
            } else if self.in_speech {
                self.silent_frames += 1;
                self.buffer.extend_from_slice(frame);

                if self.silent_frames >= self.cfg.silence_hangover_frames {
                    if self.buffer.len() >= self.cfg.min_utterance_samples {
                        emitted.push(VadSegment {
                            samples: std::mem::take(&mut self.buffer),
                            is_final: true,
                        });
                    } else {
                        self.buffer.clear();
                    }
                    self.in_speech = false;
                    self.silent_frames = 0;
                    self.samples_since_last_partial = 0;
                }
            } else {
                // Keep rolling 200ms pre-roll while idle
                for &s in frame {
                    if self.pre_roll.len() >= PRE_ROLL_MAX {
                        self.pre_roll.pop_front();
                    }
                    self.pre_roll.push_back(s);
                }
            }
        }
        emitted
    }
}

#[inline]
pub fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    (sum_sq / (samples.len() as f32)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_speech_and_emits_on_silence_hangover() {
        let mut vad = EnergyVad::new(VadConfig::default());
        // 0.6s of voice (9600 samples) followed by 0.5s of silence (8000 samples)
        let mut audio = vec![0.12f32; 9_600];
        audio.extend(vec![0.001f32; 8_000]);

        let segs = vad.push_samples(&audio);
        assert_eq!(segs.len(), 1);
        assert!(segs[0].is_final);
        assert!(segs[0].samples.len() >= 9_600);
    }
}
