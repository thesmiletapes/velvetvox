use eframe::egui::{
    self, AboveOrBelow, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id,
    PopupCloseBehavior, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

// KDE Breeze Dark palette
pub const BG_WINDOW: Color32 = Color32::from_rgb(27, 30, 32); // #1b1e20
pub const BG_CARD: Color32 = Color32::from_rgb(35, 38, 41); // #232629
pub const BG_SUBCARD: Color32 = Color32::from_rgb(40, 44, 48); // #282c30
pub const BG_SURFACE: Color32 = Color32::from_rgb(42, 46, 50); // #2a2e32
pub const BG_HOVER: Color32 = Color32::from_rgb(50, 55, 60); // #32373c
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(49, 54, 59); // #31363b
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(239, 240, 241); // #eff0f1
pub const TEXT_MUTED: Color32 = Color32::from_rgb(161, 169, 177); // #a1a9b1
pub const TEXT_FAINT: Color32 = Color32::from_rgb(127, 140, 141); // #7f8c8d

pub const BREEZE_BLUE: Color32 = Color32::from_rgb(61, 174, 233); // #3daee9
pub const BREEZE_CYAN: Color32 = Color32::from_rgb(122, 207, 247); // #7acff7
pub const STATUS_GREEN: Color32 = Color32::from_rgb(39, 174, 96); // #27ae60
pub const STATUS_AMBER: Color32 = Color32::from_rgb(246, 116, 0); // #f67400
pub const STATUS_RED: Color32 = Color32::from_rgb(218, 68, 83); // #da4453
pub const STATUS_GRAY: Color32 = Color32::from_rgb(127, 140, 141); // #7f8c8d

pub const CONTROL_H: f32 = 28.0;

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
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.interaction.tooltip_delay = 0.22;
    style.interaction.selectable_labels = false;
    style.visuals.dark_mode = true;
    style.visuals.window_fill = BG_CARD;
    style.visuals.panel_fill = BG_WINDOW;
    style.visuals.faint_bg_color = BG_CARD;
    style.visuals.extreme_bg_color = BG_WINDOW;
    style.visuals.window_stroke = Stroke::new(1.0_f32, BREEZE_BLUE.gamma_multiply(0.45));
    style.visuals.window_corner_radius = CornerRadius::same(6);
    style.visuals.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(120),
    };
    style.visuals.widgets.noninteractive.bg_fill = BG_CARD;
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.inactive.bg_fill = BG_SURFACE;
    style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.inactive.corner_radius = CornerRadius::same(5);
    style.visuals.widgets.hovered.bg_fill = BG_HOVER;
    style.visuals.widgets.hovered.bg_stroke =
        Stroke::new(1.0_f32, BREEZE_BLUE.gamma_multiply(0.65));
    style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.hovered.corner_radius = CornerRadius::same(5);
    style.visuals.widgets.active.bg_fill = BREEZE_BLUE.gamma_multiply(0.22);
    style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, BREEZE_BLUE);
    style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    style.visuals.widgets.active.corner_radius = CornerRadius::same(5);
    style.visuals.selection.bg_fill = BREEZE_BLUE.gamma_multiply(0.28);
    style.visuals.selection.stroke = Stroke::new(1.0_f32, BREEZE_BLUE);
    ctx.set_style(style);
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

/// Frame-rate-independent exponential smoothing for organic UI motion.
pub fn smooth_towards(ctx: &egui::Context, id: Id, target: f32, speed: f32) -> f32 {
    let dt = ctx.input(|i| i.stable_dt).clamp(0.001, 0.05);
    let prev = ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(target);
    let alpha = 1.0 - (-speed * dt).exp();
    let next = prev + (target - prev) * alpha;
    let settled = if (target - next).abs() < 0.0015 {
        target
    } else {
        ctx.request_repaint();
        next
    };
    ctx.data_mut(|d| d.insert_temp(id, settled));
    settled
}

pub fn smooth_bool(ctx: &egui::Context, id: Id, on: bool, speed: f32) -> f32 {
    smooth_towards(ctx, id, if on { 1.0 } else { 0.0 }, speed)
}

