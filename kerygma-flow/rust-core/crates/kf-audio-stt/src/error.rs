use thiserror::Error;

#[derive(Debug, Error)]
pub enum AudioSttError {
    #[error("No default audio input device available")]
    NoInputDevice,
    #[error("Audio device error: {0}")]
    AudioDevice(String),
    #[error("STT model not found at: {0}")]
    ModelNotFound(String),
    #[error("STT inference error: {0}")]
    SttError(String),
}
