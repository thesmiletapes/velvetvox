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
use velvetvox_core::params::{BasicMacros, DspHistory, DspParams};
use velvetvox_core::state::{EngineStatus, MetersSnapshot, SharedEngineState, SoundCheckMode};

use crate::audio::{AudioDeviceInventory, AudioEngine, DeviceSelection};
use crate::tray::{TrayAction, TrayController, build_status_icon};
use crate::ui::{
    BG_SURFACE, BREEZE_BLUE, STATUS_AMBER, STATUS_GRAY, STATUS_GREEN, STATUS_RED, SliderOutcome,
    SliderSpec, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, attach_tooltip, breeze_button, breeze_meter,
    breeze_refresh_button, breeze_segmented, breeze_slider, breeze_switch, configure_breeze_style,
    draw_arrow_right, lerp_color, matte_card, stage_card, truncate_to_width,
};

const WINDOW_WIDTH: f32 = 688.0;
const INITIAL_HEIGHT: f32 = 432.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewTab {
    Basic,
    ExactDsp,
}

#[derive(Default)]
struct DragBatch {
    changed: bool,
    drag_started: bool,
    dragging: bool,
    drag_stopped: bool,
}

impl DragBatch {
    fn absorb(&mut self, o: SliderOutcome) {
        self.changed |= o.changed;
        self.drag_started |= o.drag_started;
        self.dragging |= o.dragging;
        self.drag_stopped |= o.drag_stopped;
    }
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
    history: DspHistory,
    drag_snapshot: Option<DspParams>,
    dot_color: Color32,
    last_window_h: f32,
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
            history: DspHistory::new(64),
            drag_snapshot: None,
            dot_color: STATUS_GRAY,
            last_window_h: INITIAL_HEIGHT,
        }
    }

    fn mark_dsp_dirty(&mut self) {
        self.state.dsp.store(&self.config.dsp);
        self.config_dirty = true;
    }

    fn finalize_dsp_batch(&mut self, before_frame: DspParams, batch: DragBatch) {
        if batch.drag_started && self.drag_snapshot.is_none() {
            self.drag_snapshot = Some(before_frame.clone());
        }
        if batch.changed {
            self.mark_dsp_dirty();
        }
        if batch.drag_stopped {
            if let Some(snap) = self.drag_snapshot.take() {
                self.history.record(snap, &self.config.dsp);
            }
        } else if batch.changed && !batch.dragging && self.drag_snapshot.is_none() {
            self.history.record(before_frame, &self.config.dsp);
        }
    }

    fn handle_undo_redo(&mut self, ctx: &egui::Context) {
        let mut do_undo = false;
        let mut do_redo = false;
        ctx.input(|i| {
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } = ev
                {
                    let is_z = *key == egui::Key::Z || *physical_key == Some(egui::Key::Z);
                    let is_y = *key == egui::Key::Y || *physical_key == Some(egui::Key::Y);
                    if modifiers.command && is_z {
                        if modifiers.shift {
                            do_redo = true;
                        } else {
                            do_undo = true;
                        }
                    } else if modifiers.command && is_y && !modifiers.shift {
                        do_redo = true;
                    }
                }
            }
        });

        if do_undo {
            self.drag_snapshot = None;
            if let Some(prev) = self.history.undo(&self.config.dsp) {
                self.config.dsp = prev;
                self.macros = BasicMacros::from_params(&self.config.dsp);
                self.mark_dsp_dirty();
            }
        } else if do_redo {
            self.drag_snapshot = None;
            if let Some(next) = self.history.redo(&self.config.dsp) {
                self.config.dsp = next;
                self.macros = BasicMacros::from_params(&self.config.dsp);
                self.mark_dsp_dirty();
            }
        }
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

    fn render_header(&mut self, ui: &mut egui::Ui, meters: &MetersSnapshot) {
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
            let (dot_rect, dot_resp) = ui.allocate_exact_size(Vec2::new(14.0, 26.0), Sense::hover());
            let sc_rec = self.state.soundcheck() == SoundCheckMode::LoopRecord;
            if sc_rec {
                let pulse =
                    (ui.ctx().input(|i| i.time) as f32 * 5.0).sin() * 0.5 + 0.5;
                ui.painter().circle_filled(
                    Pos2::new(dot_rect.center().x, dot_rect.center().y),
                    6.0 + 2.5 * pulse,
                    Color32::from_rgba_unmultiplied(
                        STATUS_RED.r(),
                        STATUS_RED.g(),
                        STATUS_RED.b(),
                        (90.0 * (1.0 - pulse)) as u8,
                    ),
                );
            }
            ui.painter().circle_filled(
                Pos2::new(dot_rect.center().x, dot_rect.center().y),
                4.3,
                if sc_rec { STATUS_RED } else { dot_color },
            );
            attach_tooltip(
                dot_resp,
                "Индикатор состояния: зеленый - обработка активна, оранжевый - режим сравнения, красный - микрофон заглушен",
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
            let lat_r = ui.label(
                egui::RichText::new(lat_txt)
                    .font(FontId::monospace(11.0))
                    .color(TEXT_FAINT),
            );
            attach_tooltip(lat_r, "Рабочая частота обработки и задержка тракта");

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let is_dsp = self.tab == ViewTab::ExactDsp;
                let (basic_r, exact_r) =
                    breeze_segmented(ui, "view_tabs", "Базовый", "Точный DSP", is_dsp);
                if exact_r.clicked() {
                    self.tab = ViewTab::ExactDsp;
                }
                if basic_r.clicked() {
                    self.macros = BasicMacros::from_params(&self.config.dsp);
                    self.tab = ViewTab::Basic;
                }
                attach_tooltip(basic_r, "4 понятных регулятора для быстрой настройки");
                attach_tooltip(exact_r, "Тонкая настройка каждого звена обработки голоса");

                ui.add_space(4.0);

                let muted = self.state.muted.load(Ordering::Relaxed);
                if breeze_button(
                    ui,
                    "btn_mute",
                    "Заглушить",
                    muted,
                    STATUS_RED,
                    Some(80.0),
                    "Отключить передачу звука с микрофона в звонки (настройки не сбрасываются)",
                )
                .clicked()
                {
                    self.state.muted.store(!muted, Ordering::Relaxed);
                }

                let bypass = self.state.bypass.load(Ordering::Relaxed);
                if breeze_button(
                    ui,
                    "btn_bypass",
                    "Сравнить",
                    bypass,
                    STATUS_AMBER,
                    Some(76.0),
                    "Временно отключить обработку (До / После), чтобы услышать чистый микрофон",
                )
                .clicked()
                {
                    self.state.bypass.store(!bypass, Ordering::Relaxed);
                }
            });
        });
    }

    fn render_routing_and_meters(&mut self, ui: &mut egui::Ui, meters: &MetersSnapshot) {
        let mut selection_changed = false;
        let mut refresh_clicked = false;
        matte_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(egui::RichText::new("Вход").size(12.0).color(TEXT_MUTED));

                let in_label = if self.inventory.active_input_name.is_empty() {
                    "Поиск микрофона..."
                } else {
                    self.inventory.active_input_name.as_str()
                };
                let in_short = truncate_to_width(ui, in_label, 166.0, 12.0);
                let in_combo = egui::ComboBox::from_id_salt("combo_in")
                    .selected_text(egui::RichText::new(in_short).size(12.0))
                    .width(210.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        let sel_auto = self.config.input_device.is_none();
                        if ui
                            .selectable_label(sel_auto, "Авто (основной микрофон)")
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
                attach_tooltip(
                    in_combo.response,
                    &format!("Физический микрофон на входе: {in_label}"),
                );

                let ch1 = self.config.input_channel == 0;
                if breeze_button(
                    ui,
                    "btn_ch",
                    if ch1 { "Кан. 1" } else { "Кан. 2" },
                    false,
                    BREEZE_BLUE,
                    Some(56.0),
                    "Выбор канала аудиокарты: 1 - микрофонный XLR-вход, 2 - линейный/инструментальный. Для обычного USB-микрофона оставьте 1",
                )
                .clicked()
                {
                    self.config.input_channel = if ch1 { 1 } else { 0 };
                    selection_changed = true;
                }

                draw_arrow_right(ui, TEXT_FAINT);

                let out_label = if self.inventory.active_output_name.is_empty() {
                    "Виртуальный выход"
                } else {
                    self.inventory.active_output_name.as_str()
                };
                let out_short = truncate_to_width(ui, out_label, 174.0, 12.0);
                let out_combo = egui::ComboBox::from_id_salt("combo_out")
                    .selected_text(egui::RichText::new(out_short).size(12.0))
                    .width(218.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        let sel_auto = self.config.output_device.is_none();
                        if ui
                            .selectable_label(sel_auto, "Авто (виртуальный выход)")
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
                attach_tooltip(
                    out_combo.response,
                    &format!("Виртуальный микрофон для звонков: {out_label}"),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if breeze_refresh_button(ui, "btn_ref", "Обновить список устройств").clicked() {
                        refresh_clicked = true;
                    }
                });
            });

            ui.add_space(6.0);

            let in_norm = ((meters.input_db + 60.0) / 60.0).clamp(0.0, 1.0);
            let out_norm = ((meters.output_db + 60.0) / 60.0).clamp(0.0, 1.0);
            let gate_norm = ((-meters.gate_att_db) / 36.0).clamp(0.0, 1.0);
            let gr_norm = ((-meters.comp_gr_db) / 18.0).clamp(0.0, 1.0);

            ui.columns(2, |cols| {
                breeze_meter(
                    &mut cols[0],
                    "m_in",
                    "Вход",
                    in_norm,
                    &format!("{:>5.1} dB", meters.input_db),
                    BREEZE_BLUE,
                    false,
                    "Уровень исходного сигнала с микрофона до обработки",
                );
                breeze_meter(
                    &mut cols[1],
                    "m_out",
                    "Выход",
                    out_norm,
                    &format!("{:>5.1} dB", meters.output_db),
                    if meters.output_db > -1.2 {
                        STATUS_AMBER
                    } else {
                        STATUS_GREEN
                    },
                    false,
                    "Итоговый уровень голоса на выходе в звонок (ограничен потолком лимитера)",
                );

                if self.tab == ViewTab::ExactDsp {
                    breeze_meter(
                        &mut cols[0],
                        "m_gate",
                        "Шумодав",
                        gate_norm,
                        &format!("{:>5.1} dB", meters.gate_att_db),
                        STATUS_AMBER.gamma_multiply(0.85),
                        true,
                        "Текущее ослабление фонового шума в паузах речи",
                    );
                    breeze_meter(
                        &mut cols[1],
                        "m_gr",
                        "Сжатие",
                        gr_norm,
                        &format!("{:>5.1} dB", meters.comp_gr_db),
                        BREEZE_BLUE.gamma_multiply(0.85),
                        true,
                        "Сколько децибел компрессор сгладил на громких пиках голоса (GR)",
                    );
                }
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
        let before_frame = self.config.dsp.clone();
        let def_params = DspParams::default();
        let def_macros = BasicMacros::from_params(&def_params);
        let mut batch = DragBatch::default();

        let mut w = self.macros.warmth * 100.0;
        let mut c = self.macros.clarity * 100.0;
        let mut n = self.macros.noise_suppression * 100.0;
        let mut d = self.macros.density * 100.0;

        let lw = 128.0;
        let vw = 58.0;

        let r_w = breeze_slider(
            ui,
            SliderSpec {
                id_salt: "b_warm",
                label: "Тепло",
                range: 0.0..=100.0,
                default_value: def_macros.warmth * 100.0,
                unit: "%",
                decimals: 0,
                label_width: lw,
                value_width: vw,
                enabled: true,
                tooltip: "Аналоговая насыщенность и низкочастотное тело голоса. Двойной клик - сброс, Shift - точная подстройка",
            },
            &mut w,
        );
        batch.absorb(r_w);
        if r_w.changed {
            self.macros.warmth = w / 100.0;
            self.macros.apply_to(&mut self.config.dsp);
        }

        ui.add_space(4.0);

        let r_c = breeze_slider(
            ui,
            SliderSpec {
                id_salt: "b_clar",
                label: "Четкость речи",
                range: 0.0..=100.0,
                default_value: def_macros.clarity * 100.0,
                unit: "%",
                decimals: 0,
                label_width: lw,
                value_width: vw,
                enabled: true,
                tooltip: "Убирает коробочность, добавляет разборчивости и смягчает резкие свистящие \"с/ш\"",
            },
            &mut c,
        );
        batch.absorb(r_c);
        if r_c.changed {
            self.macros.clarity = c / 100.0;
            self.macros.apply_to(&mut self.config.dsp);
        }

        ui.add_space(4.0);

        let r_n = breeze_slider(
            ui,
            SliderSpec {
                id_salt: "b_noise",
                label: "Шумоподавление",
                range: 0.0..=100.0,
                default_value: def_macros.noise_suppression * 100.0,
                unit: "%",
                decimals: 0,
                label_width: lw,
                value_width: vw,
                enabled: true,
                tooltip: "Срезает низкий гул стола и плавно приглушает шум комнаты и клавиатуры в паузах",
            },
            &mut n,
        );
        batch.absorb(r_n);
        if r_n.changed {
            self.macros.noise_suppression = n / 100.0;
            self.macros.apply_to(&mut self.config.dsp);
        }

        ui.add_space(4.0);

        let r_d = breeze_slider(
            ui,
            SliderSpec {
                id_salt: "b_dens",
                label: "Плотность",
                range: 0.0..=100.0,
                default_value: def_macros.density * 100.0,
                unit: "%",
                decimals: 0,
                label_width: lw,
                value_width: vw,
                enabled: true,
                tooltip: "Мягко выравнивает громкость речи: тихие слова слышно лучше, громкие не бьют по ушам",
            },
            &mut d,
        );
        batch.absorb(r_d);
        if r_d.changed {
            self.macros.density = d / 100.0;
            self.macros.apply_to(&mut self.config.dsp);
        }

        ui.add_space(6.0);
        ui.separator();
        ui.add_space(6.0);

        let r_in = breeze_slider(
            ui,
            SliderSpec {
                id_salt: "b_in_gain",
                label: "Входной трим",
                range: -12.0..=18.0,
                default_value: def_params.input_gain_db,
                unit: " dB",
                decimals: 1,
                label_width: lw,
                value_width: vw,
                enabled: true,
                tooltip: "Усиление или ослабление микрофона до всей цепочки обработки",
            },
            &mut self.config.dsp.input_gain_db,
        );
        batch.absorb(r_in);

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if breeze_button(
                    ui,
                    "btn_reset",
                    "Сбросить настройки",
                    false,
                    BREEZE_BLUE,
                    None,
                    "Вернуть все параметры обработки голоса к заводским значениям",
                )
                .clicked()
                {
                    self.config.dsp = DspParams::default();
                    self.macros = BasicMacros::from_params(&self.config.dsp);
                    batch.changed = true;
                }
            });
        });

        self.finalize_dsp_batch(before_frame, batch);
    }

    fn render_exact_tab(&mut self, ui: &mut egui::Ui) {
        let before_frame = self.config.dsp.clone();
        let def = DspParams::default();
        let mut batch = DragBatch::default();

        let lw = 116.0;
        let vw = 58.0;

        ui.columns(2, |cols| {
            // Left column: Cleanup & EQ
            let left = &mut cols[0];
            stage_card(left, |ui| {
                let p = &mut self.config.dsp;
                ui.label(
                    egui::RichText::new("Очистка сигнала")
                        .size(12.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(2.0);

                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_ing",
                        label: "Входной трим",
                        range: -12.0..=18.0,
                        default_value: def.input_gain_db,
                        unit: " dB",
                        decimals: 1,
                        label_width: lw,
                        value_width: vw,
                        enabled: true,
                        tooltip: "Цифровое усиление сигнала перед фильтрацией и динамикой",
                    },
                    &mut p.input_gain_db,
                ));

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Срез гула (HPF)").size(11.5).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if breeze_switch(
                            ui,
                            "e_hpf_en",
                            &mut p.hpf_enabled,
                            "",
                            "Включить обрезной фильтр низких частот 24 dB/окт",
                        )
                        .clicked()
                        {
                            batch.changed = true;
                        }
                    });
                });
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_hpf",
                        label: "Частота",
                        range: 40.0..=180.0,
                        default_value: def.hpf_hz,
                        unit: " Hz",
                        decimals: 0,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.hpf_enabled,
                        tooltip: "Отсекает гул стола, вибрации стойки и задувания ниже заданной частоты",
                    },
                    &mut p.hpf_hz,
                ));

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Шумодав (Gate)").size(11.5).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if breeze_switch(
                            ui,
                            "e_gt_en",
                            &mut p.gate_enabled,
                            "",
                            "Включить мягкий экспандер для подавления шума в паузах",
                        )
                        .clicked()
                        {
                            batch.changed = true;
                        }
                    });
                });
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_gt",
                        label: "Порог",
                        range: -70.0..=-20.0,
                        default_value: def.gate_threshold_db,
                        unit: " dB",
                        decimals: 0,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.gate_enabled,
                        tooltip: "Сигнал тише этого порога плавно приглушается (выше - жестче отсечение шума)",
                    },
                    &mut p.gate_threshold_db,
                ));
            });

            left.add_space(6.0);

            stage_card(left, |ui| {
                let p = &mut self.config.dsp;
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new("Эквалайзер")
                            .size(12.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if breeze_switch(
                            ui,
                            "e_eq_en",
                            &mut p.eq_enabled,
                            "",
                            "Включить 4-полосный параметрический эквалайзер",
                        )
                        .clicked()
                        {
                            batch.changed = true;
                        }
                    });
                });
                ui.add_space(2.0);

                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_eq1",
                        label: "Тело 115 Гц",
                        range: -6.0..=6.0,
                        default_value: def.eq_body_db,
                        unit: " dB",
                        decimals: 1,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.eq_enabled,
                        tooltip: "Добавляет голосу грудную глубину и плотность",
                    },
                    &mut p.eq_body_db,
                ));
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_eq2",
                        label: "Гул 250 Гц",
                        range: -8.0..=4.0,
                        default_value: def.eq_mud_db,
                        unit: " dB",
                        decimals: 1,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.eq_enabled,
                        tooltip: "Убирает бубнеж и \"коробочный\" призвук комнаты (обычно в минус)",
                    },
                    &mut p.eq_mud_db,
                ));
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_eq3",
                        label: "Резкость 2.2 кГц",
                        range: -8.0..=4.0,
                        default_value: def.eq_harsh_db,
                        unit: " dB",
                        decimals: 1,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.eq_enabled,
                        tooltip: "Смягчает крикливую верхнюю середину",
                    },
                    &mut p.eq_harsh_db,
                ));
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_eq4",
                        label: "Четкость 4.5 кГц",
                        range: -6.0..=6.0,
                        default_value: def.eq_presence_db,
                        unit: " dB",
                        decimals: 1,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.eq_enabled,
                        tooltip: "Подчеркивает артикуляцию и разборчивость речи",
                    },
                    &mut p.eq_presence_db,
                ));
            });

            // Right column: Dynamics & Color/Protection
            let right = &mut cols[1];
            stage_card(right, |ui| {
                let p = &mut self.config.dsp;
                ui.label(
                    egui::RichText::new("Динамика")
                        .size(12.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(2.0);

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Де-эссер (С / Ш)").size(11.5).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if breeze_switch(
                            ui,
                            "e_de_en",
                            &mut p.deesser_enabled,
                            "",
                            "Включить подавление резких свистящих звуков",
                        )
                        .clicked()
                        {
                            batch.changed = true;
                        }
                    });
                });
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_de_th",
                        label: "Порог",
                        range: -45.0..=-6.0,
                        default_value: def.deesser_threshold_db,
                        unit: " dB",
                        decimals: 0,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.deesser_enabled,
                        tooltip: "Уровень срабатывания на шипящих и свистящих согласных (5.5-8.5 кГц)",
                    },
                    &mut p.deesser_threshold_db,
                ));
                let mut de_amt = p.deesser_amount * 100.0;
                let r_de_am = breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_de_am",
                        label: "Смягчение",
                        range: 0.0..=100.0,
                        default_value: def.deesser_amount * 100.0,
                        unit: "%",
                        decimals: 0,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.deesser_enabled,
                        tooltip: "Глубина ослабления резких \"с\" и \"ц\"",
                    },
                    &mut de_amt,
                );
                batch.absorb(r_de_am);
                if r_de_am.changed {
                    p.deesser_amount = de_amt / 100.0;
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Компрессор").size(11.5).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if breeze_switch(
                            ui,
                            "e_cp_en",
                            &mut p.comp_enabled,
                            "",
                            "Включить голосовой компрессор с авто-компенсацией громкости",
                        )
                        .clicked()
                        {
                            batch.changed = true;
                        }
                    });
                });
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_cp_th",
                        label: "Порог",
                        range: -36.0..=-4.0,
                        default_value: def.comp_threshold_db,
                        unit: " dB",
                        decimals: 0,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.comp_enabled,
                        tooltip: "Ниже порог - плотнее выравнивание громкости речи",
                    },
                    &mut p.comp_threshold_db,
                ));
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_cp_rt",
                        label: "Степень",
                        range: 1.2..=8.0,
                        default_value: def.comp_ratio,
                        unit: ":1",
                        decimals: 1,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.comp_enabled,
                        tooltip: "Насколько сильно сжимаются громкие пики выше порога",
                    },
                    &mut p.comp_ratio,
                ));
            });

            right.add_space(6.0);

            stage_card(right, |ui| {
                let p = &mut self.config.dsp;
                ui.label(
                    egui::RichText::new("Окрас и защита")
                        .size(12.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(2.0);

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Аналоговое тепло").size(11.5).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if breeze_switch(
                            ui,
                            "e_wm_en",
                            &mut p.warmth_enabled,
                            "",
                            "Включить мягкое аналоговое насыщение и тональный баланс",
                        )
                        .clicked()
                        {
                            batch.changed = true;
                        }
                    });
                });
                let mut drv = p.warmth_drive * 100.0;
                let r_drv = breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_wm_dr",
                        label: "Насыщение",
                        range: 0.0..=100.0,
                        default_value: def.warmth_drive * 100.0,
                        unit: "%",
                        decimals: 0,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.warmth_enabled,
                        tooltip: "Мягкая сатурация для плотного \"бархатного\" тембра",
                    },
                    &mut drv,
                );
                batch.absorb(r_drv);
                if r_drv.changed {
                    p.warmth_drive = drv / 100.0;
                }
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_wm_tl",
                        label: "Тон",
                        range: -3.0..=4.0,
                        default_value: def.warmth_tilt_db,
                        unit: " dB",
                        decimals: 1,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.warmth_enabled,
                        tooltip: "Наклон тембра в сторону мягких низких или светлых высоких частот",
                    },
                    &mut p.warmth_tilt_db,
                ));

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Лимитер").size(11.5).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if breeze_switch(
                            ui,
                            "e_lm_en",
                            &mut p.limiter_enabled,
                            "",
                            "Включить защиту от перегрузки (клиппинга) на выходе",
                        )
                        .clicked()
                        {
                            batch.changed = true;
                        }
                    });
                });
                batch.absorb(breeze_slider(
                    ui,
                    SliderSpec {
                        id_salt: "e_lm",
                        label: "Потолок",
                        range: -6.0..=-0.3,
                        default_value: def.limiter_ceiling_db,
                        unit: " dB",
                        decimals: 1,
                        label_width: lw,
                        value_width: vw,
                        enabled: p.limiter_enabled,
                        tooltip: "Максимальный уровень сигнала, выше которого лимитер не пропустит даже громкий смех",
                    },
                    &mut p.limiter_ceiling_db,
                ));
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if breeze_button(
                    ui,
                    "btn_reset_dsp",
                    "Сбросить настройки",
                    false,
                    BREEZE_BLUE,
                    None,
                    "Вернуть все параметры обработки голоса к заводским значениям",
                )
                .clicked()
                {
                    self.config.dsp = DspParams::default();
                    batch.changed = true;
                }
            });
        });

        if batch.changed {
            self.macros = BasicMacros::from_params(&self.config.dsp);
        }
        self.finalize_dsp_batch(before_frame, batch);
    }

    fn render_soundcheck_card(&mut self, ui: &mut egui::Ui, meters: &MetersSnapshot) {
        let sc = self.state.soundcheck();
        let mut selection_changed = false;

        matte_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Проверка звука")
                        .size(12.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let sidetone_on = sc == SoundCheckMode::Sidetone;
                    if breeze_button(
                        ui,
                        "sc_side",
                        "Себя (Live)",
                        sidetone_on,
                        BREEZE_BLUE,
                        Some(92.0),
                        "Слышать свой обработанный голос в наушниках в реальном времени (не идет в звонки)",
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
                            if play_on { "Стоп" } else { "Слушать" },
                            play_on,
                            STATUS_GREEN,
                            Some(78.0),
                            "Крутить записанную фразу по кругу в наушники и подстраивать голос без микрофона",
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
                        Some(96.0),
                        "Записать короткую фразу (до 10 с) для цикличной проверки настроек (в звонки не попадает)",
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

            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(egui::RichText::new("Наушники").size(12.0).color(TEXT_MUTED));

                let mon_label = if self.inventory.active_monitor_name.is_empty() {
                    "Авто (наушники / монитор)"
                } else {
                    self.inventory.active_monitor_name.as_str()
                };
                let mon_short = truncate_to_width(ui, mon_label, 238.0, 12.0);
                let mon_combo = egui::ComboBox::from_id_salt("combo_mon")
                    .selected_text(egui::RichText::new(mon_short).size(12.0))
                    .width(282.0)
                    .truncate()
                    .show_ui(ui, |ui| {
                        let sel_auto = self.config.monitor_device.is_none();
                        if ui
                            .selectable_label(sel_auto, "Авто (наушники / монитор)")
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
                attach_tooltip(
                    mon_combo.response,
                    &format!("Устройство для прослушивания проверки звука: {mon_label}"),
                );
            });

            if matches!(sc, SoundCheckMode::LoopRecord | SoundCheckMode::LoopPlay)
                || meters.loop_has_audio
            {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let label = match sc {
                        SoundCheckMode::LoopRecord => "Запись тестовой фразы...",
                        SoundCheckMode::LoopPlay => {
                            "Воспроизведение петли (сравнивайте через \"Сравнить\")"
                        }
                        _ => "Тестовая запись готова",
                    };
                    ui.label(egui::RichText::new(label).size(11.0).color(TEXT_MUTED));
                    let w = (ui.available_width() - 52.0).max(60.0);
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

    fn render_footer(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Закрытие окна сворачивает приложение в трей")
                    .size(11.0)
                    .color(TEXT_FAINT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut auto = self.config.autostart;
                if breeze_switch(
                    ui,
                    "sw_auto",
                    &mut auto,
                    "Автозапуск",
                    "Запускать VelvetVox свернутым в трей при входе в Windows",
                )
                .clicked()
                    && autostart::set_autostart(auto).is_ok()
                {
                    self.config.autostart = auto;
                    self.config_dirty = true;
                }
            });
        });
    }
}

impl eframe::App for VelvetVoxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.start_minimized && !self.initial_hide_done {
            self.initial_hide_done = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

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
            ctx.request_repaint_after(Duration::from_millis(200));
            return;
        }

        self.handle_undo_redo(ctx);
        let meters = self.state.load_meters();

        let panel_resp = egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(crate::ui::BG_WINDOW)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                let inner = ui.vertical(|ui| {
                    self.render_header(ui, &meters);
                    ui.add_space(8.0);
                    self.render_routing_and_meters(ui, &meters);
                    ui.add_space(8.0);
                    self.render_dsp_card(ui);
                    ui.add_space(8.0);
                    self.render_soundcheck_card(ui, &meters);
                    ui.add_space(6.0);
                    self.render_footer(ui);
                });
                inner.response.rect.height()
            });

        let desired_h = (panel_resp.inner + 24.0).ceil().clamp(280.0, 900.0);
        if (desired_h - self.last_window_h).abs() > 1.0 {
            self.last_window_h = desired_h;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                WINDOW_WIDTH,
                desired_h,
            )));
        }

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
            .with_inner_size([WINDOW_WIDTH, INITIAL_HEIGHT])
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
