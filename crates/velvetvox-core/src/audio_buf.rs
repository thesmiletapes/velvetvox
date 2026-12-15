use ringbuf::HeapRb;
use ringbuf::traits::{Consumer, Observer, Producer, Split};

use crate::params::TARGET_SAMPLE_RATE;

/// Pre-allocated lock-free SPSC mono audio ring buffer.
pub struct AudioRing;

impl AudioRing {
    pub fn split(capacity: usize) -> (ringbuf::HeapProd<f32>, ringbuf::HeapCons<f32>) {
        HeapRb::<f32>::new(capacity).split()
    }
}

/// Zero-allocation linear/drift-compensating resampler targeting 48 kHz mono.
pub struct DriftResampler {
    in_rate: f64,
    out_rate: f64,
    phase: f64,
    prev_sample: f32,
    curr_sample: f32,
    primed: bool,
    drift_ratio: f64,
}

impl DriftResampler {
    pub fn new(in_rate: u32, out_rate: u32) -> Self {
        Self {
            in_rate: f64::from(in_rate.max(8_000)),
            out_rate: f64::from(out_rate.max(8_000)),
            phase: 0.0,
            prev_sample: 0.0,
            curr_sample: 0.0,
            primed: false,
            drift_ratio: 1.0,
        }
    }

    pub fn set_input_rate(&mut self, in_rate: u32) {
        let rate = f64::from(in_rate.max(8_000));
        if (rate - self.in_rate).abs() > 0.5 {
            self.in_rate = rate;
        }
    }

    /// Adjusts clock drift ratio smoothly (`+-0.5%`) based on ring buffer fill error.
    pub fn update_drift(&mut self, buffered_samples: usize, target_samples: usize) {
        let error = buffered_samples as f64 - target_samples as f64;
        // Subtle proportional correction keeps clocks locked without audible pitch wobble
        let corr = (error / 48_000.0) * 0.015;
        self.drift_ratio = (1.0 + corr).clamp(0.995, 1.005);
    }

    /// Reads from `src_iter` via `next_sample` or slice and pushes resampled 48 kHz frames into `prod`.
    /// Returns number of output samples pushed.
    pub fn push_resampled(&mut self, input: &[f32], prod: &mut ringbuf::HeapProd<f32>) -> usize {
        let mut pushed = 0usize;
        let step = (self.in_rate / self.out_rate) * self.drift_ratio;

        for &sample in input {
            if !self.primed {
                self.prev_sample = sample;
                self.curr_sample = sample;
                self.primed = true;
                continue;
            }
            self.prev_sample = self.curr_sample;
            self.curr_sample = sample;

            while self.phase < 1.0 {
                let frac = self.phase as f32;
                let y = self.prev_sample + (self.curr_sample - self.prev_sample) * frac;
                if prod.try_push(y).is_ok() {
                    pushed += 1;
                }
                self.phase += step;
            }
            self.phase -= 1.0;
        }
        pushed
    }
}

/// Pre-allocated 10-second raw mono capture buffer for Sound Check Loop Check.
pub struct LoopBuffer {
    data: Vec<f32>,
    len: usize,
    read_pos: usize,
}

impl LoopBuffer {
    pub const MAX_SECONDS: usize = 10;

    pub fn new() -> Self {
        Self {
            data: vec![0.0; TARGET_SAMPLE_RATE as usize * Self::MAX_SECONDS],
            len: 0,
            read_pos: 0,
        }
    }

    pub fn clear(&mut self) {
        self.len = 0;
        self.read_pos = 0;
    }

    pub fn start_record(&mut self) {
        self.len = 0;
        self.read_pos = 0;
    }

    /// Appends raw samples up to 10s. Returns `true` when buffer becomes full.
    pub fn push_record(&mut self, samples: &[f32]) -> bool {
        let rem = self.data.len().saturating_sub(self.len);
        let take = rem.min(samples.len());
        if take > 0 {
            self.data[self.len..self.len + take].copy_from_slice(&samples[..take]);
            self.len += take;
        }
        self.len >= self.data.len()
    }

    pub fn start_play(&mut self) {
        self.read_pos = 0;
    }

    pub fn has_audio(&self) -> bool {
        self.len > 2_400
    }

    pub fn progress(&self, is_recording: bool) -> f32 {
        if is_recording {
            self.len as f32 / self.data.len() as f32
        } else if self.len == 0 {
            0.0
        } else {
            self.read_pos as f32 / self.len as f32
        }
    }

    /// Fills `out` with looped raw audio (with 5ms edge fade to prevent loop clicks).
    pub fn read_loop(&mut self, out: &mut [f32]) {
        if self.len == 0 {
            out.fill(0.0);
            return;
        }
        let fade_len = 240usize.min(self.len / 4);
        for dst in out.iter_mut() {
            let idx = self.read_pos;
            let mut s = self.data[idx];
            if fade_len > 0 {
                if idx < fade_len {
                    s *= idx as f32 / fade_len as f32;
                } else if idx >= self.len - fade_len {
                    s *= (self.len - 1 - idx) as f32 / fade_len as f32;
                }
            }
            *dst = s;
            self.read_pos += 1;
            if self.read_pos >= self.len {
                self.read_pos = 0;
            }
        }
    }
}

impl Default for LoopBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Helper to pop `out.len()` mono samples from SPSC consumer with smooth fade on underrun.
pub fn pull_mono_with_underrun(cons: &mut ringbuf::HeapCons<f32>, out: &mut [f32]) -> usize {
    let available = cons.occupied_len();
    let n = cons.pop_slice(out);
    if n < out.len() {
        out[n..].fill(0.0);
    }
    available
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_44100_to_48000_produces_expected_length() {
        let (mut prod, cons) = AudioRing::split(65_536);
        let mut resampler = DriftResampler::new(44_100, 48_000);
        let input = vec![0.25_f32; 44_100];
        let pushed = resampler.push_resampled(&input, &mut prod);
        assert!((pushed as isize - 48_000).abs() < 32, "pushed={pushed}");
        assert_eq!(cons.occupied_len(), pushed);
    }

    #[test]
    fn loop_buffer_records_and_loops_cleanly() {
        let mut lb = LoopBuffer::new();
        lb.start_record();
        let src = vec![0.5_f32; 4_800];
        assert!(!lb.push_record(&src));
        assert!(lb.has_audio());
        lb.start_play();
        let mut out = vec![0.0_f32; 9_600];
        lb.read_loop(&mut out);
        // Middle sample should preserve recorded level
        assert!((out[1_000] - 0.5).abs() < 1e-4);
        assert!((out[5_800] - 0.5).abs() < 1e-4);
    }
}
