#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod autostart;
mod tray;
mod ui;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use eframe::egui::{self, Align, Color32, CornerRadius, FontId, Layout, Pos2, Sense, Vec2};
use velvetvox_core::config::AppConfig;
use velvetvox_core::params::{BasicMacros, DspParams};
use velvetvox_core::state::{EngineStatus, SharedEngineState, SoundCheckMode};

use crate::audio::{AudioDeviceInventory, AudioEngine, DeviceSelection};
use crate::tray::{TrayAction, TrayController, build_status_icon};
use crate::ui::{
    BG_SURFACE, BREEZE_BLUE, STATUS_AMBER, STATUS_GRAY, STATUS_GREEN, STATUS_RED, TEXT_FAINT,
    TEXT_MUTED, TEXT_PRIMARY, breeze_button, breeze_meter, breeze_slider, breeze_switch,
    configure_breeze_style, lerp_color, matte_card,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewTab {
    Basic,
    ExactDsp,
}

struct VelvetVoxApp {
    config_path: PathBuf,
    config: AppConfig,
    config_dirty: bool,
    last_save: Instant,

    state: Arc<SharedEngineState>,
    engine: AudioEngine,
    inventory: AudioDeviceInventory,
    last_inv_refresh: Instant,

    tray: Option<TrayController>,
    window_visible: bool,
    start_minimized: bool,
    initial_hide_done: bool,

    tab: ViewTab,
    macros: BasicMacros,
    dot_color: Color32,
}

impl VelvetVoxApp {
    fn new(cc: &eframe::CreationContext<'_>, start_minimized: bool) -> Self {
        configure_breeze_style(&cc.egui_ctx);

        let config_path = AppConfig::default_path();
        let mut config = AppConfig::load_from(&config_path);
        config.autostart = autostart::is_autostart_enabled();

        let state = Arc::new(SharedEngineState::new(&config.dsp, config.input_channel));
        let engine = AudioEngine::start(
            Arc::clone(&state),
            DeviceSelection {
                input_name: config.input_device.clone(),
                output_name: config.output_device.clone(),
                monitor_name: config.monitor_device.clone(),
            },
        );

        let tray = TrayController::new(state.status()).ok();
        let macros = BasicMacros::from_params(&config.dsp);
        let inventory = engine.inventory();

        Self {
            config_path,
            config,
            config_dirty: false,
            last_save: Instant::now(),
            state,
            engine,
            inventory,
            last_inv_refresh: Instant::now(),
            tray,
            window_visible: !start_minimized,
            start_minimized,
            initial_hide_done: false,
            tab: ViewTab::Basic,
            macros,
            dot_color: STATUS_GRAY,
        }
    }

    fn mark_dsp_dirty(&mut self) {
        self.state.dsp.store(&self.config.dsp);
        self.config_dirty = true;
    }

    fn push_device_selection(&mut self) {
        self.state
            .input_channel
            .store(self.config.input_channel, Ordering::Relaxed);
        self.engine.update_selection(DeviceSelection {
            input_name: self.config.input_device.clone(),
            output_name: self.config.output_device.clone(),
            monitor_name: self.config.monitor_device.clone(),
        });
        self.config_dirty = true;
    }

    fn flush_config_if_needed(&mut self, force: bool) {
        if self.config_dirty && (force || self.last_save.elapsed() >= Duration::from_millis(450)) {
            let _ = self.config.save_to(&self.config_path);
            self.config_dirty = false;
            self.last_save = Instant::now();
        }
    }

    fn handle_tray_events(&mut self, ctx: &egui::Context) {
        let Some(tray) = self.tray.as_mut() else {
            return;
        };
        let status = self.state.status();
        let bypass = self.state.bypass.load(Ordering::Relaxed);
        let muted = self.state.muted.load(Ordering::Relaxed);
        tray.sync_status(status, bypass, muted);

        for act in tray.poll_actions() {
            match act {
                TrayAction::Open => {
                    self.window_visible = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::ToggleBypass => {
                    let prev = self.state.bypass.load(Ordering::Relaxed);
                    self.state.bypass.store(!prev, Ordering::Relaxed);
                }
                TrayAction::ToggleMute => {
                    let prev = self.state.muted.load(Ordering::Relaxed);
                    self.state.muted.store(!prev, Ordering::Relaxed);
                }
                TrayAction::Quit => {
                    self.flush_config_if_needed(true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    std::process::exit(0);
                }
            }
        }
    }

    fn render_header(&mut self, ui: &mut egui::Ui, meters: &velvetvox_core::state::MetersSnapshot) {
        let status = self.state.status();
        let dot_target = match status {
            EngineStatus::Active => STATUS_GREEN,
            EngineStatus::Bypass => STATUS_AMBER,
            EngineStatus::Muted => STATUS_RED,
            EngineStatus::Disconnected => STATUS_GRAY,
        };
        let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.0, 0.1);
        self.dot_color = lerp_color(self.dot_color, dot_target, (dt * 12.0).min(1.0));
        let dot_color = self.dot_color;

        ui.horizontal(|ui| {
            // Quiet status dot + title (no geek pills)
            let (dot_rect, _) = ui.allocate_exact_size(Vec2::new(12.0, 22.0), Sense::hover());
            ui.painter().circle_filled(
                Pos2::new(dot_rect.center().x, dot_rect.center().y),
                4.2,
                dot_color,
            );

            ui.label(
                egui::RichText::new("VelvetVox")
                    .size(15.5)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.label(
                egui::RichText::new(status.label_ru())
                    .size(12.5)
                    .color(TEXT_MUTED),
            );
            let lat_txt = if meters.latency_ms > 0.1 {
                format!("48 kHz · {:.1} мс", meters.latency_ms)
            } else {
                "48 kHz".to_owned()
            };
            ui.label(
                egui::RichText::new(lat_txt)
                    .font(FontId::monospace(11.0))
                    .color(TEXT_FAINT),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // Segmented view switcher with smooth animated underline
                let is_dsp = self.tab == ViewTab::ExactDsp;
                let exact_r =
                    breeze_button(ui, "tab_dsp", "Точный DSP", is_dsp, BREEZE_BLUE, Some(88.0));
                if exact_r.clicked() {
                    self.tab = ViewTab::ExactDsp;
                }
                let basic_r =
                    breeze_button(ui, "tab_basic", "Базовый", !is_dsp, BREEZE_BLUE, Some(74.0));
                if basic_r.clicked() {
                    self.macros = BasicMacros::from_params(&self.config.dsp);
                    self.tab = ViewTab::Basic;
                }

                ui.add_space(4.0);

                let muted = self.state.muted.load(Ordering::Relaxed);
                if breeze_button(ui, "btn_mute", "Mute", muted, STATUS_RED, Some(58.0)).clicked() {
                    self.state.muted.store(!muted, Ordering::Relaxed);
                }

                let bypass = self.state.bypass.load(Ordering::Relaxed);
                if breeze_button(
                    ui,
                    "btn_bypass",
                    "A/B Bypass",
                    bypass,
                    STATUS_AMBER,
                    Some(86.0),
                )
                .clicked()
                {
                    self.state.bypass.store(!bypass, Ordering::Relaxed);
                }
            });
        });
    }

    fn render_routing_and_meters(
        &mut self,
        ui: &mut egui::Ui,
        meters: &velvetvox_core::state::MetersSnapshot,
    ) {
        let mut selection_changed = false;
        let mut refresh_clicked = false;
        matte_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Вход").size(12.0).color(TEXT_MUTED));
                let in_label = if self.inventory.active_input_name.is_empty() {
                    "Поиск Focusrite..."
                } else {
                    self.inventory.active_input_name.as_str()
                };
                egui::ComboBox::from_id_salt("combo_in")
                    .selected_text(egui::RichText::new(in_label).size(12.0))
                    .width(185.0)
                    .show_ui(ui, |ui| {
                        let sel_auto = self.config.input_device.is_none();
                        if ui
                            .selectable_label(sel_auto, "Авто (Focusrite USB)")
                            .clicked()
                        {
                            self.config.input_device = None;
                            selection_changed = true;
                        }
                        for dev in &self.inventory.inputs {
                            let active = self.config.input_device.as_deref() == Some(&dev.name);
                            if ui.selectable_label(active, &dev.name).clicked() {
                                self.config.input_device = Some(dev.name.clone());
                                selection_changed = true;
                            }
                        }
                    });

                let ch1 = self.config.input_channel == 0;
                if breeze_button(
                    ui,
                    "btn_ch",
                    if ch1 { "Ch 1" } else { "Ch 2" },
                    false,
                    BREEZE_BLUE,
                    Some(44.0),
                )
                .clicked()
                {
                    self.config.input_channel = if ch1 { 1 } else { 0 };
                    selection_changed = true;
                }

                ui.label(egui::RichText::new("→").size(12.0).color(TEXT_FAINT));

                let out_label = if self.inventory.active_output_name.is_empty() {
                    "CABLE Input"
                } else {
                    self.inventory.active_output_name.as_str()
                };
                egui::ComboBox::from_id_salt("combo_out")
                    .selected_text(egui::RichText::new(out_label).size(12.0))
                    .width(160.0)
                    .show_ui(ui, |ui| {
                        let sel_auto = self.config.output_device.is_none();
                        if ui
                            .selectable_label(sel_auto, "Авто (CABLE Input)")
                            .clicked()
                        {
                            self.config.output_device = None;
                            selection_changed = true;
                        }
                        for dev in &self.inventory.outputs {
                            let active = self.config.output_device.as_deref() == Some(&dev.name);
                            if ui.selectable_label(active, &dev.name).clicked() {
                                self.config.output_device = Some(dev.name.clone());
                                selection_changed = true;
                            }
                        }
                    });

                if breeze_button(ui, "btn_ref", "↻", false, BREEZE_BLUE, Some(26.0))
                    .on_hover_text("Обновить список устройств")
                    .clicked()
                {
                    refresh_clicked = true;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut auto = self.config.autostart;
                    if breeze_switch(ui, "sw_auto", &mut auto, "Автозапуск").clicked()
                        && autostart::set_autostart(auto).is_ok()
                    {
                        self.config.autostart = auto;
                        self.config_dirty = true;
                    }
                });
            });

            ui.add_space(4.0);

            let in_norm = ((meters.input_db + 60.0) / 60.0).clamp(0.0, 1.0);
            let out_norm = ((meters.output_db + 60.0) / 60.0).clamp(0.0, 1.0);
            let gate_norm = ((-meters.gate_att_db) / 36.0).clamp(0.0, 1.0);
            let gr_norm = ((-meters.comp_gr_db) / 18.0).clamp(0.0, 1.0);

            ui.columns(2, |cols| {
                breeze_meter(
                    &mut cols[0],
                    "m_in",
                    "In",
                    in_norm,
                    &format!("{:>5.1} dB", meters.input_db),
                    BREEZE_BLUE,
                    false,
                );
                breeze_meter(
                    &mut cols[0],
                    "m_gate",
                    "Gate",
                    gate_norm,
                    &format!("{:>5.1} dB", meters.gate_att_db),
                    STATUS_AMBER.gamma_multiply(0.85),
                    true,
                );
                breeze_meter(
                    &mut cols[1],
                    "m_out",
                    "Out",
                    out_norm,
                    &format!("{:>5.1} dB", meters.output_db),
                    if meters.output_db > -1.2 {
                        STATUS_AMBER
                    } else {
                        STATUS_GREEN
                    },
                    false,
                );
                breeze_meter(
                    &mut cols[1],
                    "m_gr",
                    "GR",
                    gr_norm,
                    &format!("{:>5.1} dB", meters.comp_gr_db),
                    BREEZE_BLUE.gamma_multiply(0.85),
                    true,
                );
            });
        });
        if selection_changed {
            self.push_device_selection();
        } else if refresh_clicked {
            self.engine.refresh_devices();
        }
    }

    fn render_dsp_card(&mut self, ui: &mut egui::Ui) {
        matte_card(ui, |ui| match self.tab {
            ViewTab::Basic => self.render_basic_tab(ui),
            ViewTab::ExactDsp => self.render_exact_tab(ui),
        });
    }

    fn render_basic_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut w = self.macros.warmth * 100.0;
        let mut c = self.macros.clarity * 100.0;
        let mut n = self.macros.noise_suppression * 100.0;
        let mut d = self.macros.density * 100.0;

        if breeze_slider(ui, "b_warm", "Тепло и бархат", &mut w, 0.0..=100.0, "%", 0) {
            self.macros.warmth = w / 100.0;
            self.macros.apply_to(&mut self.config.dsp);
            changed = true;
        }
        ui.label(
            egui::RichText::new("  Аналоговая сатурация и низкочастотное тело голоса")
                .size(11.0)
                .color(TEXT_FAINT),
        );
        ui.add_space(2.0);

        if breeze_slider(ui, "b_clar", "Четкость речи", &mut c, 0.0..=100.0, "%", 0) {
            self.macros.clarity = c / 100.0;
            self.macros.apply_to(&mut self.config.dsp);
            changed = true;
        }
        ui.label(
            egui::RichText::new("  Вырез коробочности 250 Гц, присутствие 4.5 кГц и De-Esser")
                .size(11.0)
                .color(TEXT_FAINT),
        );
        ui.add_space(2.0);

        if breeze_slider(ui, "b_noise", "Шумоподавление", &mut n, 0.0..=100.0, "%", 0)
        {
            self.macros.noise_suppression = n / 100.0;
            self.macros.apply_to(&mut self.config.dsp);
            changed = true;
        }
        ui.label(
            egui::RichText::new("  Мягкий Downward Expander и срез гула стола HPF")
                .size(11.0)
                .color(TEXT_FAINT),
        );
        ui.add_space(2.0);

        if breeze_slider(ui, "b_dens", "Плотность", &mut d, 0.0..=100.0, "%", 0) {
            self.macros.density = d / 100.0;
            self.macros.apply_to(&mut self.config.dsp);
            changed = true;
        }
        ui.label(
            egui::RichText::new("  Голосовой компрессор с мягким коленом и авто-громкостью")
                .size(11.0)
                .color(TEXT_FAINT),
        );

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            ui.allocate_ui(Vec2::new(360.0, 22.0), |ui| {
                if breeze_slider(
                    ui,
                    "b_in_gain",
                    "Входной трим",
                    &mut self.config.dsp.input_gain_db,
                    -12.0..=18.0,
                    " dB",
                    1,
                ) {
                    changed = true;
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if breeze_button(
                    ui,
                    "btn_reset",
                    "Сброс Maono AU-A03",
                    false,
                    BREEZE_BLUE,
                    None,
                )
                .clicked()
                {
                    self.config.dsp = DspParams::default();
                    self.macros = BasicMacros::from_params(&self.config.dsp);
                    changed = true;
                }
            });
        });

        if changed {
            self.mark_dsp_dirty();
        }
    }

    fn render_exact_tab(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut reset_clicked = false;
        let p = &mut self.config.dsp;

        ui.columns(2, |cols| {
            // Left column: 1. Input, 2. HPF, 3. Gate, 4. EQ
            let left = &mut cols[0];
            changed |= breeze_slider(
                left,
                "e_ing",
                "1. Input Trim",
                &mut p.input_gain_db,
                -12.0..=18.0,
                " dB",
                1,
            );

            left.horizontal(|ui| {
                changed |= breeze_switch(ui, "e_hpf_en", &mut p.hpf_enabled, "").clicked();
                changed |= breeze_slider(
                    ui,
                    "e_hpf",
                    "2. HPF (24dB)",
                    &mut p.hpf_hz,
                    40.0..=180.0,
                    " Hz",
                    0,
                );
            });

            left.horizontal(|ui| {
                changed |= breeze_switch(ui, "e_gt_en", &mut p.gate_enabled, "").clicked();
                changed |= breeze_slider(
                    ui,
                    "e_gt",
                    "3. Gate Thresh",
                    &mut p.gate_threshold_db,
                    -70.0..=-20.0,
                    " dB",
                    0,
                );
            });

            left.horizontal(|ui| {
                changed |= breeze_switch(ui, "e_eq_en", &mut p.eq_enabled, "").clicked();
                ui.label(
                    egui::RichText::new("4. EQ (Maono AU-A03)")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
            });
            changed |= breeze_slider(
                left,
                "e_eq1",
                "   Тело 115 Гц",
                &mut p.eq_body_db,
                -6.0..=6.0,
                " dB",
                1,
            );
            changed |= breeze_slider(
                left,
                "e_eq2",
                "   Гул 250 Гц",
                &mut p.eq_mud_db,
                -8.0..=4.0,
                " dB",
                1,
            );
            changed |= breeze_slider(
                left,
                "e_eq3",
                "   Резкость 2.2к",
                &mut p.eq_harsh_db,
                -8.0..=4.0,
                " dB",
                1,
            );
            changed |= breeze_slider(
                left,
                "e_eq4",
                "   Присутст. 4.5к",
                &mut p.eq_presence_db,
                -6.0..=6.0,
                " dB",
                1,
            );

            // Right column: 5. De-Esser, 6. Comp, 7. Color, 8. Limiter
            let right = &mut cols[1];
            right.horizontal(|ui| {
                changed |= breeze_switch(ui, "e_de_en", &mut p.deesser_enabled, "").clicked();
                changed |= breeze_slider(
                    ui,
                    "e_de_th",
                    "5. De-Esser",
                    &mut p.deesser_threshold_db,
                    -45.0..=-6.0,
                    " dB",
                    0,
                );
            });
            let mut de_amt = p.deesser_amount * 100.0;
            if breeze_slider(
                right,
                "e_de_am",
                "   Сглаживание",
                &mut de_amt,
                0.0..=100.0,
                "%",
                0,
            ) {
                p.deesser_amount = de_amt / 100.0;
                changed = true;
            }

            right.horizontal(|ui| {
                changed |= breeze_switch(ui, "e_cp_en", &mut p.comp_enabled, "").clicked();
                changed |= breeze_slider(
                    ui,
                    "e_cp_th",
                    "6. Comp Thresh",
                    &mut p.comp_threshold_db,
                    -36.0..=-4.0,
                    " dB",
                    0,
                );
            });
            changed |= breeze_slider(
                right,
                "e_cp_rt",
                "   Ratio",
                &mut p.comp_ratio,
                1.2..=8.0,
                ":1",
                1,
            );

            right.horizontal(|ui| {
                changed |= breeze_switch(ui, "e_wm_en", &mut p.warmth_enabled, "").clicked();
                let mut drv = p.warmth_drive * 100.0;
                if breeze_slider(
                    ui,
                    "e_wm_dr",
                    "7. Color Drive",
                    &mut drv,
                    0.0..=100.0,
                    "%",
                    0,
                ) {
                    p.warmth_drive = drv / 100.0;
                    changed = true;
                }
            });
            changed |= breeze_slider(
                right,
                "e_wm_tl",
                "   Tilt Warmth",
                &mut p.warmth_tilt_db,
                -3.0..=4.0,
                " dB",
                1,
            );

            right.horizontal(|ui| {
                changed |= breeze_switch(ui, "e_lm_en", &mut p.limiter_enabled, "").clicked();
                changed |= breeze_slider(
                    ui,
                    "e_lm",
                    "8. Limiter Ceil",
                    &mut p.limiter_ceiling_db,
                    -6.0..=-0.3,
                    " dB",
                    1,
                );
            });

            right.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if breeze_button(ui, "btn_reset_dsp", "Сброс", false, BREEZE_BLUE, Some(64.0))
                    .clicked()
                {
                    reset_clicked = true;
                }
            });
        });

        if reset_clicked {
            self.config.dsp = DspParams::default();
            self.macros = BasicMacros::from_params(&self.config.dsp);
            changed = true;
        }
        if changed {
            self.macros = BasicMacros::from_params(&self.config.dsp);
            self.mark_dsp_dirty();
        }
    }

    fn render_soundcheck_card(
        &mut self,
        ui: &mut egui::Ui,
        meters: &velvetvox_core::state::MetersSnapshot,
    ) {
        let sc = self.state.soundcheck();
        let mut selection_changed = false;

        matte_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Sound Check")
                        .size(12.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(egui::RichText::new("Монитор:").size(12.0).color(TEXT_MUTED));

                let mon_label = if self.inventory.active_monitor_name.is_empty() {
                    "Авто (Focusrite / Наушники)"
                } else {
                    self.inventory.active_monitor_name.as_str()
                };
                egui::ComboBox::from_id_salt("combo_mon")
                    .selected_text(egui::RichText::new(mon_label).size(12.0))
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        let sel_auto = self.config.monitor_device.is_none();
                        if ui
                            .selectable_label(sel_auto, "Авто (Focusrite / Наушники)")
                            .clicked()
                        {
                            self.config.monitor_device = None;
                            selection_changed = true;
                        }
                        for dev in &self.inventory.outputs {
                            let active = self.config.monitor_device.as_deref() == Some(&dev.name);
                            if ui.selectable_label(active, &dev.name).clicked() {
                                self.config.monitor_device = Some(dev.name.clone());
                                selection_changed = true;
                            }
                        }
                    });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let sidetone_on = sc == SoundCheckMode::Sidetone;
                    if breeze_button(
                        ui,
                        "sc_side",
                        "Sidetone",
                        sidetone_on,
                        BREEZE_BLUE,
                        Some(82.0),
                    )
                    .clicked()
                    {
                        self.state.set_soundcheck(if sidetone_on {
                            SoundCheckMode::Off
                        } else {
                            SoundCheckMode::Sidetone
                        });
                    }

                    let rec_on = sc == SoundCheckMode::LoopRecord;
                    let play_on = sc == SoundCheckMode::LoopPlay;

                    if (play_on || meters.loop_has_audio)
                        && breeze_button(
                            ui,
                            "sc_play",
                            if play_on {
                                "Стоп Loop"
                            } else {
                                "Слушать Loop"
                            },
                            play_on,
                            STATUS_GREEN,
                            Some(104.0),
                        )
                        .clicked()
                    {
                        self.state.set_soundcheck(if play_on {
                            SoundCheckMode::Off
                        } else {
                            SoundCheckMode::LoopPlay
                        });
                    }

                    if breeze_button(
                        ui,
                        "sc_rec",
                        if rec_on {
                            "Стоп запись"
                        } else {
                            "Запись 10 с"
                        },
                        rec_on,
                        STATUS_RED,
                        Some(94.0),
                    )
                    .clicked()
                    {
                        self.state.set_soundcheck(if rec_on {
                            if meters.loop_has_audio {
                                SoundCheckMode::LoopPlay
                            } else {
                                SoundCheckMode::Off
                            }
                        } else {
                            SoundCheckMode::LoopRecord
                        });
                    }
                });
            });

            if matches!(sc, SoundCheckMode::LoopRecord | SoundCheckMode::LoopPlay)
                || meters.loop_has_audio
            {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let label = match sc {
                        SoundCheckMode::LoopRecord => "Запись петли...",
                        SoundCheckMode::LoopPlay => {
                            "Воспроизведение петли (крутите DSP и A/B Bypass)"
                        }
                        _ => "Петля готова",
                    };
                    ui.label(egui::RichText::new(label).size(11.0).color(TEXT_MUTED));
                    let w = (ui.available_width() - 62.0).max(60.0);
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(2), BG_SURFACE);
                    let bar_col = if sc == SoundCheckMode::LoopRecord {
                        STATUS_RED
                    } else {
                        BREEZE_BLUE
                    };
                    let fill_w = rect.width() * meters.loop_progress.clamp(0.0, 1.0);
                    if fill_w > 1.0 {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height())),
                            CornerRadius::same(2),
                            bar_col,
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("{:.1} с", meters.loop_progress * 10.0))
                                .font(FontId::monospace(11.0))
                                .color(TEXT_FAINT),
                        );
                    });
                });
            }
        });
        if selection_changed {
            self.push_device_selection();
        }
    }
}

