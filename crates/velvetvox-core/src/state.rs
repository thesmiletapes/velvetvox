use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use crate::params::DspParams;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum EngineStatus {
    Active = 0,
    Bypass = 1,
    Muted = 2,
    Disconnected = 3,
}

impl EngineStatus {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Active,
            1 => Self::Bypass,
            2 => Self::Muted,
            _ => Self::Disconnected,
        }
    }

    pub fn label_ru(self) -> &'static str {
        match self {
            Self::Active => "Активен",
            Self::Bypass => "До / После",
            Self::Muted => "Заглушен",
            Self::Disconnected => "Отключен",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SoundCheckMode {
    Off = 0,
    Sidetone = 1,
    LoopRecord = 2,
    LoopPlay = 3,
}

impl SoundCheckMode {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Sidetone,
            2 => Self::LoopRecord,
            3 => Self::LoopPlay,
            _ => Self::Off,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MetersSnapshot {
    pub input_db: f32,
    pub output_db: f32,
    pub gate_att_db: f32,
    pub comp_gr_db: f32,
    pub deesser_gr_db: f32,
    pub latency_ms: f32,
    pub loop_progress: f32,
    pub loop_has_audio: bool,
}

/// Lock-free atomic DSP parameter mirror for the real-time audio thread.
pub struct AtomicDspParams {
    input_gain_db: AtomicU32,
    hpf_enabled: AtomicBool,
    hpf_hz: AtomicU32,

    gate_enabled: AtomicBool,
    gate_threshold_db: AtomicU32,
    gate_ratio: AtomicU32,

    eq_enabled: AtomicBool,
    eq_body_hz: AtomicU32,
    eq_body_db: AtomicU32,
    eq_mud_hz: AtomicU32,
    eq_mud_db: AtomicU32,
    eq_harsh_hz: AtomicU32,
    eq_harsh_db: AtomicU32,
    eq_presence_hz: AtomicU32,
    eq_presence_db: AtomicU32,

    deesser_enabled: AtomicBool,
    deesser_threshold_db: AtomicU32,
    deesser_amount: AtomicU32,

    comp_enabled: AtomicBool,
    comp_threshold_db: AtomicU32,
    comp_ratio: AtomicU32,
    comp_attack_ms: AtomicU32,
    comp_release_ms: AtomicU32,

    warmth_enabled: AtomicBool,
    warmth_drive: AtomicU32,
    warmth_tilt_db: AtomicU32,

    limiter_enabled: AtomicBool,
    limiter_ceiling_db: AtomicU32,
}

impl AtomicDspParams {
    pub fn new(p: &DspParams) -> Self {
        let s = Self {
            input_gain_db: AtomicU32::new(0),
            hpf_enabled: AtomicBool::new(true),
            hpf_hz: AtomicU32::new(0),
            gate_enabled: AtomicBool::new(true),
            gate_threshold_db: AtomicU32::new(0),
            gate_ratio: AtomicU32::new(0),
            eq_enabled: AtomicBool::new(true),
            eq_body_hz: AtomicU32::new(0),
            eq_body_db: AtomicU32::new(0),
            eq_mud_hz: AtomicU32::new(0),
            eq_mud_db: AtomicU32::new(0),
            eq_harsh_hz: AtomicU32::new(0),
            eq_harsh_db: AtomicU32::new(0),
            eq_presence_hz: AtomicU32::new(0),
            eq_presence_db: AtomicU32::new(0),
            deesser_enabled: AtomicBool::new(true),
            deesser_threshold_db: AtomicU32::new(0),
            deesser_amount: AtomicU32::new(0),
            comp_enabled: AtomicBool::new(true),
            comp_threshold_db: AtomicU32::new(0),
            comp_ratio: AtomicU32::new(0),
            comp_attack_ms: AtomicU32::new(0),
            comp_release_ms: AtomicU32::new(0),
            warmth_enabled: AtomicBool::new(true),
            warmth_drive: AtomicU32::new(0),
            warmth_tilt_db: AtomicU32::new(0),
            limiter_enabled: AtomicBool::new(true),
            limiter_ceiling_db: AtomicU32::new(0),
        };
        s.store(p);
        s
    }

    pub fn store(&self, p: &DspParams) {
        self.input_gain_db
            .store(p.input_gain_db.to_bits(), Ordering::Relaxed);
        self.hpf_enabled.store(p.hpf_enabled, Ordering::Relaxed);
        self.hpf_hz.store(p.hpf_hz.to_bits(), Ordering::Relaxed);

        self.gate_enabled.store(p.gate_enabled, Ordering::Relaxed);
        self.gate_threshold_db
            .store(p.gate_threshold_db.to_bits(), Ordering::Relaxed);
        self.gate_ratio
            .store(p.gate_ratio.to_bits(), Ordering::Relaxed);

        self.eq_enabled.store(p.eq_enabled, Ordering::Relaxed);
        self.eq_body_hz
            .store(p.eq_body_hz.to_bits(), Ordering::Relaxed);
        self.eq_body_db
            .store(p.eq_body_db.to_bits(), Ordering::Relaxed);
        self.eq_mud_hz
            .store(p.eq_mud_hz.to_bits(), Ordering::Relaxed);
        self.eq_mud_db
            .store(p.eq_mud_db.to_bits(), Ordering::Relaxed);
        self.eq_harsh_hz
            .store(p.eq_harsh_hz.to_bits(), Ordering::Relaxed);
        self.eq_harsh_db
            .store(p.eq_harsh_db.to_bits(), Ordering::Relaxed);
        self.eq_presence_hz
            .store(p.eq_presence_hz.to_bits(), Ordering::Relaxed);
        self.eq_presence_db
            .store(p.eq_presence_db.to_bits(), Ordering::Relaxed);

        self.deesser_enabled
            .store(p.deesser_enabled, Ordering::Relaxed);
        self.deesser_threshold_db
            .store(p.deesser_threshold_db.to_bits(), Ordering::Relaxed);
        self.deesser_amount
            .store(p.deesser_amount.to_bits(), Ordering::Relaxed);

        self.comp_enabled.store(p.comp_enabled, Ordering::Relaxed);
        self.comp_threshold_db
            .store(p.comp_threshold_db.to_bits(), Ordering::Relaxed);
        self.comp_ratio
            .store(p.comp_ratio.to_bits(), Ordering::Relaxed);
        self.comp_attack_ms
            .store(p.comp_attack_ms.to_bits(), Ordering::Relaxed);
        self.comp_release_ms
            .store(p.comp_release_ms.to_bits(), Ordering::Relaxed);

        self.warmth_enabled
            .store(p.warmth_enabled, Ordering::Relaxed);
        self.warmth_drive
            .store(p.warmth_drive.to_bits(), Ordering::Relaxed);
        self.warmth_tilt_db
            .store(p.warmth_tilt_db.to_bits(), Ordering::Relaxed);

        self.limiter_enabled
            .store(p.limiter_enabled, Ordering::Relaxed);
        self.limiter_ceiling_db
            .store(p.limiter_ceiling_db.to_bits(), Ordering::Relaxed);
    }

    pub fn load(&self) -> DspParams {
        DspParams {
            input_gain_db: f32::from_bits(self.input_gain_db.load(Ordering::Relaxed)),
            hpf_enabled: self.hpf_enabled.load(Ordering::Relaxed),
            hpf_hz: f32::from_bits(self.hpf_hz.load(Ordering::Relaxed)),

            gate_enabled: self.gate_enabled.load(Ordering::Relaxed),
            gate_threshold_db: f32::from_bits(self.gate_threshold_db.load(Ordering::Relaxed)),
            gate_ratio: f32::from_bits(self.gate_ratio.load(Ordering::Relaxed)),

            eq_enabled: self.eq_enabled.load(Ordering::Relaxed),
            eq_body_hz: f32::from_bits(self.eq_body_hz.load(Ordering::Relaxed)),
            eq_body_db: f32::from_bits(self.eq_body_db.load(Ordering::Relaxed)),
            eq_mud_hz: f32::from_bits(self.eq_mud_hz.load(Ordering::Relaxed)),
            eq_mud_db: f32::from_bits(self.eq_mud_db.load(Ordering::Relaxed)),
            eq_harsh_hz: f32::from_bits(self.eq_harsh_hz.load(Ordering::Relaxed)),
            eq_harsh_db: f32::from_bits(self.eq_harsh_db.load(Ordering::Relaxed)),
            eq_presence_hz: f32::from_bits(self.eq_presence_hz.load(Ordering::Relaxed)),
            eq_presence_db: f32::from_bits(self.eq_presence_db.load(Ordering::Relaxed)),

            deesser_enabled: self.deesser_enabled.load(Ordering::Relaxed),
            deesser_threshold_db: f32::from_bits(self.deesser_threshold_db.load(Ordering::Relaxed)),
            deesser_amount: f32::from_bits(self.deesser_amount.load(Ordering::Relaxed)),

            comp_enabled: self.comp_enabled.load(Ordering::Relaxed),
            comp_threshold_db: f32::from_bits(self.comp_threshold_db.load(Ordering::Relaxed)),
            comp_ratio: f32::from_bits(self.comp_ratio.load(Ordering::Relaxed)),
            comp_attack_ms: f32::from_bits(self.comp_attack_ms.load(Ordering::Relaxed)),
            comp_release_ms: f32::from_bits(self.comp_release_ms.load(Ordering::Relaxed)),

            warmth_enabled: self.warmth_enabled.load(Ordering::Relaxed),
            warmth_drive: f32::from_bits(self.warmth_drive.load(Ordering::Relaxed)),
            warmth_tilt_db: f32::from_bits(self.warmth_tilt_db.load(Ordering::Relaxed)),

            limiter_enabled: self.limiter_enabled.load(Ordering::Relaxed),
            limiter_ceiling_db: f32::from_bits(self.limiter_ceiling_db.load(Ordering::Relaxed)),
        }
    }
}

/// Shared lock-free state between the audio engine, tray, and GUI.
pub struct SharedEngineState {
    pub bypass: AtomicBool,
    pub muted: AtomicBool,
    pub connected: AtomicBool,
    pub monitor_connected: AtomicBool,
    pub soundcheck_mode: AtomicU8,
    pub loop_has_audio: AtomicBool,
    pub loop_clear_requested: AtomicBool,
    pub input_channel: AtomicU8,
    pub dsp: AtomicDspParams,

    input_db: AtomicU32,
    output_db: AtomicU32,
    gate_att_db: AtomicU32,
    comp_gr_db: AtomicU32,
    deesser_gr_db: AtomicU32,
    latency_ms: AtomicU32,
    loop_progress: AtomicU32,
}

impl SharedEngineState {
    pub fn new(initial: &DspParams, input_channel: u8) -> Self {
        Self {
            bypass: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            connected: AtomicBool::new(false),
            monitor_connected: AtomicBool::new(false),
            soundcheck_mode: AtomicU8::new(SoundCheckMode::Off as u8),
            loop_has_audio: AtomicBool::new(false),
            loop_clear_requested: AtomicBool::new(false),
            input_channel: AtomicU8::new(input_channel),
            dsp: AtomicDspParams::new(initial),

            input_db: AtomicU32::new((-90.0_f32).to_bits()),
            output_db: AtomicU32::new((-90.0_f32).to_bits()),
            gate_att_db: AtomicU32::new((0.0_f32).to_bits()),
            comp_gr_db: AtomicU32::new((0.0_f32).to_bits()),
            deesser_gr_db: AtomicU32::new((0.0_f32).to_bits()),
            latency_ms: AtomicU32::new((0.0_f32).to_bits()),
            loop_progress: AtomicU32::new((0.0_f32).to_bits()),
        }
    }

    pub fn status(&self) -> EngineStatus {
        if !self.connected.load(Ordering::Relaxed) {
            EngineStatus::Disconnected
        } else if self.muted.load(Ordering::Relaxed) {
            EngineStatus::Muted
        } else if self.bypass.load(Ordering::Relaxed) {
            EngineStatus::Bypass
        } else {
            EngineStatus::Active
        }
    }

    pub fn soundcheck(&self) -> SoundCheckMode {
        SoundCheckMode::from_u8(self.soundcheck_mode.load(Ordering::Relaxed))
    }

    pub fn set_soundcheck(&self, mode: SoundCheckMode) {
        self.soundcheck_mode.store(mode as u8, Ordering::Relaxed);
    }

    pub fn store_meters(&self, m: &MetersSnapshot) {
        self.input_db.store(m.input_db.to_bits(), Ordering::Relaxed);
        self.output_db
            .store(m.output_db.to_bits(), Ordering::Relaxed);
        self.gate_att_db
            .store(m.gate_att_db.to_bits(), Ordering::Relaxed);
        self.comp_gr_db
            .store(m.comp_gr_db.to_bits(), Ordering::Relaxed);
        self.deesser_gr_db
            .store(m.deesser_gr_db.to_bits(), Ordering::Relaxed);
        self.latency_ms
            .store(m.latency_ms.to_bits(), Ordering::Relaxed);
        self.loop_progress
            .store(m.loop_progress.to_bits(), Ordering::Relaxed);
        self.loop_has_audio
            .store(m.loop_has_audio, Ordering::Relaxed);
    }

    pub fn load_meters(&self) -> MetersSnapshot {
        MetersSnapshot {
            input_db: f32::from_bits(self.input_db.load(Ordering::Relaxed)),
            output_db: f32::from_bits(self.output_db.load(Ordering::Relaxed)),
            gate_att_db: f32::from_bits(self.gate_att_db.load(Ordering::Relaxed)),
            comp_gr_db: f32::from_bits(self.comp_gr_db.load(Ordering::Relaxed)),
            deesser_gr_db: f32::from_bits(self.deesser_gr_db.load(Ordering::Relaxed)),
            latency_ms: f32::from_bits(self.latency_ms.load(Ordering::Relaxed)),
            loop_progress: f32::from_bits(self.loop_progress.load(Ordering::Relaxed)),
            loop_has_audio: self.loop_has_audio.load(Ordering::Relaxed),
        }
    }
}
