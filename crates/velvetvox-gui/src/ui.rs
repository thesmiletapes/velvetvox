use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Layout,
    Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

// KDE Breeze Dark palette
pub const BG_WINDOW: Color32 = Color32::from_rgb(27, 30, 32); // #1b1e20
pub const BG_CARD: Color32 = Color32::from_rgb(35, 38, 41); // #232629
pub const BG_SURFACE: Color32 = Color32::from_rgb(42, 46, 50); // #2a2e32
pub const BG_HOVER: Color32 = Color32::from_rgb(50, 55, 60); // #32373c
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(49, 54, 59); // #31363b
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(239, 240, 241); // #eff0f1
pub const TEXT_MUTED: Color32 = Color32::from_rgb(161, 169, 177); // #a1a9b1
pub const TEXT_FAINT: Color32 = Color32::from_rgb(127, 140, 141); // #7f8c8d

pub const BREEZE_BLUE: Color32 = Color32::from_rgb(61, 174, 233); // #3daee9
pub const STATUS_GREEN: Color32 = Color32::from_rgb(39, 174, 96); // #27ae60
pub const STATUS_AMBER: Color32 = Color32::from_rgb(246, 116, 0); // #f67400
pub const STATUS_RED: Color32 = Color32::from_rgb(218, 68, 83); // #da4453
pub const STATUS_GRAY: Color32 = Color32::from_rgb(127, 140, 141); // #7f8c8d

pub fn configure_breeze_style(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\NotoSans-Regular.ttf") {
        fonts
            .font_data
            .insert("NotoSans".to_owned(), FontData::from_owned(bytes).into());
        if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
            prop.insert(0, "NotoSans".to_owned());
        }
    } else if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("SegoeUI".to_owned(), FontData::from_owned(bytes).into());
        if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
            prop.insert(0, "SegoeUI".to_owned());
        }
    }
    // egui bundles Hack-Regular.ttf as the default Monospace font.
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.visuals.dark_mode = true;
    style.visuals.window_fill = BG_WINDOW;
    style.visuals.panel_fill = BG_WINDOW;
    style.visuals.faint_bg_color = BG_CARD;
    style.visuals.extreme_bg_color = BG_WINDOW;
    style.visuals.window_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.widgets.noninteractive.bg_fill = BG_CARD;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.inactive.bg_fill = BG_SURFACE;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(4);
    style.visuals.widgets.hovered.bg_fill = BG_HOVER;
    style.visuals.widgets.hovered.bg_stroke =
        Stroke::new(1.0_f32, BREEZE_BLUE.gamma_multiply(0.65));
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(4);
    style.visuals.widgets.active.bg_fill = BREEZE_BLUE.gamma_multiply(0.22);
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, BREEZE_BLUE);
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(4);
    style.visuals.selection.bg_fill = BREEZE_BLUE.gamma_multiply(0.28);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, BREEZE_BLUE);
    ctx.set_style(style);
}

pub fn matte_card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, add_contents);
}

#[inline]
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(
        (f32::from(a.r()) + (f32::from(b.r()) - f32::from(a.r())) * t) as u8,
        (f32::from(a.g()) + (f32::from(b.g()) - f32::from(a.g())) * t) as u8,
        (f32::from(a.b()) + (f32::from(b.b()) - f32::from(a.b())) * t) as u8,
        (f32::from(a.a()) + (f32::from(b.a()) - f32::from(a.a())) * t) as u8,
    )
}