pub fn attach_tooltip(resp: Response, tip: &str) -> Response {
    if tip.is_empty() {
        return resp;
    }
    resp.on_hover_ui(|ui| {
        ui.set_max_width(250.0);
        ui.label(egui::RichText::new(tip).size(11.5).color(TEXT_PRIMARY));
    })
}

pub fn matte_card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .show(ui, add_contents);
}

pub fn stage_card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(BG_SUBCARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(12, 9))
        .show(ui, add_contents);
}

/// Renders a vertically centered fixed-height inline label aligned with 28px controls.
pub fn inline_label(ui: &mut Ui, text: &str, width: Option<f32>, color: Color32) {
    let font = FontId::proportional(12.0);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let w = width.unwrap_or(galley.size().x);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, CONTROL_H), Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().galley(
            Pos2::new(rect.left(), rect.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
    }
}

/// Truncates long device names to fit cleanly inside fixed-width combo boxes.
pub fn truncate_to_width(ui: &Ui, text: &str, max_width: f32, font_size: f32) -> String {
    let font = FontId::proportional(font_size);
    if ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), TEXT_PRIMARY)
        .size()
        .x
        <= max_width
    {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.len() > 3 {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "...";
        if ui
            .painter()
            .layout_no_wrap(candidate.clone(), font.clone(), TEXT_PRIMARY)
            .size()
            .x
            <= max_width
        {
            return candidate;
        }
    }
    "...".to_owned()
}

/// Crisp vector right arrow centered in a 28px row.
pub fn draw_arrow_right(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(14.0, CONTROL_H), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let c = rect.center();
    let p = ui.painter();
    let stroke = Stroke::new(1.5_f32, color);
    p.line_segment(
        [Pos2::new(c.x - 5.0, c.y), Pos2::new(c.x + 4.5, c.y)],
        stroke,
    );
    p.line_segment(
        [Pos2::new(c.x + 1.0, c.y - 3.5), Pos2::new(c.x + 4.8, c.y)],
        stroke,
    );
    p.line_segment(
        [Pos2::new(c.x + 1.0, c.y + 3.5), Pos2::new(c.x + 4.8, c.y)],
        stroke,
    );
}

fn draw_button_chrome(
    ui: &Ui,
    rect: Rect,
    hover_t: f32,
    active_t: f32,
    press_t: f32,
    accent: Color32,
) -> Rect {
    let draw_rect = rect.shrink(0.5 * press_t);
    let base_bg = lerp_color(BG_SURFACE, BG_HOVER, hover_t);
    let active_bg = accent.gamma_multiply(0.22 + 0.08 * hover_t);
    let fill = lerp_color(base_bg, active_bg, active_t);

    let base_border = lerp_color(BORDER_SUBTLE, accent.gamma_multiply(0.6), hover_t);
    let stroke_col = lerp_color(base_border, accent, active_t);

    if hover_t > 0.02 || active_t > 0.02 {
        let glow_alpha = ((hover_t * 0.10 + active_t * 0.14) * 255.0) as u8;
        ui.painter().rect_stroke(
            draw_rect.expand(1.5),
            CornerRadius::same(6),
            Stroke::new(
                2.0_f32,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), glow_alpha),
            ),
            StrokeKind::Outside,
        );
    }

    ui.painter()
        .rect_filled(draw_rect, CornerRadius::same(5), fill);
    ui.painter().rect_stroke(
        draw_rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, stroke_col),
        StrokeKind::Inside,
    );
    draw_rect
}

