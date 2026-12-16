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
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use velvetvox_core::config::AppConfig;
use velvetvox_core::params::{BasicMacros, DspHistory, DspParams};
use velvetvox_core::state::{EngineStatus, MetersSnapshot, SharedEngineState, SoundCheckMode};

use crate::audio::{AudioDeviceInventory, AudioEngine, DeviceSelection};
use crate::tray::{TrayAction, TrayController, build_status_icon};
use crate::ui::{
    BG_SURFACE, BREEZE_BLUE, CONTROL_H, STATUS_AMBER, STATUS_GRAY, STATUS_GREEN, STATUS_RED,
    SliderOutcome, SliderSpec, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, attach_tooltip, breeze_button,
    breeze_combo, breeze_meter, breeze_refresh_button, breeze_reset_button, breeze_segmented,
    breeze_slider, breeze_stage_pill, breeze_switch, configure_breeze_style, draw_arrow_right,
    inline_label, lerp_color, matte_card, stage_card,
};

const WINDOW_WIDTH: f32 = 720.0;
const INITIAL_HEIGHT: f32 = 512.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewTab {
    Basic,
    ExactDsp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExactStage {
    Cleanup,
    Eq,
    Dynamics,
    ColorLimiter,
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
    exact_stage: ExactStage,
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

        let hwnd = cc.window_handle().ok().and_then(|wh| match wh.as_raw() {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        });
        let tray = TrayController::new(Arc::clone(&state), cc.egui_ctx.clone(), hwnd).ok();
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
            exact_stage: ExactStage::Cleanup,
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
        self.last_inv_refresh = Instant::now() - Duration::from_secs(1);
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
        let actions = {
            let Some(tray) = self.tray.as_ref() else {
                return;
            };
            tray.poll_actions()
        };

        for act in actions {
            match act {
                TrayAction::Open => {
                    self.window_visible = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::SyncStatus => {}
                TrayAction::Quit => {
                    self.flush_config_if_needed(true);
                    self.tray = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    std::process::exit(0);
                }
            }
        }

        if let Some(tray) = self.tray.as_mut() {
            let status = self.state.status();
            let bypass = self.state.bypass.load(Ordering::Relaxed);
            let muted = self.state.muted.load(Ordering::Relaxed);
            tray.sync_status(status, bypass, muted);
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

        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), CONTROL_H),
            Layout::left_to_right(Align::Center),
            |ui| {
                let (dot_rect, dot_resp) =
                    ui.allocate_exact_size(Vec2::new(14.0, CONTROL_H), Sense::hover());
                let sc_rec = self.state.soundcheck() == SoundCheckMode::LoopRecord;
                if sc_rec {
                    let pulse = (ui.ctx().input(|i| i.time) as f32 * 5.0).sin() * 0.5 + 0.5;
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
                        breeze_segmented(ui, "view_tabs", "Базовый", "Точный DSP", is_dsp, 88.0);
                    if exact_r.clicked() {
                        self.tab = ViewTab::ExactDsp;
                    }
                    if basic_r.clicked() {
                        self.macros = BasicMacros::from_params(&self.config.dsp);
                        self.tab = ViewTab::Basic;
                    }
                    attach_tooltip(basic_r, "Понятные регуляторы для быстрой настройки");
                    attach_tooltip(exact_r, "Тонкая настройка каждого звена обработки голоса");

                    ui.add_space(4.0);

                    let muted = self.state.muted.load(Ordering::Relaxed);
                    if breeze_button(
                        ui,
                        "btn_mute",
                        "Заглушить",
                        muted,
                        STATUS_RED,
                        Some(88.0),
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
                        Some(88.0),
                        "Временно отключить обработку (До / После), чтобы услышать чистый микрофон",
                    )
                    .clicked()
                    {
                        self.state.bypass.store(!bypass, Ordering::Relaxed);
                    }
                });
            },
        );
    }

    fn render_routing_and_meters(&mut self, ui: &mut egui::Ui, meters: &MetersSnapshot) {
        let mut selection_changed = false;
        let mut refresh_clicked = false;

        matte_card(ui, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), CONTROL_H),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    inline_label(ui, "Вход", Some(34.0), TEXT_MUTED);

                    let in_label = self
                        .config
                        .input_device
                        .as_deref()
                        .or_else(|| {
                            (!self.inventory.active_input_name.is_empty())
                                .then_some(self.inventory.active_input_name.as_str())
                        })
                        .unwrap_or("Авто (основной микрофон)");

                    let mut in_items = vec![(None, "Авто (основной микрофон)".to_owned())];
                    for dev in &self.inventory.inputs {
                        in_items.push((Some(dev.name.clone()), dev.name.clone()));
                    }
                    if let Some(chosen) = breeze_combo(
                        ui,
                        "combo_in",
                        in_label,
                        226.0,
                        &format!("Физический микрофон на входе: {in_label}"),
                        &in_items,
                        &self.config.input_device,
                    ) {
                        self.config.input_device = chosen;
                        selection_changed = true;
                    }

                    let ch1 = self.config.input_channel == 0;
                    if breeze_button(
                        ui,
                        "btn_ch",
                        if ch1 { "Кан. 1" } else { "Кан. 2" },
                        false,
                        BREEZE_BLUE,
                        Some(58.0),
                        "Выбор канала аудиокарты: 1 - микрофонный XLR-вход, 2 - линейный/инструментальный. Для обычного USB-микрофона оставьте 1",
                    )
                    .clicked()
                    {
                        self.config.input_channel = if ch1 { 1 } else { 0 };
                        selection_changed = true;
                    }

                    draw_arrow_right(ui, TEXT_FAINT);

                    let out_label = self
                        .config
                        .output_device
                        .as_deref()
                        .or_else(|| {
                            (!self.inventory.active_output_name.is_empty())
                                .then_some(self.inventory.active_output_name.as_str())
                        })
                        .unwrap_or("Авто (виртуальный выход)");

                    let mut out_items = vec![(None, "Авто (виртуальный выход)".to_owned())];
                    for dev in &self.inventory.outputs {
                        out_items.push((Some(dev.name.clone()), dev.name.clone()));
                    }
                    if let Some(chosen) = breeze_combo(
                        ui,
                        "combo_out",
                        out_label,
                        236.0,
                        &format!("Виртуальный микрофон для звонков: {out_label}"),
                        &out_items,
                        &self.config.output_device,
                    ) {
                        self.config.output_device = chosen;
                        selection_changed = true;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if breeze_refresh_button(ui, "btn_ref", "Обновить список устройств")
                            .clicked()
                        {
                            refresh_clicked = true;
                        }
                    });
                },
            );

            ui.add_space(8.0);

            let in_norm = ((meters.input_db + 60.0) / 60.0).clamp(0.0, 1.0);
            let out_norm = ((meters.output_db + 60.0) / 60.0).clamp(0.0, 1.0);
            let gate_norm = ((-meters.gate_att_db) / 36.0).clamp(0.0, 1.0);
            let gr_norm = ((-meters.comp_gr_db) / 18.0).clamp(0.0, 1.0);

            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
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

        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), CONTROL_H),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new("Обработка голоса")
                        .size(12.5)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if breeze_reset_button(
                        ui,
                        "btn_reset",
                        "Сбросить параметры обработки к исходным",
                    )
                    .clicked()
                    {
                        self.config.dsp = DspParams::default();
                        self.macros = BasicMacros::from_params(&self.config.dsp);
                        batch.changed = true;
                    }
                });
            },
        );
        ui.add_space(6.0);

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

        ui.add_space(5.0);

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

        ui.add_space(5.0);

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

        ui.add_space(5.0);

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

        ui.add_space(5.0);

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

        self.finalize_dsp_batch(before_frame, batch);
    }

    fn render_exact_tab(&mut self, ui: &mut egui::Ui) {
        let before_frame = self.config.dsp.clone();
        let def = DspParams::default();
        let mut batch = DragBatch::default();

        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), CONTROL_H),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let cleanup_on = self.config.dsp.hpf_enabled || self.config.dsp.gate_enabled;
                if breeze_stage_pill(
                    ui,
                    "st_clean",
                    "Очистка",
                    self.exact_stage == ExactStage::Cleanup,
                    cleanup_on,
                    "Входной уровень, срез низкочастотного гула и шумодав",
                )
                .clicked()
                {
                    self.exact_stage = ExactStage::Cleanup;
                }
                if breeze_stage_pill(
                    ui,
                    "st_eq",
                    "Эквалайзер",
                    self.exact_stage == ExactStage::Eq,
                    self.config.dsp.eq_enabled,
                    "4-полосная коррекция тембра голоса",
                )
                .clicked()
                {
                    self.exact_stage = ExactStage::Eq;
                }
                let dyn_on = self.config.dsp.deesser_enabled || self.config.dsp.comp_enabled;
                if breeze_stage_pill(
                    ui,
                    "st_dyn",
                    "Динамика",
                    self.exact_stage == ExactStage::Dynamics,
                    dyn_on,
                    "Смягчение свистящих звуков и выравнивание громкости речи",
                )
                .clicked()
                {
                    self.exact_stage = ExactStage::Dynamics;
                }
                let fin_on = self.config.dsp.warmth_enabled || self.config.dsp.limiter_enabled;
                if breeze_stage_pill(
                    ui,
                    "st_fin",
                    "Окрас и защита",
                    self.exact_stage == ExactStage::ColorLimiter,
                    fin_on,
                    "Аналоговая теплота и лимитер от перегрузок",
                )
                .clicked()
                {
                    self.exact_stage = ExactStage::ColorLimiter;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if breeze_reset_button(
                        ui,
                        "btn_reset_dsp",
                        "Сбросить все параметры DSP к исходным",
                    )
                    .clicked()
                    {
                        self.config.dsp = DspParams::default();
                        batch.changed = true;
                    }
                });
            },
        );

        ui.add_space(8.0);

        let lw = 142.0;
        let vw = 58.0;
        let p = &mut self.config.dsp;

        match self.exact_stage {
            ExactStage::Cleanup => {
                stage_card(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Входной уровень")
                            .size(12.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(3.0);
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
                });

                ui.add_space(6.0);

                stage_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Срез низкого гула (HPF)")
                                .size(12.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if breeze_switch(
                                ui,
                                "e_hpf_en",
                                &mut p.hpf_enabled,
                                "",
                                "Включить обрезной фильтр 24 dB/окт",
                            )
                            .clicked()
                            {
                                batch.changed = true;
                            }
                        });
                    });
                    ui.add_space(3.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_hpf",
                            label: "Частота среза",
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
                });

                ui.add_space(6.0);

                stage_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Шумодав в паузах (Soft Gate)")
                                .size(12.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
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
                    ui.add_space(3.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_gt",
                            label: "Порог срабатывания",
                            range: -70.0..=-20.0,
                            default_value: def.gate_threshold_db,
                            unit: " dB",
                            decimals: 0,
                            label_width: lw,
                            value_width: vw,
                            enabled: p.gate_enabled,
                            tooltip: "Звук тише порога плавно приглушается (выше значение - активнее отсекается фон)",
                        },
                        &mut p.gate_threshold_db,
                    ));
                });
            }
            ExactStage::Eq => {
                stage_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("4-полосный параметрический эквалайзер")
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
                                "Включить или временно обойти эквалайзер",
                            )
                            .clicked()
                            {
                                batch.changed = true;
                            }
                        });
                    });
                    ui.add_space(5.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_eq1",
                            label: "Тело (115 Гц)",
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
                    ui.add_space(4.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_eq2",
                            label: "Гул (250 Гц)",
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
                    ui.add_space(4.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_eq3",
                            label: "Резкость (2.2 кГц)",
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
                    ui.add_space(4.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_eq4",
                            label: "Четкость (4.5 кГц)",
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
            }
            ExactStage::Dynamics => {
                stage_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Де-эссер (смягчение свистящих \"с / ш\")")
                                .size(12.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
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
                    ui.add_space(4.0);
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
                    ui.add_space(4.0);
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
                });

                ui.add_space(6.0);

                stage_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Голосовой компрессор")
                                .size(12.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if breeze_switch(
                                ui,
                                "e_cp_en",
                                &mut p.comp_enabled,
                                "",
                                "Включить компрессор с авто-компенсацией громкости",
                            )
                            .clicked()
                            {
                                batch.changed = true;
                            }
                        });
                    });
                    ui.add_space(4.0);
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
                    ui.add_space(4.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_cp_rt",
                            label: "Степень сжатия",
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
            }
            ExactStage::ColorLimiter => {
                stage_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Аналоговое тепло")
                                .size(12.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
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
                    ui.add_space(4.0);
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
                    ui.add_space(4.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_wm_tl",
                            label: "Баланс тона",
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
                });

                ui.add_space(6.0);

                stage_card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Защитный лимитер")
                                .size(12.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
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
                    ui.add_space(4.0);
                    batch.absorb(breeze_slider(
                        ui,
                        SliderSpec {
                            id_salt: "e_lm",
                            label: "Потолок громкости",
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
            }
        }

        if batch.changed {
            self.macros = BasicMacros::from_params(&self.config.dsp);
        }
        self.finalize_dsp_batch(before_frame, batch);
    }

    fn render_soundcheck_card(&mut self, ui: &mut egui::Ui, meters: &MetersSnapshot) {
        let sc = self.state.soundcheck();
        let mut selection_changed = false;

        matte_card(ui, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), CONTROL_H),
                Layout::left_to_right(Align::Center),
                |ui| {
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
                            "Слышать себя",
                            sidetone_on,
                            BREEZE_BLUE,
                            Some(104.0),
                            "Слышать свой обработанный голос в наушниках в реальном времени (в звонки не идет)",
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
                                Some(84.0),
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
                            Some(98.0),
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
                },
            );

            ui.add_space(6.0);

            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), CONTROL_H),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    inline_label(ui, "Наушники", Some(66.0), TEXT_MUTED);

                    let mon_label = self
                        .config
                        .monitor_device
                        .as_deref()
                        .or_else(|| {
                            (!self.inventory.active_monitor_name.is_empty())
                                .then_some(self.inventory.active_monitor_name.as_str())
                        })
                        .unwrap_or("Авто (наушники / монитор)");

                    let mut mon_items = vec![(None, "Авто (наушники / монитор)".to_owned())];
                    for dev in &self.inventory.outputs {
                        mon_items.push((Some(dev.name.clone()), dev.name.clone()));
                    }
                    if let Some(chosen) = breeze_combo(
                        ui,
                        "combo_mon",
                        mon_label,
                        340.0,
                        &format!("Устройство для прослушивания проверки звука: {mon_label}"),
                        &mon_items,
                        &self.config.monitor_device,
                    ) {
                        self.config.monitor_device = chosen;
                        selection_changed = true;
                    }
                },
            );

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
        if (desired_h - self.last_window_h).abs() > 1.5 {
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
