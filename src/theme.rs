//! Motyw „Industrial Dark Mode”: grafit, stal, bursztynowy akcent ostrzegawczy.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, Shape, Stroke, TextStyle,
    Ui, Vec2, pos2, vec2,
};

pub const BG_DEEP: Color32 = Color32::from_rgb(14, 15, 17);
pub const BG_PANEL: Color32 = Color32::from_rgb(24, 26, 29);
pub const BG_PLATE: Color32 = Color32::from_rgb(31, 34, 38);
pub const BG_WIDGET: Color32 = Color32::from_rgb(40, 44, 49);
pub const BG_HOVER: Color32 = Color32::from_rgb(52, 57, 64);
pub const STEEL: Color32 = Color32::from_rgb(70, 76, 84);
pub const STEEL_LIGHT: Color32 = Color32::from_rgb(110, 118, 128);
pub const TEXT: Color32 = Color32::from_rgb(214, 217, 222);
pub const TEXT_DIM: Color32 = Color32::from_rgb(128, 135, 145);
pub const AMBER: Color32 = Color32::from_rgb(255, 176, 0);
pub const AMBER_DIM: Color32 = Color32::from_rgb(150, 104, 10);
pub const OK: Color32 = Color32::from_rgb(92, 214, 92);
pub const WARN: Color32 = Color32::from_rgb(255, 176, 0);
pub const FAIL: Color32 = Color32::from_rgb(240, 70, 55);
pub const CYAN: Color32 = Color32::from_rgb(80, 200, 230);

/// Kolory kierunków — te same co osie na stole w podglądzie 3D.
pub const AXIS_X: Color32 = Color32::from_rgb(245, 88, 72);
pub const AXIS_Y: Color32 = Color32::from_rgb(96, 218, 96);
pub const AXIS_Z: Color32 = Color32::from_rgb(86, 160, 250);

pub fn axis_rgb(c: Color32) -> [f32; 3] {
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0]
}

/// Tekst złożony z kolorowanych fragmentów.
pub fn parts_job(parts: &[(&str, Color32)], font: FontId) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    for (t, c) in parts {
        job.append(
            t,
            0.0,
            egui::text::TextFormat {
                font_id: font.clone(),
                color: *c,
                ..Default::default()
            },
        );
    }
    job
}

/// Etykieta parametru: samodzielne litery X / Y / Z dostają kolor swojej osi.
pub fn axis_label(text: &str) -> egui::text::LayoutJob {
    let chars: Vec<char> = text.chars().collect();
    let mut parts: Vec<(String, Color32)> = Vec::new();
    for (i, &ch) in chars.iter().enumerate() {
        let alone = |k: Option<&char>| k.is_none_or(|c| !c.is_alphanumeric());
        let col = match ch {
            'X' | 'Y' | 'Z' if alone(i.checked_sub(1).and_then(|j| chars.get(j))) && alone(chars.get(i + 1)) => {
                match ch {
                    'X' => AXIS_X,
                    'Y' => AXIS_Y,
                    _ => AXIS_Z,
                }
            }
            _ => TEXT_DIM,
        };
        match parts.last_mut() {
            Some((s, c)) if *c == col => s.push(ch),
            _ => parts.push((ch.to_string(), col)),
        }
    }
    let refs: Vec<(&str, Color32)> = parts.iter().map(|(s, c)| (s.as_str(), *c)).collect();
    parts_job(&refs, mono(11.0))
}

pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG_PANEL;
    v.window_fill = BG_PLATE;
    v.extreme_bg_color = BG_DEEP;
    v.faint_bg_color = BG_PLATE;
    v.window_stroke = Stroke::new(1.0, STEEL);
    v.window_corner_radius = CornerRadius::same(2);
    v.menu_corner_radius = CornerRadius::same(2);
    v.hyperlink_color = AMBER;
    v.warn_fg_color = WARN;
    v.error_fg_color = FAIL;
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(255, 176, 0, 70);
    v.selection.stroke = Stroke::new(1.0, AMBER);
    v.slider_trailing_fill = true;

    let r = CornerRadius::same(2);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = BG_PLATE;
    w.noninteractive.weak_bg_fill = BG_PLATE;
    w.noninteractive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(46, 50, 56));
    w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    w.noninteractive.corner_radius = r;

    w.inactive.bg_fill = BG_WIDGET;
    w.inactive.weak_bg_fill = BG_WIDGET;
    w.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(58, 63, 70));
    w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    w.inactive.corner_radius = r;

    w.hovered.bg_fill = BG_HOVER;
    w.hovered.weak_bg_fill = BG_HOVER;
    w.hovered.bg_stroke = Stroke::new(1.0, AMBER_DIM);
    w.hovered.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    w.hovered.corner_radius = r;
    w.hovered.expansion = 0.0;

    w.active.bg_fill = AMBER_DIM;
    w.active.weak_bg_fill = AMBER_DIM;
    w.active.bg_stroke = Stroke::new(1.0, AMBER);
    w.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    w.active.corner_radius = r;
    w.active.expansion = 0.0;

    w.open = w.active;
    ctx.set_visuals(v);

    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(10.0, 4.0);
        s.spacing.interact_size = vec2(40.0, 22.0);
        s.spacing.slider_width = 120.0;
        s.text_styles.insert(TextStyle::Heading, FontId::new(17.0, FontFamily::Monospace));
        s.text_styles.insert(TextStyle::Body, FontId::new(13.5, FontFamily::Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(13.0, FontFamily::Monospace));
        s.text_styles.insert(TextStyle::Small, FontId::new(10.5, FontFamily::Monospace));
        s.text_styles.insert(TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));
    });
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Pas ostrzegawczy (żółto-czarne skosy).
pub fn hazard_stripes(painter: &egui::Painter, rect: Rect, stripe: f32, color: Color32) {
    let p = painter.with_clip_rect(rect);
    p.rect_filled(rect, 0.0, Color32::from_rgb(18, 18, 18));
    let h = rect.height();
    let mut x = rect.left() - h - stripe * 2.0;
    while x < rect.right() + stripe {
        p.add(Shape::convex_polygon(
            vec![
                pos2(x, rect.bottom()),
                pos2(x + stripe, rect.bottom()),
                pos2(x + stripe + h, rect.top()),
                pos2(x + h, rect.top()),
            ],
            color,
            Stroke::NONE,
        ));
        x += stripe * 2.0;
    }
}