/// Breeze button with smooth hover glow, press depth, and optional tooltip.
pub fn breeze_button(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    active: bool,
    accent: Color32,
    width: Option<f32>,
    tooltip: &str,
) -> Response {
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), TEXT_PRIMARY);
    let desired_w = width.unwrap_or_else(|| galley.size().x + 20.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(desired_w, CONTROL_H), Sense::click());

    let hover_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "h")),
        resp.hovered(),
        18.0,
    );
    let active_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "a")),
        active,
        15.0,
    );
    let press_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "p")),
        resp.is_pointer_button_down_on(),
        28.0,
    );

    if ui.is_rect_visible(rect) {
        let draw_rect = draw_button_chrome(ui, rect, hover_t, active_t, press_t, accent);
        let text_col = lerp_color(
            TEXT_MUTED,
            TEXT_PRIMARY,
            (hover_t * 0.75 + active_t).min(1.0),
        );
        let text_pos = Pos2::new(
            draw_rect.center().x - galley.size().x * 0.5,
            draw_rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(
            text_pos,
            ui.painter()
                .layout_no_wrap(label.to_owned(), font, text_col),
            text_col,
        );
    }

    attach_tooltip(resp, tooltip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn draw_circular_arc_button(
    ui: &mut Ui,
    id_salt: &str,
    tooltip: &str,
    clockwise: bool,
    center_dot: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(CONTROL_H, CONTROL_H), Sense::click());
    let hover_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "ih")),
        resp.hovered(),
        18.0,
    );
    let press_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "ip")),
        resp.is_pointer_button_down_on(),
        26.0,
    );
    let pulse_id = ui.make_persistent_id((id_salt, "spin"));
    if resp.clicked() {
        ui.ctx().data_mut(|d| {
            let cur = d.get_temp::<f32>(pulse_id).unwrap_or(0.0);
            let step = std::f32::consts::TAU;
            d.insert_temp(pulse_id, cur + if clockwise { step } else { -step });
        });
    }
    let spin_t = smooth_towards(ui.ctx(), pulse_id, 0.0, 9.0);

    if ui.is_rect_visible(rect) {
        let draw_rect = draw_button_chrome(ui, rect, hover_t, 0.0, press_t, BREEZE_BLUE);
        let icon_col = lerp_color(TEXT_MUTED, BREEZE_BLUE, (hover_t + press_t * 0.4).min(1.0));
        let c = draw_rect.center();
        let r = 5.6;
        let dir = if clockwise { 1.0_f32 } else { -1.0_f32 };
        let rot = dir * (hover_t * 0.55 - press_t * 0.35) + spin_t;
        let start = if clockwise { -0.45_f32 } else { -2.65_f32 } + rot;
        let span = dir * 4.65_f32;
        let steps = 18;
        let mut pts = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let a = start + span * (i as f32 / steps as f32);
            pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
        }
        ui.painter()
            .add(egui::Shape::line(pts, Stroke::new(1.55_f32, icon_col)));

        let tip_a = start + span;
        let tip = Pos2::new(c.x + r * tip_a.cos(), c.y + r * tip_a.sin());
        let tangent = Vec2::new(-tip_a.sin() * dir, tip_a.cos() * dir);
        let radial = Vec2::new(tip_a.cos(), tip_a.sin());
        ui.painter().line_segment(
            [tip, tip - tangent * 3.2 - radial * 2.5],
            Stroke::new(1.55_f32, icon_col),
        );
        ui.painter().line_segment(
            [tip, tip - tangent * 2.8 + radial * 2.6],
            Stroke::new(1.55_f32, icon_col),
        );

        if center_dot {
            ui.painter().circle_filled(c, 1.4 + 0.3 * hover_t, icon_col);
        }
    }

    attach_tooltip(resp, tooltip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Square button with crisp clockwise refresh arc and smooth hover/click animation.
pub fn breeze_refresh_button(ui: &mut Ui, id_salt: &str, tooltip: &str) -> Response {
    draw_circular_arc_button(ui, id_salt, tooltip, true, false)
}

/// Square designer reset button with counter-clockwise reset arc and spin animation.
pub fn breeze_reset_button(ui: &mut Ui, id_salt: &str, tooltip: &str) -> Response {
    draw_circular_arc_button(ui, id_salt, tooltip, false, true)
}

/// Unified Breeze dropdown matching 28px button geometry, smooth hover/open glow, and clean popup.
pub fn breeze_combo<T: Clone + PartialEq>(
    ui: &mut Ui,
    id_salt: &str,
    selected_text: &str,
    width: f32,
    tooltip: &str,
    items: &[(Option<T>, String)],
    current: &Option<T>,
) -> Option<Option<T>> {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, CONTROL_H), Sense::click());
    let popup_id = ui.make_persistent_id((id_salt, "popup"));
    let is_open = ui.memory(|m| m.is_popup_open(popup_id));
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(popup_id));
    }

    let hover_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "ch")),
        resp.hovered(),
        18.0,
    );
    let open_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "co")),
        is_open,
        20.0,
    );
    let press_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "cp")),
        resp.is_pointer_button_down_on(),
        28.0,
    );

    if ui.is_rect_visible(rect) {
        let draw_rect = draw_button_chrome(ui, rect, hover_t, open_t * 0.6, press_t, BREEZE_BLUE);
        let text_max = (width - 30.0).max(40.0);
        let display = truncate_to_width(ui, selected_text, text_max, 12.0);
        let text_col = lerp_color(
            TEXT_PRIMARY,
            Color32::WHITE,
            (hover_t * 0.4 + open_t * 0.4).min(1.0),
        );
        let galley = ui
            .painter()
            .layout_no_wrap(display, FontId::proportional(12.0), text_col);
        ui.painter().galley(
            Pos2::new(
                draw_rect.left() + 10.0,
                draw_rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            text_col,
        );

        // Animated vector chevron on the right
        let cx = draw_rect.right() - 12.0;
        let cy = draw_rect.center().y;
        let flip = 1.0 - 2.0 * open_t;
        let chev_col = lerp_color(TEXT_MUTED, BREEZE_BLUE, (hover_t + open_t).min(1.0));
        let stroke = Stroke::new(1.5_f32, chev_col);
        ui.painter().line_segment(
            [
                Pos2::new(cx - 3.5, cy - 1.6 * flip),
                Pos2::new(cx, cy + 1.8 * flip),
            ],
            stroke,
        );
        ui.painter().line_segment(
            [
                Pos2::new(cx + 3.5, cy - 1.6 * flip),
                Pos2::new(cx, cy + 1.8 * flip),
            ],
            stroke,
        );
    }

    let popup_h_est = (items.len().min(8) as f32) * 26.0 + 16.0;
    let above_or_below = if rect.bottom() + popup_h_est < ui.ctx().screen_rect().bottom() {
        AboveOrBelow::Below
    } else {
        AboveOrBelow::Above
    };

    let mut chosen: Option<Option<T>> = None;
    egui::popup_above_or_below_widget(
        ui,
        popup_id,
        &resp,
        above_or_below,
        PopupCloseBehavior::CloseOnClick,
        |ui| {
            ui.set_min_width((width - 12.0).max(160.0));
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (val, label) in items {
                        let is_selected = val == current;
                        if combo_item_button(ui, label, is_selected).clicked() {
                            chosen = Some(val.clone());
                            ui.memory_mut(|m| m.close_popup());
                        }
                    }
                });
        },
    );

    if !is_open {
        attach_tooltip(resp, tooltip).on_hover_cursor(egui::CursorIcon::PointingHand);
    } else {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    chosen
}

