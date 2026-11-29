//! Zero-copy lock-free audio capture (`rtrb` + `cpal`) + Energy VAD + Offline Spanish STT (`whisper-rs` Metal).

pub mod capture;
pub mod error;
pub mod ring;
pub mod stt;
pub mod vad;

pub use capture::{ExternalAudioPipeline, LiveMicHandle};
pub use error::AudioSttError;
pub use ring::{create_audio_ring, AudioRingConsumer, AudioRingProducer, TARGET_SAMPLE_RATE};
pub use stt::{MockStt, SttEngine, SttTranscript};
#[cfg(feature = "whisper")]
pub use stt::WhisperStt;
pub use vad::{EnergyVad, VadConfig, VadSegment};