/// Minimalist Breeze button with smooth hover and active accent transitions.
pub fn breeze_button(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    active: bool,
    accent: Color32,
    width: Option<f32>,
) -> Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, TEXT_PRIMARY);
    let desired_w = width.unwrap_or_else(|| galley.size().x + 20.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, 26.0), Sense::click());

    let hover_t = ui.ctx().animate_bool_with_time(
        ui.make_persistent_id((id_salt, "hover")),
        resp.hovered(),
        0.14,
    );
    let active_t =
        ui.ctx()
            .animate_bool_with_time(ui.make_persistent_id((id_salt, "active")), active, 0.16);

    if ui.is_rect_visible(rect) {
        let base_bg = lerp_color(BG_SURFACE, BG_HOVER, hover_t);
        let active_bg = accent.gamma_multiply(0.22 + 0.08 * hover_t);
        let fill = lerp_color(base_bg, active_bg, active_t);

        let base_border = lerp_color(BORDER_SUBTLE, accent.gamma_multiply(0.55), hover_t);
        let stroke_col = lerp_color(base_border, accent, active_t);

        let text_col = lerp_color(
            TEXT_MUTED,
            TEXT_PRIMARY,
            (hover_t * 0.7 + active_t).min(1.0),
        );

        ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, stroke_col),
            StrokeKind::Inside,
        );
        let text_pos = Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(
            text_pos,
            ui.painter()
                .layout_no_wrap(label.to_owned(), FontId::proportional(12.5), text_col),
            text_col,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Slim KDE Breeze toggle switch with smooth thumb travel.
pub fn breeze_switch(ui: &mut Ui, id_salt: &str, value: &mut bool, label: &str) -> Response {
    let desired = Vec2::new(32.0, 18.0);
    ui.horizontal(|ui| {
        let (rect, r) = ui.allocate_exact_size(desired, Sense::click());
        if r.clicked() {
            *value = !*value;
        }
        let t =
            ui.ctx()
                .animate_bool_with_time(ui.make_persistent_id((id_salt, "sw")), *value, 0.15);
        let h = ui.ctx().animate_bool_with_time(
            ui.make_persistent_id((id_salt, "swh")),
            r.hovered(),
            0.12,
        );
        if ui.is_rect_visible(rect) {
            let track = lerp_color(
                lerp_color(BG_SURFACE, BG_HOVER, h),
                BREEZE_BLUE.gamma_multiply(0.32),
                t,
            );
            let border = lerp_color(lerp_color(BORDER_SUBTLE, TEXT_FAINT, h), BREEZE_BLUE, t);
            ui.painter().rect_filled(rect, CornerRadius::same(9), track);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(9),
                Stroke::new(1.0_f32, border),
                StrokeKind::Inside,
            );
            let cx = egui::lerp(rect.left() + 9.0..=rect.right() - 9.0, t);
            let thumb = lerp_color(TEXT_MUTED, BREEZE_BLUE, t);
            ui.painter()
                .circle_filled(Pos2::new(cx, rect.center().y), 5.5 + 0.5 * h, thumb);
        }
        if !label.is_empty() {
            ui.label(egui::RichText::new(label).size(12.0).color(TEXT_MUTED));
        }
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

/// Minimalist Breeze slider with thin track, hover-expanding thumb, and Hack numeric readout.
pub fn breeze_slider(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    unit: &str,
    decimals: usize,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(124.0, 20.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(egui::RichText::new(label).size(12.0).color(TEXT_PRIMARY));
            },
        );

        let min = *range.start();
        let max = *range.end();
        let avail_w = (ui.available_width() - 62.0).max(60.0);
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(avail_w, 20.0), Sense::click_and_drag());

        if (resp.dragged() || resp.clicked())
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let frac = ((pos.x - (rect.left() + 6.0)) / (rect.width() - 12.0)).clamp(0.0, 1.0);
            let next = min + (max - min) * frac;
            if (next - *value).abs() > 1e-4 {
                *value = next;
                changed = true;
            }
        }

        let frac = ((*value - min) / (max - min).max(1e-6)).clamp(0.0, 1.0);
        let hover_t = ui.ctx().animate_bool_with_time(
            ui.make_persistent_id((id_salt, "slh")),
            resp.hovered() || resp.dragged(),
            0.12,
        );

        if ui.is_rect_visible(rect) {
            let track_y = rect.center().y;
            let x0 = rect.left() + 6.0;
            let x1 = rect.right() - 6.0;
            let kx = egui::lerp(x0..=x1, frac);

            let track_rect =
                Rect::from_min_max(Pos2::new(x0, track_y - 1.5), Pos2::new(x1, track_y + 1.5));
            ui.painter()
                .rect_filled(track_rect, CornerRadius::same(2), BORDER_SUBTLE);

            let fill_rect =
                Rect::from_min_max(Pos2::new(x0, track_y - 1.5), Pos2::new(kx, track_y + 1.5));
            ui.painter()
                .rect_filled(fill_rect, CornerRadius::same(2), BREEZE_BLUE);

            let r_outer = 5.0 + 1.5 * hover_t;
            ui.painter()
                .circle_filled(Pos2::new(kx, track_y), r_outer, BG_CARD);
            ui.painter().circle_stroke(
                Pos2::new(kx, track_y),
                r_outer,
                Stroke::new(1.5_f32, lerp_color(TEXT_PRIMARY, BREEZE_BLUE, hover_t)),
            );
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);

        let text = if decimals == 0 {
            format!("{:.0}{}", *value, unit)
        } else {
            format!("{:.prec$}{}", *value, unit, prec = decimals)
        };
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                egui::RichText::new(text)
                    .font(FontId::monospace(11.5))
                    .color(TEXT_MUTED),
            );
        });
    });
    changed
}

/// Smooth horizontal meter bar with Hack dB readout.
pub fn breeze_meter(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    norm: f32,
    readout: &str,
    fill_color: Color32,
    invert_from_right: bool,
) {
    let target = norm.clamp(0.0, 1.0);
    let animated =
        ui.ctx()
            .animate_value_with_time(ui.make_persistent_id((id_salt, "mtr")), target, 0.08);

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(36.0, 14.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    egui::RichText::new(label)
                        .font(FontId::monospace(11.0))
                        .color(TEXT_MUTED),
                );
            },
        );
        let w = (ui.available_width() - 68.0).max(50.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
        if ui.is_rect_visible(rect) {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(3), BG_WINDOW);
            if animated > 0.005 {
                let fill_rect = if invert_from_right {
                    Rect::from_min_max(
                        Pos2::new(rect.right() - rect.width() * animated, rect.top()),
                        rect.max,
                    )
                } else {
                    Rect::from_min_max(
                        rect.min,
                        Pos2::new(rect.left() + rect.width() * animated, rect.bottom()),
                    )
                };
                ui.painter()
                    .rect_filled(fill_rect, CornerRadius::same(3), fill_color);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                egui::RichText::new(readout)
                    .font(FontId::monospace(11.0))
                    .color(TEXT_MUTED),
            );
        });
    });
}
