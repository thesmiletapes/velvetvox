use serde::{Deserialize, Serialize};

pub const TARGET_SAMPLE_RATE: u32 = 48_000;
pub const DEFAULT_INPUT_HINT: &str = "Focusrite USB Audio";
pub const DEFAULT_OUTPUT_HINT: &str = "CABLE Input";
pub const DEFAULT_MONITOR_HINT: &str = "Динамики (Focusrite USB Audio)";

/// All user-tunable parameters for the 8-stage zero-lookahead voice DSP chain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DspParams {
    pub input_gain_db: f32,
    pub hpf_enabled: bool,
    pub hpf_hz: f32,

    pub gate_enabled: bool,
    pub gate_threshold_db: f32,
    pub gate_ratio: f32,

    pub eq_enabled: bool,
    pub eq_body_hz: f32,
    pub eq_body_db: f32,
    pub eq_mud_hz: f32,
    pub eq_mud_db: f32,
    pub eq_harsh_hz: f32,
    pub eq_harsh_db: f32,
    pub eq_presence_hz: f32,
    pub eq_presence_db: f32,

    pub deesser_enabled: bool,
    pub deesser_threshold_db: f32,
    pub deesser_amount: f32,

    pub comp_enabled: bool,
    pub comp_threshold_db: f32,
    pub comp_ratio: f32,
    pub comp_attack_ms: f32,
    pub comp_release_ms: f32,

    pub warmth_enabled: bool,
    pub warmth_drive: f32,
    pub warmth_tilt_db: f32,

    pub limiter_enabled: bool,
    pub limiter_ceiling_db: f32,
}

impl Default for DspParams {
    /// Calibrated defaults for Maono AU-A03 + Scarlett Solo USB (Ch 1 XLR).
    fn default() -> Self {
        Self {
            input_gain_db: 0.0,
            hpf_enabled: true,
            hpf_hz: 90.0,

            gate_enabled: true,
            gate_threshold_db: -46.0,
            gate_ratio: 3.0,

            eq_enabled: true,
            eq_body_hz: 115.0,
            eq_body_db: 2.0,
            eq_mud_hz: 250.0,
            eq_mud_db: -3.0,
            eq_harsh_hz: 2200.0,
            eq_harsh_db: -2.0,
            eq_presence_hz: 4500.0,
            eq_presence_db: 2.5,

            deesser_enabled: true,
            deesser_threshold_db: -24.0,
            deesser_amount: 0.55,

            comp_enabled: true,
            comp_threshold_db: -18.0,
            comp_ratio: 3.0,
            comp_attack_ms: 12.0,
            comp_release_ms: 90.0,

            warmth_enabled: true,
            warmth_drive: 0.28,
            warmth_tilt_db: 1.2,

            limiter_enabled: true,
            limiter_ceiling_db: -1.0,
        }
    }
}

/// High-level macro view derived from and applied directly onto `DspParams`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BasicMacros {
    /// 0.0..=1.0: analog saturation + low body warmth.
    pub warmth: f32,
    /// 0.0..=1.0: mud cut, presence lift, and balanced de-esser.
    pub clarity: f32,
    /// 0.0..=1.0: soft gate threshold and HPF tightness.
    pub noise_suppression: f32,
    /// 0.0..=1.0: voice compressor density.
    pub density: f32,
}

impl BasicMacros {
    pub fn from_params(p: &DspParams) -> Self {
        let warmth =
            ((p.warmth_drive / 0.65) * 0.6 + ((p.eq_body_db + 2.0) / 6.0) * 0.4).clamp(0.0, 1.0);
        let clarity =
            (((p.eq_presence_db + 1.0) / 6.0) * 0.6 + ((-p.eq_mud_db) / 6.0) * 0.4).clamp(0.0, 1.0);
        let noise_suppression = ((p.gate_threshold_db + 64.0) / 32.0).clamp(0.0, 1.0);
        let density = ((-p.comp_threshold_db - 8.0) / 22.0).clamp(0.0, 1.0);
        Self {
            warmth,
            clarity,
            noise_suppression,
            density,
        }
    }

    pub fn apply_to(&self, p: &mut DspParams) {
        let w = self.warmth.clamp(0.0, 1.0);
        let c = self.clarity.clamp(0.0, 1.0);
        let n = self.noise_suppression.clamp(0.0, 1.0);
        let d = self.density.clamp(0.0, 1.0);

        p.warmth_enabled = w > 0.01;
        p.warmth_drive = w * 0.65;
        p.warmth_tilt_db = -0.3 + w * 3.0;
        p.eq_body_db = -1.0 + w * 5.0;

        p.eq_enabled = true;
        p.eq_mud_db = -0.5 - c * 4.5;
        p.eq_harsh_db = -0.5 - c * 2.5;
        p.eq_presence_db = -0.5 + c * 5.0;
        p.deesser_enabled = true;
        p.deesser_amount = 0.25 + c * 0.55;

        p.gate_enabled = n > 0.02;
        p.gate_threshold_db = -64.0 + n * 32.0;
        p.hpf_enabled = true;
        p.hpf_hz = 70.0 + n * 45.0;

        p.comp_enabled = d > 0.02;
        p.comp_threshold_db = -8.0 - d * 22.0;
        p.comp_ratio = 1.8 + d * 2.7;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_params_stay_within_safe_bounds() {
        let p = DspParams::default();
        assert!(p.hpf_hz >= 40.0 && p.hpf_hz <= 180.0);
        assert!(p.limiter_ceiling_db <= -0.3);
        assert!(p.comp_ratio >= 1.0);
    }

    #[test]
    fn macros_round_trip_stays_bounded() {
        let mut p = DspParams::default();
        let macros = BasicMacros {
            warmth: 0.7,
            clarity: 0.8,
            noise_suppression: 0.6,
            density: 0.5,
        };
        macros.apply_to(&mut p);
        let back = BasicMacros::from_params(&p);
        assert!((0.0..=1.0).contains(&back.warmth));
        assert!((0.0..=1.0).contains(&back.clarity));
        assert!((0.0..=1.0).contains(&back.noise_suppression));
        assert!((0.0..=1.0).contains(&back.density));
    }
}