/// Nity w narożnikach płyty.
pub fn rivets(painter: &egui::Painter, rect: Rect, inset: f32) {
    for c in [
        rect.left_top() + vec2(inset, inset),
        rect.right_top() + vec2(-inset, inset),
        rect.left_bottom() + vec2(inset, -inset),
        rect.right_bottom() + vec2(-inset, -inset),
    ] {
        painter.circle_filled(c, 2.6, Color32::from_rgb(20, 22, 24));
        painter.circle_filled(c, 2.0, STEEL);
        painter.circle_filled(c + vec2(-0.6, -0.6), 0.8, STEEL_LIGHT);
    }
}

/// Narożne znaczniki kadru (jak w wizjerze).
pub fn corner_brackets(painter: &egui::Painter, rect: Rect, len: f32, color: Color32) {
    let s = Stroke::new(1.5, color);
    let pts: [(Pos2, Vec2, Vec2); 4] = [
        (rect.left_top(), vec2(1.0, 0.0), vec2(0.0, 1.0)),
        (rect.right_top(), vec2(-1.0, 0.0), vec2(0.0, 1.0)),
        (rect.left_bottom(), vec2(1.0, 0.0), vec2(0.0, -1.0)),
        (rect.right_bottom(), vec2(-1.0, 0.0), vec2(0.0, -1.0)),
    ];
    for (p, a, b) in pts {
        painter.line_segment([p, p + a * len], s);
        painter.line_segment([p, p + b * len], s);
    }
}

/// Lampka statusu z poświatą.
pub fn lamp(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), egui::Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    p.circle_filled(c, 6.0, color.gamma_multiply(0.18));
    p.circle_filled(c, 4.2, Color32::from_rgb(12, 12, 12));
    p.circle_filled(c, 3.4, color);
    p.circle_filled(c + vec2(-1.0, -1.0), 1.1, Color32::from_white_alpha(140));
}

/// Sekcja-panel z nagłówkiem w stylu tabliczki znamionowej.
pub fn section<R>(ui: &mut Ui, code: &str, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let frame = egui::Frame::new()
        .fill(BG_PLATE)
        .stroke(Stroke::new(1.0, Color32::from_rgb(48, 52, 58)))
        .corner_radius(CornerRadius::same(2))
        .inner_margin(Margin {
            left: 12,
            right: 12,
            top: 8,
            bottom: 10,
        });
    let resp = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(4.0, 14.0), egui::Sense::hover());
            ui.painter().rect_filled(r, 0.0, AMBER);
            ui.label(egui::RichText::new(code).font(mono(11.0)).color(AMBER));
            ui.label(egui::RichText::new(title).font(mono(12.5)).color(TEXT).strong());
        });
        let r = ui.available_rect_before_wrap();
        ui.painter().hline(
            r.x_range(),
            r.top() + 1.0,
            Stroke::new(1.0, Color32::from_rgb(48, 52, 58)),
        );
        ui.add_space(6.0);
        add(ui)
    });
    rivets(ui.painter(), resp.response.rect, 5.0);
    ui.add_space(8.0);
    resp.inner
}

/// Główny przycisk akcji (bursztynowy).
pub fn primary_button(ui: &mut Ui, text: &str, width: f32) -> egui::Response {
    let b = egui::Button::new(
        egui::RichText::new(text)
            .font(mono(14.0))
            .color(Color32::from_rgb(16, 16, 16))
            .strong(),
    )
    .fill(AMBER)
    .stroke(Stroke::new(1.0, Color32::from_rgb(255, 210, 90)))
    .min_size(vec2(width, 34.0));
    ui.add(b)
}

pub fn dim(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).font(mono(11.0)).color(TEXT_DIM)
}

pub fn value(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text.into()).font(mono(13.0)).color(TEXT)
}