fn combo_item_button(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), TEXT_PRIMARY);
    let w = (galley.size().x + 22.0).max(ui.available_width());
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let fill = if selected {
            BREEZE_BLUE.gamma_multiply(0.24)
        } else if resp.hovered() {
            BG_HOVER
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
        }
        let col = if selected || resp.hovered() {
            TEXT_PRIMARY
        } else {
            TEXT_MUTED
        };
        if selected {
            ui.painter().circle_filled(
                Pos2::new(rect.left() + 8.0, rect.center().y),
                2.5,
                BREEZE_BLUE,
            );
        }
        ui.painter().galley(
            Pos2::new(rect.left() + 16.0, rect.center().y - galley.size().y * 0.5),
            ui.painter().layout_no_wrap(label.to_owned(), font, col),
            col,
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Equal-segment animated tab switcher matching CONTROL_H button height.
pub fn breeze_segmented(
    ui: &mut Ui,
    id_salt: &str,
    left_label: &str,
    right_label: &str,
    right_active: bool,
    seg_width: f32,
) -> (Response, Response) {
    let font = FontId::proportional(12.0);
    let total_w = seg_width * 2.0 + 4.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total_w, CONTROL_H), Sense::hover());
    let r_left_rect = Rect::from_min_size(
        outer.min + Vec2::new(2.0, 2.0),
        Vec2::new(seg_width, CONTROL_H - 4.0),
    );
    let r_right_rect = Rect::from_min_size(
        outer.min + Vec2::new(2.0 + seg_width, 2.0),
        Vec2::new(seg_width, CONTROL_H - 4.0),
    );

    let resp_l = ui.interact(
        r_left_rect,
        ui.make_persistent_id((id_salt, "l")),
        Sense::click(),
    );
    let resp_r = ui.interact(
        r_right_rect,
        ui.make_persistent_id((id_salt, "r")),
        Sense::click(),
    );

    let slide_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "slide")),
        right_active,
        18.0,
    );
    let hl = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "hl")),
        resp_l.hovered(),
        18.0,
    );
    let hr = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "hr")),
        resp_r.hovered(),
        18.0,
    );

    if ui.is_rect_visible(outer) {
        ui.painter()
            .rect_filled(outer, CornerRadius::same(5), BG_CARD);
        ui.painter().rect_stroke(
            outer,
            CornerRadius::same(5),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            StrokeKind::Inside,
        );

        let pill_x = egui::lerp(r_left_rect.left()..=r_right_rect.left(), slide_t);
        let pill_rect = Rect::from_min_size(
            Pos2::new(pill_x, r_left_rect.top()),
            Vec2::new(seg_width, r_left_rect.height()),
        );
        ui.painter().rect_filled(
            pill_rect,
            CornerRadius::same(4),
            BREEZE_BLUE.gamma_multiply(0.24),
        );
        ui.painter().rect_stroke(
            pill_rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, BREEZE_BLUE.gamma_multiply(0.85)),
            StrokeKind::Inside,
        );

        let c_l = lerp_color(
            TEXT_MUTED,
            TEXT_PRIMARY,
            ((1.0 - slide_t) + hl * 0.6).min(1.0),
        );
        let c_r = lerp_color(TEXT_MUTED, TEXT_PRIMARY, (slide_t + hr * 0.6).min(1.0));

        let g_l = ui
            .painter()
            .layout_no_wrap(left_label.to_owned(), font.clone(), c_l);
        ui.painter().galley(
            Pos2::new(
                r_left_rect.center().x - g_l.size().x * 0.5,
                r_left_rect.center().y - g_l.size().y * 0.5,
            ),
            g_l,
            c_l,
        );
        let g_r = ui
            .painter()
            .layout_no_wrap(right_label.to_owned(), font, c_r);
        ui.painter().galley(
            Pos2::new(
                r_right_rect.center().x - g_r.size().x * 0.5,
                r_right_rect.center().y - g_r.size().y * 0.5,
            ),
            g_r,
            c_r,
        );
    }

    (
        resp_l.on_hover_cursor(egui::CursorIcon::PointingHand),
        resp_r.on_hover_cursor(egui::CursorIcon::PointingHand),
    )
}

