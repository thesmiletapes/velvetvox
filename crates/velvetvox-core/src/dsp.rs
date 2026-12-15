use std::f32::consts::PI;

use crate::params::DspParams;
use crate::state::MetersSnapshot;

const MIN_DB: f32 = -90.0;

#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    10.0_f32.powf(db * 0.05)
}

#[inline]
pub fn lin_to_db(lin: f32) -> f32 {
    if lin <= 1e-9 {
        MIN_DB
    } else {
        (20.0 * lin.log10()).max(MIN_DB)
    }
}

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if !x.is_finite() || x.abs() < 1e-20 {
        0.0
    } else {
        x
    }
}

/// Direct Form II Transposed biquad filter (no allocations, denormal-safe).
#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = flush_denormal(self.b1 * x - self.a1 * y + self.z2);
        self.z2 = flush_denormal(self.b2 * x - self.a2 * y);
        flush_denormal(y)
    }

    fn set_hpf(&mut self, freq_hz: f32, q: f32, sample_rate: f32) {
        let f = freq_hz.clamp(20.0, sample_rate * 0.45);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        let inv_a0 = 1.0 / a0;

        self.b0 = ((1.0 + cos_w0) * 0.5) * inv_a0;
        self.b1 = -(1.0 + cos_w0) * inv_a0;
        self.b2 = self.b0;
        self.a1 = (-2.0 * cos_w0) * inv_a0;
        self.a2 = (1.0 - alpha) * inv_a0;
    }

    fn set_peaking(&mut self, freq_hz: f32, q: f32, gain_db: f32, sample_rate: f32) {
        let f = freq_hz.clamp(20.0, sample_rate * 0.45);
        let a = 10.0_f32.powf(gain_db * 0.025);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha / a;
        let inv_a0 = 1.0 / a0;

        self.b0 = (1.0 + alpha * a) * inv_a0;
        self.b1 = (-2.0 * cos_w0) * inv_a0;
        self.b2 = (1.0 - alpha * a) * inv_a0;
        self.a1 = (-2.0 * cos_w0) * inv_a0;
        self.a2 = (1.0 - alpha / a) * inv_a0;
    }

    fn set_bandpass(&mut self, freq_hz: f32, q: f32, sample_rate: f32) {
        let f = freq_hz.clamp(20.0, sample_rate * 0.45);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        let inv_a0 = 1.0 / a0;

        self.b0 = alpha * inv_a0;
        self.b1 = 0.0;
        self.b2 = -alpha * inv_a0;
        self.a1 = (-2.0 * cos_w0) * inv_a0;
        self.a2 = (1.0 - alpha) * inv_a0;
    }

    fn set_low_shelf(&mut self, freq_hz: f32, gain_db: f32, sample_rate: f32) {
        self.set_shelf(freq_hz, gain_db, sample_rate, true);
    }

    fn set_high_shelf(&mut self, freq_hz: f32, gain_db: f32, sample_rate: f32) {
        self.set_shelf(freq_hz, gain_db, sample_rate, false);
    }

    fn set_shelf(&mut self, freq_hz: f32, gain_db: f32, sample_rate: f32, low: bool) {
        let f = freq_hz.clamp(20.0, sample_rate * 0.45);
        let a = 10.0_f32.powf(gain_db * 0.025);
        let w0 = 2.0 * PI * f / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * (sin_w0 * 0.5 * std::f32::consts::SQRT_2);

        if low {
            let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
            let inv = 1.0 / a0;
            self.b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha) * inv;
            self.b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0) * inv;
            self.b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha) * inv;
            self.a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0) * inv;
            self.a2 = ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) * inv;
        } else {
            let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
            let inv = 1.0 / a0;
            self.b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha) * inv;
            self.b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0) * inv;
            self.b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha) * inv;
            self.a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0) * inv;
            self.a2 = ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha) * inv;
        }
    }
}