impl eframe::App for VelvetVoxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.start_minimized && !self.initial_hide_done {
            self.initial_hide_done = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        // Minimize to tray when user clicks X
        if ctx.input(|i| i.viewport().close_requested()) && self.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.window_visible = false;
            self.flush_config_if_needed(true);
        }

        self.handle_tray_events(ctx);
        self.flush_config_if_needed(false);

        if self.last_inv_refresh.elapsed() >= Duration::from_millis(800) {
            self.inventory = self.engine.inventory();
            self.last_inv_refresh = Instant::now();
        }

        if !self.window_visible {
            // Wake periodically only to service tray events cleanly without burning CPU
            ctx.request_repaint_after(Duration::from_millis(200));
            return;
        }

        let meters = self.state.load_meters();

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::ui::BG_WINDOW)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                self.render_header(ui, &meters);
                ui.add_space(6.0);
                self.render_routing_and_meters(ui, &meters);
                ui.add_space(6.0);
                self.render_dsp_card(ui);
                ui.add_space(6.0);
                self.render_soundcheck_card(ui, &meters);
            });

        // Smooth 60 Hz meters & animations while visible
        ctx.request_repaint_after(Duration::from_millis(16));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_config_if_needed(true);
    }
}

fn main() -> eframe::Result<()> {
    let start_minimized = std::env::args().any(|a| a == "--minimized");
    let icon_rgba = build_status_icon(EngineStatus::Active);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("VelvetVox")
            .with_inner_size([680.0, 530.0])
            .with_resizable(false)
            .with_icon(egui::IconData {
                rgba: icon_rgba,
                width: 32,
                height: 32,
            }),
        ..Default::default()
    };

    eframe::run_native(
        "VelvetVox",
        options,
        Box::new(move |cc| Ok(Box::new(VelvetVoxApp::new(cc, start_minimized)))),
    )
}