/// Stage selector pill with subtle status indicator dot for Exact DSP.
pub fn breeze_stage_pill(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    selected: bool,
    module_on: bool,
    tooltip: &str,
) -> Response {
    let font = FontId::proportional(12.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), TEXT_PRIMARY);
    let w = galley.size().x + 28.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, CONTROL_H), Sense::click());
    let hover_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "sh")),
        resp.hovered(),
        18.0,
    );
    let sel_t = smooth_bool(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "ss")),
        selected,
        16.0,
    );

    if ui.is_rect_visible(rect) {
        let draw_rect = draw_button_chrome(ui, rect, hover_t, sel_t, 0.0, BREEZE_BLUE);
        let dot_col = if module_on { STATUS_GREEN } else { TEXT_FAINT };
        ui.painter().circle_filled(
            Pos2::new(draw_rect.left() + 10.0, draw_rect.center().y),
            3.0,
            dot_col,
        );
        let text_col = lerp_color(TEXT_MUTED, TEXT_PRIMARY, (hover_t * 0.7 + sel_t).min(1.0));
        ui.painter().galley(
            Pos2::new(
                draw_rect.left() + 18.0,
                draw_rect.center().y - galley.size().y * 0.5,
            ),
            ui.painter()
                .layout_no_wrap(label.to_owned(), font, text_col),
            text_col,
        );
    }

    attach_tooltip(resp, tooltip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Slim KDE Breeze toggle switch with smooth thumb travel and tooltip.
pub fn breeze_switch(
    ui: &mut Ui,
    id_salt: &str,
    value: &mut bool,
    label: &str,
    tooltip: &str,
) -> Response {
    let desired = Vec2::new(32.0, 18.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (rect, mut r) = ui.allocate_exact_size(desired, Sense::click());
        let lbl_r = if !label.is_empty() {
            Some(
                ui.add(
                    egui::Label::new(egui::RichText::new(label).size(12.0).color(TEXT_MUTED))
                        .selectable(false)
                        .sense(Sense::click()),
                ),
            )
        } else {
            None
        };
        let hovered = r.hovered() || lbl_r.as_ref().is_some_and(Response::hovered);
        if r.clicked() || lbl_r.as_ref().is_some_and(Response::clicked) {
            *value = !*value;
            r.mark_changed();
        }
        let t = smooth_bool(
            ui.ctx(),
            ui.make_persistent_id((id_salt, "sw")),
            *value,
            18.0,
        );
        let h = smooth_bool(
            ui.ctx(),
            ui.make_persistent_id((id_salt, "swh")),
            hovered,
            18.0,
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
            if h > 0.02 {
                let halo = Color32::from_rgba_unmultiplied(
                    BREEZE_BLUE.r(),
                    BREEZE_BLUE.g(),
                    BREEZE_BLUE.b(),
                    (h * 45.0) as u8,
                );
                ui.painter()
                    .circle_filled(Pos2::new(cx, rect.center().y), 8.0, halo);
            }
            ui.painter()
                .circle_filled(Pos2::new(cx, rect.center().y), 5.5 + 0.5 * h, thumb);
        }
        let resp = match lbl_r {
            Some(lr) => r.union(lr),
            None => r,
        };
        attach_tooltip(resp, tooltip).on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

pub struct SliderSpec<'a> {
    pub id_salt: &'a str,
    pub label: &'a str,
    pub range: std::ops::RangeInclusive<f32>,
    pub default_value: f32,
    pub unit: &'a str,
    pub decimals: usize,
    pub label_width: f32,
    pub value_width: f32,
    pub enabled: bool,
    pub tooltip: &'a str,
}

#[derive(Default, Clone, Copy)]
pub struct SliderOutcome {
    pub changed: bool,
    pub drag_started: bool,
    pub dragging: bool,
    pub drag_stopped: bool,
    pub reset_clicked: bool,
}

/// Smooth aligned slider with Shift fine-tuning, double-click reset, and designer hover/glow.
pub fn breeze_slider(ui: &mut Ui, spec: SliderSpec<'_>, value: &mut f32) -> SliderOutcome {
    let mut out = SliderOutcome::default();
    let row_h = 22.0;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;

        let (label_rect, label_resp) =
            ui.allocate_exact_size(Vec2::new(spec.label_width, row_h), Sense::hover());
        let label_col = if spec.enabled {
            TEXT_PRIMARY
        } else {
            TEXT_FAINT
        };
        if ui.is_rect_visible(label_rect) {
            let galley = ui.painter().layout_no_wrap(
                spec.label.to_owned(),
                FontId::proportional(12.0),
                label_col,
            );
            ui.painter().galley(
                Pos2::new(
                    label_rect.left(),
                    label_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                label_col,
            );
        }

        let min = *spec.range.start();
        let max = *spec.range.end();
        let range_span = (max - min).max(1e-6);
        let avail_w = (ui.available_width() - spec.value_width - 6.0).max(64.0);
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::new(avail_w, row_h), Sense::click_and_drag());

        let x0 = rect.left() + 7.0;
        let x1 = rect.right() - 7.0;
        let span_px = (x1 - x0).max(1.0);
        let shift_held = ui.input(|i| i.modifiers.shift);

        let cur_frac = (*value - min) / range_span;
        let mut apply_frac = |f: f32| {
            let next = min + range_span * f.clamp(0.0, 1.0);
            if (next - *value).abs() > 1e-4 {
                *value = next;
                out.changed = true;
            }
        };

        if resp.double_clicked() {
            let def = spec.default_value.clamp(min, max);
            if (def - *value).abs() > 1e-4 {
                *value = def;
                out.changed = true;
                out.reset_clicked = true;
            }
        } else {
            if resp.drag_started() {
                out.drag_started = true;
                if shift_held {
                    let dx = resp.drag_delta().x;
                    if dx.abs() > 0.0 {
                        apply_frac(cur_frac + (dx / span_px) * 0.18);
                    }
                } else if let Some(pos) = resp.interact_pointer_pos() {
                    apply_frac((pos.x - x0) / span_px);
                }
            } else if resp.dragged() {
                let dx = resp.drag_delta().x;
                if dx.abs() > 0.0 {
                    let scale = if shift_held { 0.18 } else { 1.0 };
                    apply_frac(cur_frac + (dx / span_px) * scale);
                }
            } else if resp.clicked()
                && !shift_held
                && let Some(pos) = resp.interact_pointer_pos()
            {
                apply_frac((pos.x - x0) / span_px);
            }

            if resp.drag_stopped() {
                out.drag_stopped = true;
            }
        }
        out.dragging = resp.dragged();

        let target_frac = ((*value - min) / range_span).clamp(0.0, 1.0);
        let disp_frac = smooth_towards(
            ui.ctx(),
            ui.make_persistent_id((spec.id_salt, "pos")),
            target_frac,
            28.0,
        );
        let active_drag = resp.dragged();
        let hover_t = smooth_bool(
            ui.ctx(),
            ui.make_persistent_id((spec.id_salt, "slh")),
            resp.hovered() || active_drag,
            20.0,
        );
        let drag_t = smooth_bool(
            ui.ctx(),
            ui.make_persistent_id((spec.id_salt, "sld")),
            active_drag,
            24.0,
        );
        let fine_t = smooth_bool(
            ui.ctx(),
            ui.make_persistent_id((spec.id_salt, "slf")),
            active_drag && shift_held,
            22.0,
        );

        if ui.is_rect_visible(rect) {
            let track_y = rect.center().y;
            let kx = egui::lerp(x0..=x1, disp_frac);
            let track_accent = if spec.enabled {
                lerp_color(BREEZE_BLUE, BREEZE_CYAN, fine_t)
            } else {
                TEXT_FAINT
            };

            let track_rect =
                Rect::from_min_max(Pos2::new(x0, track_y - 2.0), Pos2::new(x1, track_y + 2.0));
            ui.painter()
                .rect_filled(track_rect, CornerRadius::same(2), BG_WINDOW);
            ui.painter().rect_stroke(
                track_rect,
                CornerRadius::same(2),
                Stroke::new(0.8_f32, BORDER_SUBTLE),
                StrokeKind::Inside,
            );

            if kx > x0 + 0.5 {
                let fill_rect =
                    Rect::from_min_max(Pos2::new(x0, track_y - 2.0), Pos2::new(kx, track_y + 2.0));
                ui.painter()
                    .rect_filled(fill_rect, CornerRadius::same(2), track_accent);
            }

            if hover_t > 0.02 {
                let halo_r = 7.5 + 3.0 * hover_t + 1.5 * drag_t;
                let halo_alpha = ((0.14 * hover_t + 0.16 * drag_t) * 255.0) as u8;
                ui.painter().circle_filled(
                    Pos2::new(kx, track_y),
                    halo_r,
                    Color32::from_rgba_unmultiplied(
                        track_accent.r(),
                        track_accent.g(),
                        track_accent.b(),
                        halo_alpha,
                    ),
                );
            }

            let r_outer = 5.0 + 1.4 * hover_t + 0.6 * drag_t;
            let thumb_stroke = lerp_color(
                if spec.enabled {
                    TEXT_PRIMARY
                } else {
                    TEXT_FAINT
                },
                track_accent,
                (hover_t * 0.8 + drag_t).min(1.0),
            );
            ui.painter()
                .circle_filled(Pos2::new(kx, track_y), r_outer, BG_CARD);
            ui.painter().circle_stroke(
                Pos2::new(kx, track_y),
                r_outer,
                Stroke::new(1.6_f32 + 0.4 * fine_t, thumb_stroke),
            );

            if drag_t > 0.05 {
                ui.painter().circle_filled(
                    Pos2::new(kx, track_y),
                    2.0 * drag_t,
                    lerp_color(track_accent, Color32::WHITE, fine_t * 0.6),
                );
            }
        }

        let val_text = if spec.decimals == 0 {
            format!("{:.0}{}", *value, spec.unit)
        } else {
            format!("{:.prec$}{}", *value, spec.unit, prec = spec.decimals)
        };
        let (val_rect, val_resp) =
            ui.allocate_exact_size(Vec2::new(spec.value_width, row_h), Sense::hover());
        if ui.is_rect_visible(val_rect) {
            let val_col = if !spec.enabled {
                TEXT_FAINT
            } else {
                lerp_color(
                    lerp_color(TEXT_MUTED, TEXT_PRIMARY, hover_t),
                    BREEZE_CYAN,
                    fine_t,
                )
            };
            let g = ui
                .painter()
                .layout_no_wrap(val_text, FontId::monospace(11.5), val_col);
            ui.painter().galley(
                Pos2::new(
                    val_rect.right() - g.size().x,
                    val_rect.center().y - g.size().y * 0.5,
                ),
                g,
                val_col,
            );
        }

        attach_tooltip(label_resp, spec.tooltip);
        attach_tooltip(
            resp.on_hover_cursor(egui::CursorIcon::PointingHand),
            spec.tooltip,
        );
        attach_tooltip(val_resp, spec.tooltip);
    });

    out
}