/// 8-stage zero-lookahead, zero-allocation mono voice DSP processor.
pub struct DspChain {
    sample_rate: f32,
    cached_params: DspParams,
    first_init: bool,

    // Stage 1: DC blocker
    dc_prev_in: f32,
    dc_prev_out: f32,
    dc_coeff: f32,

    // Stage 2: 24 dB/oct Butterworth HPF (2 cascaded biquads)
    hpf_1: Biquad,
    hpf_2: Biquad,

    // Stage 3: Soft Gate / Downward Expander
    gate_env: f32,
    gate_gain: f32,
    gate_open: bool,

    // Stage 4: 4-band Corrective Parametric EQ
    eq_body: Biquad,
    eq_mud: Biquad,
    eq_harsh: Biquad,
    eq_presence: Biquad,

    // Stage 5: Zero-Latency De-Esser
    deesser_bpf: Biquad,
    deesser_env: f32,

    // Stage 6: Voice Compressor (hybrid RMS/Peak + soft knee + auto-makeup)
    comp_rms_sq: f32,
    comp_peak: f32,
    comp_gain_db: f32,

    // Stage 7: Analog Color / Warmth (asymmetric tanh + tilt shelves)
    tilt_low: Biquad,
    tilt_high: Biquad,

    // Stage 8: Safety Limiter
    lim_env: f32,

    // Telemetry accumulators (reset every block)
    in_peak: f32,
    out_peak: f32,
    gate_att_db: f32,
    comp_gr_db: f32,
    deesser_gr_db: f32,
}

