//! Native microphone capture (`cpal` CoreAudio) -> lock-free `rtrb` -> `EnergyVad` -> `SttEngine`.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream};

use crate::error::AudioSttError;
use crate::ring::{create_audio_ring, DEFAULT_RING_CAPACITY};
use crate::stt::{SttEngine, SttTranscript};
use crate::vad::{EnergyVad, VadConfig};

/// Handle owning the live microphone stream and dedicated STT worker thread.
pub struct LiveMicHandle {
    running: Arc<AtomicBool>,
    rms_bits: Arc<AtomicU32>,
    _stream: Stream,
    worker: Option<JoinHandle<()>>,
}

// SAFETY: `cpal::Stream` is only dropped when `LiveMicHandle` is stopped/dropped behind a Mutex.
unsafe impl Send for LiveMicHandle {}

impl LiveMicHandle {
    /// Starts capturing from the system default microphone and streaming transcripts to `on_transcript`.
    pub fn start<E, F>(mut stt: E, mut on_transcript: F) -> Result<Self, AudioSttError>
    where
        E: SttEngine + 'static,
        F: FnMut(SttTranscript) + Send + 'static,
    {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or(AudioSttError::NoInputDevice)?;
        let config = device
            .default_input_config()
            .map_err(|e| AudioSttError::AudioDevice(e.to_string()))?;

        let sample_rate = config.sample_rate().0;
        let channels = config.channels() as usize;
        let (mut producer, mut consumer) = create_audio_ring(DEFAULT_RING_CAPACITY, sample_rate);

        let err_fn = |err| {
            eprintln!("[kf-audio-stt] audio input stream error: {err}");
        };

        let stream = match config.sample_format() {
            SampleFormat::F32 => device
                .build_input_stream(
                    &config.into(),
                    move |data: &[f32], _: &cpal::InputCallbackInfo| {
                        producer.push_interleaved_f32(data, channels);
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| AudioSttError::AudioDevice(e.to_string()))?,
            SampleFormat::I16 => device
                .build_input_stream(
                    &config.into(),
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        // Convert inline in small fixed stack chunks (zero heap allocations).
                        let mut chunk = [0.0f32; 512];
                        for slice in data.chunks(512) {
                            for (dst, &src) in chunk.iter_mut().zip(slice.iter()) {
                                *dst = src as f32 / 32768.0;
                            }
                            producer.push_interleaved_f32(&chunk[..slice.len()], channels);
                        }
                    },
                    err_fn,
                    None,
                )
                .map_err(|e| AudioSttError::AudioDevice(e.to_string()))?,
            other => {
                return Err(AudioSttError::AudioDevice(format!(
                    "Unsupported sample format: {other:?}"
                )));
            }
        };

        stream
            .play()
            .map_err(|e| AudioSttError::AudioDevice(e.to_string()))?;

        let running = Arc::new(AtomicBool::new(true));
        let rms_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));

        let worker_running = Arc::clone(&running);
        let worker_rms = Arc::clone(&rms_bits);

        let worker = thread::Builder::new()
            .name("kf-stt-worker".to_string())
            .spawn(move || {
                let mut vad = EnergyVad::new(VadConfig::default());
                let mut scratch = Vec::with_capacity(4096);

                while worker_running.load(Ordering::Relaxed) {
                    scratch.clear();
                    let read = consumer.drain_into(&mut scratch, 4096);
                    if read == 0 {
                        thread::sleep(Duration::from_millis(15));
                        continue;
                    }

                    let segments = vad.push_samples(&scratch);
                    worker_rms.store(vad.last_rms().to_bits(), Ordering::Relaxed);

                    for seg in segments {
                        if let Ok(Some(transcript)) = stt.transcribe(&seg.samples) {
                            on_transcript(transcript);
                        }
                    }
                }
            })
            .map_err(|e| AudioSttError::AudioDevice(e.to_string()))?;

        Ok(Self {
            running,
            rms_bits,
            _stream: stream,
            worker: Some(worker),
        })
    }

    /// Lock-free read of the current microphone RMS level (0.0..=1.0).
    pub fn current_rms(&self) -> f32 {
        f32::from_bits(self.rms_bits.load(Ordering::Relaxed))
    }

    pub fn stop(mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LiveMicHandle {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

/// Lock-free `rtrb` + VAD + STT pipeline fed by external mobile audio callbacks
/// (`AVAudioEngine` on iOS/iPadOS or `AudioRecord` on Android).
pub struct ExternalAudioPipeline {
    producer: std::sync::Mutex<crate::ring::AudioRingProducer>,
    running: Arc<AtomicBool>,
    rms_bits: Arc<AtomicU32>,
    worker: Option<JoinHandle<()>>,
}

impl ExternalAudioPipeline {
    pub fn start<E, F>(
        source_sample_rate: u32,
        mut stt: E,
        mut on_transcript: F,
    ) -> Result<Self, AudioSttError>
    where
        E: SttEngine + 'static,
        F: FnMut(SttTranscript) + Send + 'static,
    {
        let (producer, mut consumer) = create_audio_ring(DEFAULT_RING_CAPACITY, source_sample_rate);
        let running = Arc::new(AtomicBool::new(true));
        let rms_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));

        let worker_running = Arc::clone(&running);
        let worker_rms = Arc::clone(&rms_bits);

        let worker = thread::Builder::new()
            .name("kf-external-stt-worker".to_string())
            .spawn(move || {
                let mut vad = EnergyVad::new(VadConfig::default());
                let mut scratch = Vec::with_capacity(4096);

                while worker_running.load(Ordering::Relaxed) {
                    scratch.clear();
                    let read = consumer.drain_into(&mut scratch, 4096);
                    if read == 0 {
                        thread::sleep(Duration::from_millis(12));
                        continue;
                    }
                    let segments = vad.push_samples(&scratch);
                    worker_rms.store(vad.last_rms().to_bits(), Ordering::Relaxed);
                    for seg in segments {
                        if let Ok(Some(transcript)) = stt.transcribe(&seg.samples) {
                            on_transcript(transcript);
                        }
                    }
                }
            })
            .map_err(|e| AudioSttError::AudioDevice(e.to_string()))?;

        Ok(Self {
            producer: std::sync::Mutex::new(producer),
            running,
            rms_bits,
            worker: Some(worker),
        })
    }

    pub fn push_mono_f32(&self, samples: &[f32]) {
        if let Ok(mut prod) = self.producer.lock() {
            prod.push_interleaved_f32(samples, 1);
        }
    }

    pub fn current_rms(&self) -> f32 {
        f32::from_bits(self.rms_bits.load(Ordering::Relaxed))
    }

    pub fn stop(mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ExternalAudioPipeline {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