/// Smooth horizontal level meter with fixed label/readout columns and hover tooltip.
#[allow(clippy::too_many_arguments)]
pub fn breeze_meter(
    ui: &mut Ui,
    id_salt: &str,
    label: &str,
    norm: f32,
    readout: &str,
    fill_color: Color32,
    invert_from_right: bool,
    tooltip: &str,
) {
    let target = norm.clamp(0.0, 1.0);
    let animated = smooth_towards(
        ui.ctx(),
        ui.make_persistent_id((id_salt, "mtr")),
        target,
        24.0,
    );

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (lbl_rect, lbl_resp) = ui.allocate_exact_size(Vec2::new(62.0, 15.0), Sense::hover());
        if ui.is_rect_visible(lbl_rect) {
            let g = ui.painter().layout_no_wrap(
                label.to_owned(),
                FontId::proportional(11.5),
                TEXT_MUTED,
            );
            ui.painter().galley(
                Pos2::new(lbl_rect.left(), lbl_rect.center().y - g.size().y * 0.5),
                g,
                TEXT_MUTED,
            );
        }

        let w = (ui.available_width() - 64.0).max(50.0);
        let (rect, bar_resp) = ui.allocate_exact_size(Vec2::new(w, 6.0), Sense::hover());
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

        let (val_rect, val_resp) = ui.allocate_exact_size(Vec2::new(58.0, 15.0), Sense::hover());
        if ui.is_rect_visible(val_rect) {
            let g = ui.painter().layout_no_wrap(
                readout.to_owned(),
                FontId::monospace(11.0),
                TEXT_MUTED,
            );
            ui.painter().galley(
                Pos2::new(
                    val_rect.right() - g.size().x,
                    val_rect.center().y - g.size().y * 0.5,
                ),
                g,
                TEXT_MUTED,
            );
        }

        attach_tooltip(lbl_resp, tooltip);
        attach_tooltip(bar_resp, tooltip);
        attach_tooltip(val_resp, tooltip);
    });
}