impl DspChain {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let params = DspParams::default();
        let mut chain = Self {
            sample_rate: sr,
            cached_params: params.clone(),
            first_init: true,
            dc_prev_in: 0.0,
            dc_prev_out: 0.0,
            dc_coeff: 1.0 - (2.0 * PI * 12.0 / sr),
            hpf_1: Biquad::default(),
            hpf_2: Biquad::default(),
            gate_env: 0.0,
            gate_gain: 1.0,
            gate_open: false,
            eq_body: Biquad::default(),
            eq_mud: Biquad::default(),
            eq_harsh: Biquad::default(),
            eq_presence: Biquad::default(),
            deesser_bpf: Biquad::default(),
            deesser_env: 0.0,
            comp_rms_sq: 0.0,
            comp_peak: 0.0,
            comp_gain_db: 0.0,
            tilt_low: Biquad::default(),
            tilt_high: Biquad::default(),
            lim_env: 0.0,
            in_peak: 0.0,
            out_peak: 0.0,
            gate_att_db: 0.0,
            comp_gr_db: 0.0,
            deesser_gr_db: 0.0,
        };
        chain.sync_params(&params);
        chain
    }

    pub fn sync_params(&mut self, p: &DspParams) {
        if !self.first_init && *p == self.cached_params {
            return;
        }
        self.first_init = false;
        self.cached_params = p.clone();
        let sr = self.sample_rate;

        // 4th-order Butterworth HPF Q values
        self.hpf_1.set_hpf(p.hpf_hz, 0.541_196_1, sr);
        self.hpf_2.set_hpf(p.hpf_hz, 1.306_563, sr);

        self.eq_body
            .set_peaking(p.eq_body_hz, 1.1, p.eq_body_db, sr);
        self.eq_mud.set_peaking(p.eq_mud_hz, 1.6, p.eq_mud_db, sr);
        self.eq_harsh
            .set_peaking(p.eq_harsh_hz, 1.8, p.eq_harsh_db, sr);
        self.eq_presence
            .set_peaking(p.eq_presence_hz, 1.2, p.eq_presence_db, sr);

        self.deesser_bpf.set_bandpass(6_800.0, 1.4, sr);

        self.tilt_low
            .set_low_shelf(180.0, p.warmth_tilt_db * 0.5, sr);
        self.tilt_high
            .set_high_shelf(3_200.0, -p.warmth_tilt_db * 0.45, sr);
    }

    #[inline]
    fn coeff_ms(&self, ms: f32) -> f32 {
        let sec = (ms.max(0.05)) * 0.001;
        (-1.0 / (sec * self.sample_rate)).exp()
    }

    /// Processes a mono slice in-place. Never allocates or locks.
    pub fn process_block(&mut self, samples: &mut [f32], params: &DspParams, bypass: bool) {
        self.sync_params(params);

        let mut in_peak = 0.0_f32;
        let mut out_peak = 0.0_f32;
        let mut worst_gate_att = 0.0_f32;
        let mut worst_comp_gr = 0.0_f32;
        let mut worst_deess_gr = 0.0_f32;

        let in_gain = db_to_lin(params.input_gain_db.clamp(-24.0, 24.0));

        // Precompute envelope constants for this block
        let gate_att_c = self.coeff_ms(3.0);
        let gate_rel_c = self.coeff_ms(150.0);
        let deess_att_c = self.coeff_ms(1.5);
        let deess_rel_c = self.coeff_ms(45.0);
        let rms_c = self.coeff_ms(15.0);
        let comp_att_c = self.coeff_ms(params.comp_attack_ms);
        let comp_rel_c = self.coeff_ms(params.comp_release_ms);
        let lim_rel_c = self.coeff_ms(60.0);

        let lim_ceil = db_to_lin(params.limiter_ceiling_db.clamp(-12.0, -0.1));

        for s in samples.iter_mut() {
            let raw = flush_denormal(*s);

            // 1. Input Trim & DC-Block
            let dc_out = flush_denormal(raw - self.dc_prev_in + self.dc_coeff * self.dc_prev_out);
            self.dc_prev_in = raw;
            self.dc_prev_out = dc_out;
            let trimmed = dc_out * in_gain;
            in_peak = in_peak.max(trimmed.abs());

            if bypass {
                let safe = trimmed.clamp(-1.0, 1.0);
                *s = safe;
                out_peak = out_peak.max(safe.abs());
                continue;
            }

            let mut x = trimmed;

            // 2. HPF 24 dB/oct
            if params.hpf_enabled {
                x = self.hpf_1.process(x);
                x = self.hpf_2.process(x);
            }

            // 3. Soft Gate / Downward Expander with hysteresis
            if params.gate_enabled {
                let abs_x = x.abs();
                let c = if abs_x > self.gate_env {
                    gate_att_c
                } else {
                    gate_rel_c
                };
                self.gate_env = flush_denormal(c * self.gate_env + (1.0 - c) * abs_x);
                let env_db = lin_to_db(self.gate_env);
                let open_th = params.gate_threshold_db;
                let close_th = open_th - 4.0;
                if self.gate_open {
                    if env_db < close_th {
                        self.gate_open = false;
                    }
                } else if env_db >= open_th {
                    self.gate_open = true;
                }

                let target_att_db = if self.gate_open {
                    0.0
                } else {
                    let ratio = params.gate_ratio.max(1.0);
                    let over = (open_th - env_db).max(0.0);
                    (-over * (ratio - 1.0) * 0.5).max(-36.0)
                };
                let target_gain = db_to_lin(target_att_db);
                let gc = if target_gain > self.gate_gain {
                    gate_att_c
                } else {
                    gate_rel_c
                };
                self.gate_gain = flush_denormal(gc * self.gate_gain + (1.0 - gc) * target_gain);
                x *= self.gate_gain;
                worst_gate_att = worst_gate_att.min(lin_to_db(self.gate_gain));
            }

            // 4. Corrective 4-band Parametric EQ
            if params.eq_enabled {
                x = self.eq_body.process(x);
                x = self.eq_mud.process(x);
                x = self.eq_harsh.process(x);
                x = self.eq_presence.process(x);
            }

            // 5. Zero-Latency De-Esser (split-band dynamic subtraction)
            if params.deesser_enabled {
                let sib = self.deesser_bpf.process(x);
                let sib_abs = sib.abs();
                let dc = if sib_abs > self.deesser_env {
                    deess_att_c
                } else {
                    deess_rel_c
                };
                self.deesser_env = flush_denormal(dc * self.deesser_env + (1.0 - dc) * sib_abs);
                let sib_db = lin_to_db(self.deesser_env);
                let over = (sib_db - params.deesser_threshold_db).max(0.0);
                let gr_db = -(over * params.deesser_amount.clamp(0.0, 1.0) * 0.85).min(12.0);
                let sib_keep = db_to_lin(gr_db);
                x -= sib * (1.0 - sib_keep);
                worst_deess_gr = worst_deess_gr.min(gr_db);
            }

            // 6. Voice Compressor (hybrid RMS/Peak + soft knee + auto-makeup)
            if params.comp_enabled {
                self.comp_rms_sq = flush_denormal(rms_c * self.comp_rms_sq + (1.0 - rms_c) * x * x);
                let rms = self.comp_rms_sq.sqrt();
                let abs_x = x.abs();
                let pc = if abs_x > self.comp_peak {
                    comp_att_c
                } else {
                    comp_rel_c
                };
                self.comp_peak = flush_denormal(pc * self.comp_peak + (1.0 - pc) * abs_x);
                let det = 0.7 * rms + 0.3 * self.comp_peak;
                let det_db = lin_to_db(det);

                let thresh = params.comp_threshold_db;
                let ratio = params.comp_ratio.max(1.0);
                let knee = 6.0_f32;
                let diff = det_db - thresh;
                let target_gr = if diff <= -knee * 0.5 {
                    0.0
                } else if diff >= knee * 0.5 {
                    -diff * (1.0 - 1.0 / ratio)
                } else {
                    let k = diff + knee * 0.5;
                    -(1.0 - 1.0 / ratio) * (k * k) / (2.0 * knee)
                };

                let cc = if target_gr < self.comp_gain_db {
                    comp_att_c
                } else {
                    comp_rel_c
                };
                self.comp_gain_db = flush_denormal(cc * self.comp_gain_db + (1.0 - cc) * target_gr);

                let auto_makeup_db =
                    ((1.0 - 1.0 / ratio) * (-thresh - 12.0).max(0.0) * 0.32).min(7.5);
                x *= db_to_lin(self.comp_gain_db + auto_makeup_db);
                worst_comp_gr = worst_comp_gr.min(self.comp_gain_db);
            }

            // 7. Analog Color / Warmth (asymmetric tanh + subtle tilt)
            if params.warmth_enabled {
                let drive = params.warmth_drive.clamp(0.0, 1.0);
                if drive > 0.005 {
                    let k = 1.0 + drive * 2.4;
                    let bias = 0.08 * drive;
                    let bias_tanh = bias.tanh();
                    let norm = k * (1.0 - bias_tanh * bias_tanh);
                    x = ((k * x + bias).tanh() - bias_tanh) / norm.max(0.1);
                }
                x = self.tilt_low.process(x);
                x = self.tilt_high.process(x);
            }

            // 8. Safety Limiter (zero-lookahead ceiling -1.0 dBFS)
            if params.limiter_enabled {
                let abs_x = x.abs();
                if abs_x > self.lim_env {
                    // Near-instant peak capture
                    self.lim_env = abs_x;
                } else {
                    self.lim_env =
                        flush_denormal(lim_rel_c * self.lim_env + (1.0 - lim_rel_c) * abs_x);
                }
                if self.lim_env > lim_ceil {
                    x *= lim_ceil / self.lim_env;
                }
                x = x.clamp(-lim_ceil, lim_ceil);
            }

            x = flush_denormal(x);
            *s = x;
            out_peak = out_peak.max(x.abs());
        }

        self.in_peak = self.in_peak * 0.65 + in_peak * 0.35;
        self.out_peak = self.out_peak * 0.65 + out_peak * 0.35;
        self.gate_att_db = if bypass { 0.0 } else { worst_gate_att };
        self.comp_gr_db = if bypass { 0.0 } else { worst_comp_gr };
        self.deesser_gr_db = if bypass { 0.0 } else { worst_deess_gr };
    }

    pub fn snapshot_meters(
        &self,
        latency_ms: f32,
        loop_progress: f32,
        loop_has_audio: bool,
    ) -> MetersSnapshot {
        MetersSnapshot {
            input_db: lin_to_db(self.in_peak),
            output_db: lin_to_db(self.out_peak),
            gate_att_db: self.gate_att_db,
            comp_gr_db: self.comp_gr_db,
            deesser_gr_db: self.deesser_gr_db,
            latency_ms,
            loop_progress,
            loop_has_audio,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsp_chain_produces_no_nan_and_respects_limiter_ceiling() {
        let mut chain = DspChain::new(48_000.0);
        let params = DspParams::default();
        let ceil = db_to_lin(params.limiter_ceiling_db);

        let mut buf = vec![0.0_f32; 4_800];
        for (i, s) in buf.iter_mut().enumerate() {
            let t = i as f32 / 48_000.0;
            // Hot speech-like transient mix + sibilants + DC offset
            *s = 0.15 + 2.5 * (2.0 * PI * 220.0 * t).sin() + 1.2 * (2.0 * PI * 6_800.0 * t).sin();
        }

        chain.process_block(&mut buf, &params, false);

        for &s in &buf {
            assert!(s.is_finite(), "DSP emitted non-finite sample");
            assert!(
                s.abs() <= ceil + 1e-5,
                "sample {} exceeded limiter ceiling {}",
                s.abs(),
                ceil
            );
        }
    }

    #[test]
    fn hpf_attenuates_low_frequency_rumble() {
        let mut chain = DspChain::new(48_000.0);
        let params = DspParams {
            gate_enabled: false,
            comp_enabled: false,
            eq_enabled: false,
            deesser_enabled: false,
            warmth_enabled: false,
            limiter_enabled: false,
            hpf_hz: 100.0,
            ..Default::default()
        };

        let mut buf: Vec<f32> = (0..9_600)
            .map(|i| 0.2 * (2.0 * PI * 30.0 * (i as f32 / 48_000.0)).sin())
            .collect();
        chain.process_block(&mut buf, &params, false);

        let rms_tail: f32 = (buf[4_800..].iter().map(|x| x * x).sum::<f32>() / 4_800.0).sqrt();
        assert!(
            rms_tail < 0.02,
            "30 Hz rumble was not attenuated enough: {rms_tail}"
        );
    }

    #[test]
    fn gate_attenuates_quiet_room_noise() {
        let mut chain = DspChain::new(48_000.0);
        let params = DspParams {
            comp_enabled: false,
            warmth_enabled: false,
            gate_threshold_db: -40.0,
            ..Default::default()
        };

        // -60 dBFS noise floor
        let amp = db_to_lin(-60.0);
        let mut buf: Vec<f32> = (0..24_000)
            .map(|i| amp * (2.0 * PI * 440.0 * (i as f32 / 48_000.0)).sin())
            .collect();
        chain.process_block(&mut buf, &params, false);

        let tail_peak = buf[18_000..]
            .iter()
            .map(|x| x.abs())
            .fold(0.0_f32, f32::max);
        assert!(
            tail_peak < amp * 0.25,
            "soft gate did not attenuate noise floor: {tail_peak}"
        );
    }

    #[test]
    fn dc_block_removes_constant_offset() {
        let mut chain = DspChain::new(48_000.0);
        let params = DspParams {
            hpf_enabled: false,
            gate_enabled: false,
            eq_enabled: false,
            deesser_enabled: false,
            comp_enabled: false,
            warmth_enabled: false,
            limiter_enabled: false,
            ..Default::default()
        };

        let mut buf = vec![0.4_f32; 48_000];
        chain.process_block(&mut buf, &params, false);
        assert!(buf[47_999].abs() < 0.01);
    }
}
