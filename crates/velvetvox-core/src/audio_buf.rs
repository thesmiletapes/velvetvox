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
    avg_error: f64,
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
            avg_error: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.prev_sample = 0.0;
        self.curr_sample = 0.0;
        self.primed = false;
        self.drift_ratio = 1.0;
        self.avg_error = 0.0;
    }

    pub fn set_input_rate(&mut self, in_rate: u32) {
        let rate = f64::from(in_rate.max(8_000));
        if (rate - self.in_rate).abs() > 0.5 {
            self.in_rate = rate;
        }
    }

    /// Adjusts clock drift ratio smoothly (`+-0.5%`) based on smoothed ring buffer fill error.
    pub fn update_drift(&mut self, buffered_samples: usize, target_samples: usize) {
        let error = buffered_samples as f64 - target_samples as f64;
        // Smooth over ~0.5s so periodic packet sawtooth does not modulate pitch
        self.avg_error = self.avg_error * 0.98 + error * 0.02;
        let corr = (self.avg_error / 48_000.0) * 0.15;
        self.drift_ratio = (1.0 + corr).clamp(0.995, 1.005);
    }

    #[inline]
    fn step(&self) -> f64 {
        (self.in_rate / self.out_rate) * self.drift_ratio
    }

    /// Exact input frame count `resample_exact` will consume for `out_len` output frames.
    pub fn needed_input(&self, out_len: usize) -> usize {
        if out_len == 0 {
            return 0;
        }
        let step = self.step();
        let mut p = self.phase;
        let mut need = if self.primed { 0 } else { 2 };
        for _ in 0..out_len {
            while p >= 1.0 {
                need += 1;
                p -= 1.0;
            }
            p += step;
        }
        need
    }

    /// Resamples `input` (length `needed_input(out.len())`) directly into `out`.
    pub fn resample_exact(&mut self, input: &[f32], out: &mut [f32]) {
        if out.is_empty() {
            return;
        }
        let step = self.step();
        let mut idx = 0_usize;
        if !self.primed {
            self.prev_sample = input.first().copied().unwrap_or(0.0);
            self.curr_sample = input.get(1).copied().unwrap_or(self.prev_sample);
            self.primed = true;
            idx = input.len().min(2);
        }
        for dst in out.iter_mut() {
            while self.phase >= 1.0 {
                self.prev_sample = self.curr_sample;
                self.curr_sample = input.get(idx).copied().unwrap_or(self.curr_sample);
                idx += 1;
                self.phase -= 1.0;
            }
            let frac = self.phase as f32;
            *dst = self.prev_sample + (self.curr_sample - self.prev_sample) * frac;
            self.phase += step;
        }
    }

    /// Reads from `input` and pushes resampled frames into `prod`.
    /// Returns number of output samples pushed.
    pub fn push_resampled(&mut self, input: &[f32], prod: &mut ringbuf::HeapProd<f32>) -> usize {
        let mut pushed = 0usize;
        let step = self.step();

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

/// Jitter-buffered SPSC mono consumer with smooth underrun decay and crossfaded trim.
pub struct JitterPull {
    target_fill: usize,
    max_fill: usize,
    primed: bool,
    fade_in_rem: usize,
    last_sample: f32,
}

impl JitterPull {
    const FADE_SAMPLES: usize = 64;

    pub fn new(target_fill: usize, max_fill: usize) -> Self {
        Self {
            target_fill,
            max_fill: max_fill.max(target_fill + Self::FADE_SAMPLES),
            primed: false,
            fade_in_rem: 0,
            last_sample: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.primed = false;
        self.fade_in_rem = 0;
        self.last_sample = 0.0;
    }

    fn decay_to_zero(&mut self, slice: &mut [f32]) {
        let n = slice.len().min(Self::FADE_SAMPLES);
        for (i, dst) in slice[..n].iter_mut().enumerate() {
            let gain = 1.0 - (i + 1) as f32 / (n + 1) as f32;
            *dst = self.last_sample * gain;
        }
        slice[n..].fill(0.0);
        self.last_sample = 0.0;
    }

    /// Pulls `out.len()` samples. Returns `true` when steady live audio was pulled.
    pub fn pull(&mut self, cons: &mut ringbuf::HeapCons<f32>, out: &mut [f32]) -> bool {
        if out.is_empty() {
            return self.primed;
        }
        let need = out.len();
        let start_thresh = self.target_fill.max(need);
        let max_thresh = self.max_fill.max(start_thresh + need);
        let occ = cons.occupied_len();

        if !self.primed {
            if occ < start_thresh {
                self.decay_to_zero(out);
                return false;
            }
            if occ > max_thresh {
                let _ = cons.skip(occ - start_thresh);
            }
            self.primed = true;
            self.fade_in_rem = Self::FADE_SAMPLES;
        }

        let occ = cons.occupied_len();
        if occ < need {
            let n = cons.pop_slice(out);
            if n > 0 {
                self.last_sample = out[n - 1];
            }
            self.decay_to_zero(&mut out[n..]);
            self.primed = false;
            return false;
        }

        let remaining = occ - need;
        if remaining > max_thresh {
            let k = need.min(Self::FADE_SAMPLES);
            let mut old_head = [0.0_f32; Self::FADE_SAMPLES];
            let popped = cons.pop_slice(&mut old_head[..k]);
            let drop_n = (remaining - self.target_fill).saturating_sub(popped);
            if drop_n > 0 {
                let _ = cons.skip(drop_n);
            }
            let _ = cons.pop_slice(out);
            for (i, dst) in out[..popped].iter_mut().enumerate() {
                let t = (i + 1) as f32 / (popped + 1) as f32;
                *dst = old_head[i] * (1.0 - t) + *dst * t;
            }
        } else {
            let _ = cons.pop_slice(out);
        }

        if self.fade_in_rem > 0 {
            let total = Self::FADE_SAMPLES;
            let already = total - self.fade_in_rem;
            let apply = need.min(self.fade_in_rem);
            for (i, s) in out[..apply].iter_mut().enumerate() {
                let t = (already + i + 1) as f32 / total as f32;
                *s *= t;
            }
            self.fade_in_rem -= apply;
        }

        self.last_sample = *out.last().unwrap_or(&0.0);
        true
    }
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
    fn resampler_exact_handles_rate_conversion_and_drift() {
        let mut resampler = DriftResampler::new(48_000, 44_100);
        let mut total_out = 0usize;
        for _ in 0..100 {
            resampler.update_drift(960, 720);
            let need = resampler.needed_input(441);
            let input = vec![0.5_f32; need];
            let mut out = vec![0.0_f32; 441];
            resampler.resample_exact(&input, &mut out);
            for &s in &out {
                assert!((s - 0.5).abs() < 1e-5);
            }
            total_out += out.len();
        }
        assert_eq!(total_out, 44_100);
    }

    #[test]
    fn jitter_pull_waits_for_target_and_fades_smoothly() {
        let (mut prod, mut cons) = AudioRing::split(4_096);
        let mut puller = JitterPull::new(720, 2_400);
        let mut out = [0.0_f32; 128];

        // Below target_fill: stays silent without draining fragmented packets
        prod.push_slice(&[0.8_f32; 480]);
        assert!(!puller.pull(&mut cons, &mut out));
        assert_eq!(cons.occupied_len(), 480);
        assert!(out.iter().all(|&s| s == 0.0));

        // Once primed: smooth fade-in then steady level
        prod.push_slice(&[0.8_f32; 480]);
        assert!(puller.pull(&mut cons, &mut out));
        assert!(out[0] > 0.0 && out[0] < 0.1);
        assert!((out[127] - 0.8).abs() < 1e-5);

        // On underrun: decays smoothly instead of stepping straight to 0.0
        while cons.occupied_len() >= 128 {
            assert!(puller.pull(&mut cons, &mut out));
        }
        assert!(!puller.pull(&mut cons, &mut out));
        let gap_start = out.iter().position(|&s| s < 0.79).expect("fade tail");
        assert!(
            out[gap_start] > 0.5,
            "hard step to zero: {}",
            out[gap_start]
        );
        assert!(out[127] < 0.02, "expected near-zero tail, got {}", out[127]);
        assert!(!puller.pull(&mut cons, &mut out));
        assert!(out.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn jitter_pull_crossfades_overflow_trim() {
        let (mut prod, mut cons) = AudioRing::split(8_192);
        let mut puller = JitterPull::new(720, 2_400);
        let mut out = [0.0_f32; 128];

        prod.push_slice(&[0.4_f32; 800]);
        assert!(puller.pull(&mut cons, &mut out));

        // Overflow ring well past max_fill and verify crossfaded trim keeps target_fill
        prod.push_slice(&[0.6_f32; 3_000]);
        assert!(puller.pull(&mut cons, &mut out));
        assert_eq!(cons.occupied_len(), 720);
        assert!((out[0] - 0.4).abs() < 0.25);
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
