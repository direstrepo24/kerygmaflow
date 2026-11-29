//! Lock-free SPSC audio ring buffer (`rtrb`) with real-time safe mono downsampling to 16 kHz.

use rtrb::{Consumer, Producer, RingBuffer};

pub const TARGET_SAMPLE_RATE: u32 = 16_000;
/// Default capacity: 10 seconds of 16 kHz mono f32 PCM (pre-allocated once).
pub const DEFAULT_RING_CAPACITY: usize = 160_000;

pub struct AudioRingProducer {
    producer: Producer<f32>,
    source_rate: f64,
    phase: f64,
    step: f64,
    dropped_samples: u64,
}

pub struct AudioRingConsumer {
    consumer: Consumer<f32>,
}

/// Creates a pre-allocated lock-free SPSC ring buffer pair.
pub fn create_audio_ring(
    capacity: usize,
    source_sample_rate: u32,
) -> (AudioRingProducer, AudioRingConsumer) {
    let (producer, consumer) = RingBuffer::new(capacity);
    let source_rate = source_sample_rate.max(1) as f64;
    let step = source_rate / (TARGET_SAMPLE_RATE as f64);
    (
        AudioRingProducer {
            producer,
            source_rate,
            phase: 0.0,
            step,
            dropped_samples: 0,
        },
        AudioRingConsumer { consumer },
    )
}

impl AudioRingProducer {
    /// Real-time safe (zero heap allocations, zero locks): mixes interleaved `channels` to mono,
    /// downsamples to 16 kHz, and pushes into the lock-free `rtrb` ring buffer.
    #[inline]
    pub fn push_interleaved_f32(&mut self, data: &[f32], channels: usize) {
        let ch = channels.max(1);
        let frames = data.len() / ch;
        if frames == 0 {
            return;
        }

        if (self.source_rate - TARGET_SAMPLE_RATE as f64).abs() < 1.0 {
            for f in 0..frames {
                let mut sum = 0.0f32;
                let base = f * ch;
                for c in 0..ch {
                    sum += data[base + c];
                }
                let mono = sum / (ch as f32);
                if self.producer.push(mono).is_err() {
                    self.dropped_samples = self.dropped_samples.wrapping_add(1);
                }
            }
            return;
        }

        while (self.phase as usize) < frames {
            let idx = self.phase as usize;
            let base = idx * ch;
            let mut sum = 0.0f32;
            for c in 0..ch {
                sum += data[base + c];
            }
            let mono = sum / (ch as f32);
            if self.producer.push(mono).is_err() {
                self.dropped_samples = self.dropped_samples.wrapping_add(1);
            }
            self.phase += self.step;
        }
        self.phase -= frames as f64;
    }

    pub fn dropped_samples(&self) -> u64 {
        self.dropped_samples
    }
}

impl AudioRingConsumer {
    /// Drains up to `out.capacity() - out.len()` available 16 kHz mono samples without blocking.
    #[inline]
    pub fn drain_into(&mut self, out: &mut Vec<f32>, max_samples: usize) -> usize {
        let mut count = 0;
        while count < max_samples {
            match self.consumer.pop() {
                Ok(s) => {
                    out.push(s);
                    count += 1;
                }
                Err(_) => break,
            }
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsamples_48khz_stereo_to_16khz_mono_lock_free() {
        let (mut prod, mut cons) = create_audio_ring(4096, 48_000);
        // 480 stereo frames at 48kHz = 10ms -> should produce 160 mono samples at 16kHz.
        let stereo_48k = vec![0.5f32; 480 * 2];
        prod.push_interleaved_f32(&stereo_48k, 2);

        let mut out = Vec::new();
        let n = cons.drain_into(&mut out, 1024);
        assert_eq!(n, 160);
        assert!((out[0] - 0.5).abs() < 1e-5);
        assert_eq!(prod.dropped_samples(), 0);
    }
}
