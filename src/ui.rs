//! the v3 widget kit: tokens, type and every control, all painted by hand so they match the design
//! instead of egui's defaults. shared rules: lime only for state and your values, surfaces split by
//! value not borders, mono for every number, and small eased transitions on anything that changes.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};
use std::ops::RangeInclusive;
use std::sync::Arc;

pub mod tok {
    use eframe::egui::Color32;
    pub const PANEL: Color32 = Color32::from_rgb(0x12, 0x14, 0x11);
    pub const CARD: Color32 = Color32::from_rgb(0x1a, 0x1c, 0x18);
    pub const RAISED: Color32 = Color32::from_rgb(0x22, 0x25, 0x1f);
    pub const WELL: Color32 = Color32::from_rgb(0x0e, 0x0f, 0x0c);
    pub const TRACK: Color32 = Color32::from_rgb(0x2a, 0x2d, 0x26);
    pub const TEXT: Color32 = Color32::from_rgb(0xec, 0xee, 0xe6);
    pub const LABEL: Color32 = Color32::from_rgb(0xbc, 0xc1, 0xb3);
    pub const SUB: Color32 = Color32::from_rgb(0x8b, 0x91, 0x81);
    pub const MUTED: Color32 = Color32::from_rgb(0x6c, 0x72, 0x64);
    pub const ON_ACCENT: Color32 = Color32::from_rgb(0x14, 0x19, 0x05);
    pub const AMBER: Color32 = Color32::from_rgb(0xf2, 0xb5, 0x44);
    pub const HAIR: Color32 = Color32::from_rgba_premultiplied(14, 14, 14, 14);
    pub const LIME: Color32 = Color32::from_rgb(0xc8, 0xf1, 0x35);
}
use tok::*;

/// how long hover and state transitions take, in seconds
const EASE: f32 = 0.14;

// ---------------------------------------------------------------------------------------- type

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
    };
    add("hanken", include_bytes!("../assets/fonts/HankenGrotesk-Regular.ttf"));
    add("hanken_md", include_bytes!("../assets/fonts/HankenGrotesk-Medium.ttf"));
    add("hanken_sb", include_bytes!("../assets/fonts/HankenGrotesk-SemiBold.ttf"));
    add("schibsted_sb", include_bytes!("../assets/fonts/SchibstedGrotesk-SemiBold.ttf"));
    add("schibsted_b", include_bytes!("../assets/fonts/SchibstedGrotesk-Bold.ttf"));
    add("jbmono", include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"));
    add("lucide", include_bytes!("../assets/lucide.ttf"));

    let fam = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, fam(&["hanken", "lucide"]));
    fonts.families.insert(FontFamily::Monospace, fam(&["jbmono", "hanken", "lucide"]));
    for (name, list) in [
        ("medium", fam(&["hanken_md", "lucide"])),
        ("semibold", fam(&["hanken_sb", "lucide"])),
        ("title", fam(&["schibsted_b", "lucide"])),
        ("title_sb", fam(&["schibsted_sb", "lucide"])),
        ("icons", fam(&["lucide"])),
    ] {
        fonts.families.insert(FontFamily::Name(name.into()), list);
    }
    ctx.set_fonts(fonts);
}

pub fn setup_style(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT);
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = CARD;
    v.extreme_bg_color = WELL;
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(200, 241, 53, 70);
    v.selection.stroke = Stroke::new(1.0_f32, TEXT);
    v.text_cursor.stroke = Stroke::new(1.5_f32, LIME);
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    style.visuals = v;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    style.text_styles.insert(egui::TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(egui::TextStyle::Button, FontId::new(13.0, FontFamily::Proportional));
    style.text_styles.insert(egui::TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace));
    style.drag_value_text_style = egui::TextStyle::Monospace;
    ctx.set_global_style(style);
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}
pub fn title_sb(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title_sb".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

// -------------------------------------------------------------------------------------- helpers

pub fn lerp(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a.clamp(0.0, 1.0) * 255.0) as u8)
}

/// text or knob colour that reads on top of the accent, picked by luminance
pub fn on_accent(accent: Color32) -> Color32 {
    let l = 0.2126 * accent.r() as f32 + 0.7152 * accent.g() as f32 + 0.0722 * accent.b() as f32;
    if l > 140.0 { ON_ACCENT } else { TEXT }
}

fn anim(ui: &Ui, id: Id, on: bool) -> f32 {
    ui.ctx().animate_bool_with_time(id, on, EASE)
}

pub fn text(ui: &Ui, pos: Pos2, align: Align2, s: &str, font: FontId, color: Color32) -> Rect {
    ui.painter().text(pos, align, s, font, color)
}

pub fn text_width(ui: &Ui, s: &str, font: FontId) -> f32 {
    ui.painter().layout_no_wrap(s.to_string(), font, TEXT).size().x
}

pub fn icon(ui: &Ui, center: Pos2, glyph: char, size: f32, color: Color32) {
    ui.painter().text(
        center,
        Align2::CENTER_CENTER,
        glyph.to_string(),
        FontId::new(size, FontFamily::Name("icons".into())),
        color,
    );
}

pub fn hairline(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, HAIR);
}

/// a card: the opaque surface everything sits on
pub fn card<R>(ui: &mut Ui, pad: Vec2, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::default()
        .fill(CARD)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(pad.x as i8, pad.y as i8))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// a card that stretches down to the bottom of the space it's in, so a column of cards ends flush
/// with its neighbour whatever the window height
pub fn card_fill<R>(ui: &mut Ui, pad: Vec2, add: impl FnOnce(&mut Ui) -> R) -> R {
    let h = (ui.available_height() - pad.y * 2.0).max(0.0);
    card(ui, pad, |ui| {
        ui.set_min_height(h);
        add(ui)
    })
}

/// style a text box: sunken well, hairline edge that lights up with the accent while you type
pub fn field_style(ui: &mut Ui, accent: Color32) {
    let s = ui.style_mut();
    s.visuals.extreme_bg_color = WELL;
    for (w, st) in [
        (&mut s.visuals.widgets.inactive, alpha(TEXT, 0.06)),
        (&mut s.visuals.widgets.hovered, alpha(accent, 0.5)),
        (&mut s.visuals.widgets.active, accent),
    ] {
        w.bg_stroke = Stroke::new(1.0_f32, st);
        w.corner_radius = CornerRadius::same(7);
    }
    s.visuals.selection.stroke = Stroke::new(1.0_f32, accent);
}

/// one-line text box
pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32, font: FontId, accent: Color32) -> Response {
    ui.scope(|ui| {
        field_style(ui, accent);
        ui.add_sized(
            [width, 30.0],
            egui::TextEdit::singleline(text).hint_text(hint).font(font).margin(Vec2::new(8.0, 6.0)),
        )
    })
    .inner
}

/// multi-line mono editor for scripts
pub fn code_editor(ui: &mut Ui, text: &mut String, rows: usize, accent: Color32) -> Response {
    ui.scope(|ui| {
        field_style(ui, accent);
        ui.add(
            egui::TextEdit::multiline(text)
                .font(mono(12.5))
                .code_editor()
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                .lock_focus(true)
                .margin(Vec2::new(10.0, 8.0)),
        )
    })
    .inner
}

/// small square icon button for list actions (move, delete)
pub fn mini_icon(ui: &mut Ui, glyph: char, tip: &str, enabled: bool, danger: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), if enabled { Sense::click() } else { Sense::hover() });
    let hov = anim(ui, resp.id.with("h"), enabled && resp.hovered());
    if hov > 0.0 {
        ui.painter().rect_filled(rect, CornerRadius::same(6), alpha(RAISED, hov));
    }
    let hot = if danger { Color32::from_rgb(0xff, 0x8a, 0x6b) } else { TEXT };
    let col = if enabled { lerp(SUB, hot, hov) } else { alpha(MUTED, 0.4) };
    icon(ui, rect.center(), glyph, 13.0, col);
    if enabled { resp.on_hover_text(tip) } else { resp }
}

/// quiet group header: name and a hairline running to the edge
pub fn group_header(ui: &mut Ui, name: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
    let tr = text(ui, Pos2::new(r.left() + 10.0, r.center().y + 2.0), Align2::LEFT_CENTER, name, semibold(11.0), SUB);
    ui.painter().rect_filled(
        Rect::from_min_max(Pos2::new(tr.right() + 8.0, r.center().y + 2.0), Pos2::new(r.right() - 6.0, r.center().y + 3.0)),
        0.0,
        HAIR,
    );
}

pub fn card_title(ui: &mut Ui, s: &str) {
    ui.label(egui::RichText::new(s).font(title_sb(15.0)).color(TEXT));
}

// ------------------------------------------------------------------------------------ controls

/// switch with a sliding knob. lime track when on, the knob flips to the on-accent colour.
pub fn toggle(ui: &mut Ui, on: &mut bool, accent: Color32) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = anim(ui, resp.id, *on);
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    let p = ui.painter();
    if hov > 0.0 {
        p.rect_filled(rect.expand(3.0), CornerRadius::same(14), alpha(accent, 0.10 * hov));
    }
    p.rect_filled(rect, CornerRadius::same(11), lerp(TRACK, accent, t));
    let x = egui::lerp(rect.left() + 11.0..=rect.right() - 11.0, t);
    p.circle_filled(Pos2::new(x, rect.center().y), 8.0, lerp(SUB, on_accent(accent), t));
    resp
}

/// the row checkbox: a rounded box that fills with the accent while the tick draws itself in.
/// the whole row is the hit target and lights up faintly on hover.
pub fn checkbox(ui: &mut Ui, on: &mut bool, label: &str, hint: &str, accent: Color32) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 36.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = anim(ui, resp.id, *on);
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    let p = ui.painter();
    if hov > 0.0 {
        p.rect_filled(rect.expand2(Vec2::new(6.0, 0.0)), CornerRadius::same(8), alpha(TEXT, 0.03 * hov));
    }
    let b = Rect::from_center_size(Pos2::new(rect.left() + 9.0, rect.center().y), Vec2::splat(18.0));
    p.rect_filled(b, CornerRadius::same(5), lerp(WELL, accent, t));
    p.rect_stroke(
        b,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, lerp(lerp(alpha(TEXT, 0.14), alpha(TEXT, 0.30), hov), accent, t)),
        StrokeKind::Inside,
    );
    if t > 0.01 {
        // the tick draws along its path as t rises: short stroke first, then the long one
        let a = b.left_top() + Vec2::new(4.6, 9.4);
        let m = b.left_top() + Vec2::new(7.6, 12.4);
        let z = b.left_top() + Vec2::new(13.6, 5.8);
        let ink = Stroke::new(2.0_f32, on_accent(accent));
        let k = (t / 0.4).min(1.0);
        p.line_segment([a, a + (m - a) * k], ink);
        if t > 0.4 {
            let k2 = ((t - 0.4) / 0.6).min(1.0);
            p.line_segment([m, m + (z - m) * k2], ink);
        }
    }
    let tx = b.right() + 11.0;
    let lr = text(ui, Pos2::new(tx, rect.center().y), Align2::LEFT_CENTER, label, body(13.0), TEXT);
    if !hint.is_empty() {
        text(ui, Pos2::new(lr.right() + 8.0, rect.center().y + 0.5), Align2::LEFT_CENTER, hint, body(12.0), SUB);
    }
    resp
}

/// one lime-filled track with ring thumbs. `lo` is None for a single-value slider.
fn track(
    ui: &mut Ui,
    id_salt: &str,
    lo: Option<&mut f32>,
    hi: &mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    accent: Color32,
) -> Response {
    let (rect, mut resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::click_and_drag());
    let (a, z) = (*range.start(), *range.end());
    let to_x = |v: f32| rect.left() + 7.0 + (v - a) / (z - a) * (rect.width() - 14.0);
    let from_x = |x: f32| {
        let v = a + ((x - rect.left() - 7.0) / (rect.width() - 14.0)).clamp(0.0, 1.0) * (z - a);
        ((v / step).round() * step).clamp(a, z)
    };
    let drag_id = resp.id.with(id_salt).with("which");
    let mut lo = lo;

    match resp.interact_pointer_pos() {
        Some(pos) => {
            // the thumb is chosen the moment the press lands and kept until you let go. waiting
            // for egui's drag start moved the last drag's thumb to the pointer first, which then
            // was the nearer one, so the first thumb you ever dragged was the only one you could
            let held: Option<bool> = ui.data(|d| d.get_temp(drag_id));
            let which_hi = match (held, &lo) {
                (Some(w), _) => Some(w),
                (None, None) => Some(true),
                (None, Some(l)) => {
                    let (dl, dh) = ((pos.x - to_x(**l)).abs(), (pos.x - to_x(*hi)).abs());
                    if (dl - dh).abs() > 0.5 {
                        Some(dl > dh)
                    } else if (pos.x - to_x(*hi)).abs() >= 1.0 {
                        // on top of each other: the way you pull decides, so they always come apart
                        Some(pos.x > to_x(*hi))
                    } else {
                        None
                    }
                }
            };
            if let Some(w) = which_hi {
                ui.data_mut(|d| d.insert_temp(drag_id, w));
                let v = from_x(pos.x);
                match (&mut lo, w) {
                    (Some(l), false) => **l = v.min(*hi),
                    (Some(l), true) => *hi = v.max(**l),
                    (None, _) => *hi = v,
                }
                resp.mark_changed();
            }
        }
        None => ui.data_mut(|d| d.remove::<bool>(drag_id)),
    }

    let active = resp.is_pointer_button_down_on() || resp.dragged();
    let hov = anim(ui, resp.id.with("h"), resp.hovered() || active);
    let y = rect.center().y;
    let p = ui.painter();
    p.rect_filled(
        Rect::from_min_max(Pos2::new(rect.left() + 7.0, y - 2.0), Pos2::new(rect.right() - 7.0, y + 2.0)),
        CornerRadius::same(2),
        TRACK,
    );
    let start = lo.as_ref().map(|l| to_x(**l)).unwrap_or(rect.left() + 7.0);
    p.rect_filled(
        Rect::from_min_max(Pos2::new(start, y - 2.0), Pos2::new(to_x(*hi), y + 2.0)),
        CornerRadius::same(2),
        accent,
    );
    let mut thumbs = vec![to_x(*hi)];
    if let Some(l) = &lo {
        thumbs.push(to_x(**l));
    }
    for x in thumbs {
        let c = Pos2::new(x, y);
        if hov > 0.0 {
            p.circle_filled(c, 7.0 + 5.0 * hov, alpha(accent, 0.16 * hov));
        }
        p.circle_filled(c, 7.0, accent);
        p.circle_filled(c, 3.6, CARD);
    }
    resp
}

/// typeable number: mono, sunken, drag to nudge or click to type. clamps on commit.
pub fn num_box(ui: &mut Ui, v: &mut f32, range: RangeInclusive<f32>, decimals: usize, width: f32, accent: Color32) -> Response {
    ui.scope(|ui| {
        let s = ui.style_mut();
        s.spacing.interact_size = Vec2::new(width, 26.0);
        s.spacing.button_padding = Vec2::new(6.0, 3.0);
        let w = &mut s.visuals.widgets;
        for (st, stroke) in [
            (&mut w.inactive, Stroke::new(1.0_f32, alpha(TEXT, 0.06))),
            (&mut w.hovered, Stroke::new(1.0_f32, alpha(accent, 0.55))),
            (&mut w.active, Stroke::new(1.0_f32, accent)),
        ] {
            st.bg_fill = WELL;
            st.weak_bg_fill = WELL;
            st.bg_stroke = stroke;
            st.corner_radius = CornerRadius::same(7);
            st.fg_stroke = Stroke::new(1.0_f32, TEXT);
            st.expansion = 0.0;
        }
        s.visuals.extreme_bg_color = WELL;
        let speed = ((*range.end() - *range.start()) / 300.0).max(0.01);
        ui.add(
            egui::DragValue::new(v)
                .range(range)
                .speed(speed)
                .fixed_decimals(decimals),
        )
    })
    .inner
}

/// label, slider and a typeable box, one line
pub fn slider_row(
    ui: &mut Ui,
    label: &str,
    label_w: f32,
    v: &mut f32,
    range: RangeInclusive<f32>,
    decimals: usize,
    unit: &str,
    accent: Color32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_height(42.0);
        ui.spacing_mut().item_spacing.x = 12.0;
        row_label(ui, label, label_w);
        changed = slider_controls(ui, label, v, range, decimals, unit, accent);
    });
    changed
}

/// the slider, its box and the unit, laid out in the current row and filling what's left of it.
/// `id` keeps the thumb's drag state apart from other sliders in the same place.
pub fn slider_controls(
    ui: &mut Ui,
    id: &str,
    v: &mut f32,
    range: RangeInclusive<f32>,
    decimals: usize,
    unit: &str,
    accent: Color32,
) -> bool {
    let step = 10f32.powi(-(decimals as i32));
    let box_w = 62.0;
    // whatever isn't the box, the unit and the gaps between them goes to the track; leaving the
    // gaps out makes the row overflow and widens everything below it
    let gap = ui.spacing().item_spacing.x;
    let rest = if unit.is_empty() { box_w + gap } else { box_w + text_width(ui, unit, body(12.0)) + 2.0 * gap };
    let mut changed = false;
    ui.allocate_ui(Vec2::new((ui.available_width() - rest).max(40.0), 22.0), |ui| {
        changed |= track(ui, id, None, v, range.clone(), step, accent).changed();
    });
    changed |= num_box(ui, v, range, decimals, box_w, accent).changed();
    if !unit.is_empty() {
        ui.label(egui::RichText::new(unit).font(body(12.0)).color(SUB));
    }
    changed
}

/// label, two-thumb slider and a typeable box for each end
pub fn range_row(
    ui: &mut Ui,
    label: &str,
    label_w: f32,
    lo: &mut f32,
    hi: &mut f32,
    range: RangeInclusive<f32>,
    decimals: usize,
    unit: &str,
    accent: Color32,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_height(42.0);
        ui.spacing_mut().item_spacing.x = 10.0;
        row_label(ui, label, label_w);
        changed = range_controls(ui, label, lo, hi, range, decimals, unit, accent);
    });
    changed
}

/// the two-thumb slider, a box for each end and the unit, filling what's left of the row. the
/// ends meet when both sit on the same value: that's a fixed delay, no randomness.
pub fn range_controls(
    ui: &mut Ui,
    id: &str,
    lo: &mut f32,
    hi: &mut f32,
    range: RangeInclusive<f32>,
    decimals: usize,
    unit: &str,
    accent: Color32,
) -> bool {
    let step = 10f32.powi(-(decimals as i32));
    let mut changed = false;
    // narrower boxes in a crowded row (a count sits before the range), so the track keeps room
    let box_w = if ui.available_width() < 300.0 { 46.0 } else { 56.0 };
    let gap = ui.spacing().item_spacing.x;
    let dash = text_width(ui, "–", mono(12.0));
    let fixed = if unit.is_empty() {
        box_w * 2.0 + dash + 3.0 * gap
    } else {
        box_w * 2.0 + dash + text_width(ui, unit, body(12.0)) + 4.0 * gap
    };
    ui.allocate_ui(Vec2::new((ui.available_width() - fixed).max(40.0), 22.0), |ui| {
        changed |= track(ui, id, Some(lo), hi, range.clone(), step, accent).changed();
    });
    let (r_lo, r_hi) = (*range.start()..=*hi, *lo..=*range.end());
    changed |= num_box(ui, lo, r_lo, decimals, box_w, accent).changed();
    ui.label(egui::RichText::new("–").font(mono(12.0)).color(SUB));
    changed |= num_box(ui, hi, r_hi, decimals, box_w, accent).changed();
    if !unit.is_empty() {
        ui.label(egui::RichText::new(unit).font(body(12.0)).color(SUB));
    }
    if *lo > *hi {
        std::mem::swap(lo, hi);
    }
    changed
}

/// `s` cut to fit in `max_w`, with an ellipsis when something had to go
pub fn ellipsize(ui: &Ui, s: &str, font: FontId, max_w: f32) -> String {
    if text_width(ui, s, font.clone()) <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut n = chars.len();
    while n > 0 {
        n -= 1;
        let cut: String = chars[..n].iter().collect::<String>().trim_end().to_string();
        let shown = format!("{cut}…");
        if text_width(ui, &shown, font.clone()) <= max_w {
            return shown;
        }
    }
    "…".into()
}

/// fixed-width row label; an empty label takes no space, so a row can be just the control
pub fn row_label(ui: &mut Ui, s: &str, w: f32) {
    if s.is_empty() {
        return;
    }
    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
    text(ui, Pos2::new(r.left(), r.center().y), Align2::LEFT_CENTER, s, body(13.0), LABEL);
}

/// a keycap: shows the bound key, "Bind" in quiet text when nothing is bound, and pulses while it
/// waits for a press
pub fn keycap(ui: &mut Ui, key: &str, listening: bool, accent: Color32) -> Response {
    let unbound = key.trim().is_empty() || key.eq_ignore_ascii_case("none");
    let shown = if listening {
        "Press a key"
    } else if unbound {
        "Bind"
    } else {
        key
    };
    let font = if unbound && !listening { body(12.5) } else { mono(11.5) };
    let w = text_width(ui, shown, font.clone()) + if unbound && !listening { 8.0 } else { 16.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w.max(26.0), 26.0), Sense::click());
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    let p = ui.painter();
    if listening {
        let pulse = (ui.input(|i| i.time) * 4.0).sin() as f32 * 0.5 + 0.5;
        p.rect_filled(rect, CornerRadius::same(7), alpha(accent, 0.14 + 0.10 * pulse));
        p.rect_stroke(rect, CornerRadius::same(7), Stroke::new(1.0_f32, accent), StrokeKind::Inside);
        text(ui, rect.center(), Align2::CENTER_CENTER, shown, font, accent);
        ui.ctx().request_repaint();
    } else if unbound {
        text(ui, rect.center(), Align2::CENTER_CENTER, shown, font, lerp(SUB, TEXT, hov));
    } else {
        // a little depth so it reads as a key: darker lip along the bottom
        p.rect_filled(rect, CornerRadius::same(7), lerp(PANEL, RAISED, hov));
        p.rect_filled(
            Rect::from_min_max(Pos2::new(rect.left() + 2.0, rect.bottom() - 2.0), Pos2::new(rect.right() - 2.0, rect.bottom())),
            CornerRadius::same(2),
            alpha(Color32::BLACK, 0.35),
        );
        p.rect_stroke(rect, CornerRadius::same(7), Stroke::new(1.0_f32, alpha(TEXT, 0.07)), StrokeKind::Inside);
        text(ui, rect.center() - Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, shown, font, TEXT);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// segmented control with a pill that slides to the chosen option
pub fn segmented(ui: &mut Ui, id: &str, options: &[&str], sel: &mut usize) -> bool {
    let font = medium(13.0);
    let widths: Vec<f32> = options.iter().map(|o| text_width(ui, o, font.clone()) + 28.0).collect();
    let total = widths.iter().sum::<f32>() + 6.0 + 2.0 * (options.len() as f32 - 1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, 34.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(11), WELL);
    let mut x = rect.left() + 3.0;
    let mut boxes = Vec::new();
    for w in &widths {
        boxes.push(Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), Vec2::new(*w, rect.height() - 6.0)));
        x += w + 2.0;
    }
    let gid = Id::new(id);
    let px = ui.ctx().animate_value_with_time(gid.with("x"), boxes[*sel].left(), EASE);
    let pw = ui.ctx().animate_value_with_time(gid.with("w"), boxes[*sel].width(), EASE);
    ui.painter().rect_filled(
        Rect::from_min_size(Pos2::new(px, rect.top() + 3.0), Vec2::new(pw, rect.height() - 6.0)),
        CornerRadius::same(8),
        CARD,
    );
    let mut changed = false;
    for (i, (b, o)) in boxes.iter().zip(options).enumerate() {
        let resp = ui.interact(*b, gid.with(i), Sense::click());
        if resp.clicked() && *sel != i {
            *sel = i;
            changed = true;
        }
        let hov = anim(ui, resp.id.with("h"), resp.hovered());
        let col = if *sel == i { TEXT } else { lerp(SUB, LABEL, hov) };
        text(ui, b.center(), Align2::CENTER_CENTER, o, font.clone(), col);
    }
    changed
}

/// quiet text button: grey, brightens on hover
pub fn text_btn(ui: &mut Ui, s: &str) -> Response {
    let font = body(12.5);
    let w = text_width(ui, s, font.clone()) + 8.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), Sense::click());
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    text(ui, rect.center(), Align2::CENTER_CENTER, s, font, lerp(SUB, TEXT, hov));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// filled or subtle action button
pub fn button(ui: &mut Ui, s: &str, filled: bool, color: Color32) -> Response {
    let font = semibold(12.5);
    let w = text_width(ui, s, font.clone()) + 26.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    let p = ui.painter();
    if filled {
        p.rect_filled(rect, CornerRadius::same(8), lerp(color, Color32::WHITE, 0.10 * hov));
        text(ui, rect.center(), Align2::CENTER_CENTER, s, font, on_accent(color));
    } else {
        p.rect_filled(rect, CornerRadius::same(8), lerp(PANEL, RAISED, hov));
        p.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, alpha(TEXT, 0.07)), StrokeKind::Inside);
        text(ui, rect.center(), Align2::CENTER_CENTER, s, font, color);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// selectable chip, for small exclusive choices (backgrounds, sound packs)
pub fn chip(ui: &mut Ui, s: &str, selected: bool, accent: Color32) -> Response {
    let font = medium(12.5);
    let w = text_width(ui, s, font.clone()) + 22.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    let t = anim(ui, resp.id, selected);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), lerp(lerp(WELL, PANEL, hov), alpha(accent, 0.12), t));
    p.rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, lerp(alpha(TEXT, 0.06), accent, t)),
        StrokeKind::Inside,
    );
    text(ui, rect.center(), Align2::CENTER_CENTER, s, font, lerp(LABEL, accent, t));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// a compact picker: the choice and a chevron, opening a list under it. true when the choice
/// changed.
pub fn dropdown(ui: &mut Ui, id: &str, options: &[&str], sel: &mut usize, width: f32, accent: Color32) -> bool {
    let font = medium(12.5);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
    let pid = Id::new(id).with("popup");
    let open = egui::Popup::is_id_open(ui.ctx(), pid);
    let hov = anim(ui, resp.id.with("h"), resp.hovered() || open);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), lerp(WELL, PANEL, hov));
    p.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0_f32, alpha(TEXT, 0.06 + 0.06 * hov)), StrokeKind::Inside);
    let shown = options.get(*sel).copied().unwrap_or("");
    text(ui, Pos2::new(rect.left() + 11.0, rect.center().y), Align2::LEFT_CENTER, shown, font.clone(), TEXT);
    // a chevron, drawn so it needs no icon font
    let c = Pos2::new(rect.right() - 14.0, rect.center().y + if open { -1.0 } else { 1.0 });
    let (dx, dy) = (3.8, if open { -2.4 } else { 2.4 });
    let ink = Stroke::new(1.5_f32, lerp(SUB, TEXT, hov));
    p.line_segment([c + Vec2::new(-dx, -dy), c], ink);
    p.line_segment([c, c + Vec2::new(dx, -dy)], ink);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut changed = false;
    let frame = egui::Frame::default()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, alpha(TEXT, 0.08)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(5));
    egui::Popup::menu(&resp).id(pid).width(width).gap(4.0).frame(frame).show(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (i, o) in options.iter().enumerate() {
            let (r, item) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::click());
            let h = item.hovered();
            if h {
                ui.painter().rect_filled(r, CornerRadius::same(6), RAISED);
            }
            let col = if i == *sel { accent } else if h { TEXT } else { LABEL };
            text(ui, Pos2::new(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, o, font.clone(), col);
            if item.clicked() {
                if *sel != i {
                    *sel = i;
                    changed = true;
                }
                ui.close();
            }
        }
    });
    changed
}

/// title-bar icon button
pub fn icon_btn(ui: &mut Ui, glyph: char, label: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    if hov > 0.0 {
        ui.painter().rect_filled(rect, CornerRadius::same(8), alpha(RAISED, hov));
    }
    icon(ui, rect.center(), glyph, 15.0, lerp(SUB, TEXT, hov));
    resp.on_hover_text(label)
}

/// a status light: filled accent dot when on, an empty ring when off
pub fn status_dot(ui: &Ui, center: Pos2, on: f32, accent: Color32) {
    let p = ui.painter();
    if on < 1.0 {
        p.circle_stroke(center, 3.2, Stroke::new(1.4_f32, alpha(MUTED, 1.0 - on)));
    }
    if on > 0.0 {
        p.circle_filled(center, 3.6 * (0.6 + 0.4 * on), alpha(accent, on));
    }
}

/// a selectable list row with a status light and an optional keycap on the right
pub fn list_row(ui: &mut Ui, name: &str, on: bool, selected: bool, key: Option<&str>, accent: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    let sel = anim(ui, resp.id.with("s"), selected);
    let lit = anim(ui, resp.id.with("on"), on);
    let p = ui.painter();
    let bg = lerp(alpha(CARD, 0.55 * hov), CARD, sel);
    if bg.a() > 0 {
        p.rect_filled(rect, CornerRadius::same(9), bg);
    }
    status_dot(ui, Pos2::new(rect.left() + 14.0, rect.center().y), lit, accent);
    let ink = lerp(lerp(LABEL, TEXT, lit.max(hov)), TEXT, sel);
    text(ui, Pos2::new(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, name, if selected { medium(13.0) } else { body(13.0) }, ink);
    if let Some(k) = key {
        let font = mono(10.5);
        let w = text_width(ui, k, font.clone()) + 12.0;
        let kr = Rect::from_min_size(Pos2::new(rect.right() - w - 8.0, rect.center().y - 10.0), Vec2::new(w, 20.0));
        p.rect_filled(kr, CornerRadius::same(5), PANEL);
        p.rect_stroke(kr, CornerRadius::same(5), Stroke::new(1.0_f32, alpha(TEXT, 0.06)), StrokeKind::Inside);
        text(ui, kr.center(), Align2::CENTER_CENTER, k, font, LABEL);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// the citron wordmark: "citr", a citrus slice in the accent for the o, "n", and a small v3 tag
/// artwork drawn from a file rather than from shapes: the citron fruit and the brand icons
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Art {
    Fruit,
    Github,
    Discord,
    Kofi,
    Bitcoin,
}

impl Art {
    /// the colour each brand asks for. github's mark is black on light, white on dark.
    pub fn brand(self) -> Color32 {
        match self {
            Art::Fruit | Art::Github => TEXT,
            Art::Discord => Color32::from_rgb(0x58, 0x65, 0xF2),
            Art::Kofi => Color32::from_rgb(0xFF, 0x5E, 0x5B),
            Art::Bitcoin => Color32::from_rgb(0xF7, 0x93, 0x1A),
        }
    }

    /// width over height of the drawn shape
    pub fn aspect(self) -> f32 {
        match self {
            Art::Fruit => FRUIT_CROP[2] as f32 / FRUIT_CROP[3] as f32,
            _ => 1.0,
        }
    }
}

/// the fruit inside citron_fruit.png: x, y, w, h. the slice is the bottom w×w of it, the leaves
/// stand on top.
const FRUIT_CROP: [u32; 4] = [43, 22, 114, 156];

/// white artwork rendered at exactly `px` physical pixels, so it's drawn 1:1 instead of being
/// scaled on the gpu. cached per size; tinted when painted.
fn art_texture(ctx: &egui::Context, art: Art, px: [usize; 2]) -> Option<egui::TextureHandle> {
    let id = Id::new(("art", art, px));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(t);
    }
    let [w, h] = px;
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let rgba: Vec<u8> = match art {
        Art::Fruit => {
            let img = image::load_from_memory(include_bytes!("../assets/citron_fruit.png")).ok()?.to_rgba8();
            let [x, y, cw, ch] = FRUIT_CROP;
            let crop = image::imageops::crop_imm(&img, x, y, cw, ch).to_image();
            let small = image::imageops::resize(&crop, w as u32, h as u32, image::imageops::FilterType::Lanczos3);
            // only the coverage matters: white, with the art's alpha
            small.pixels().flat_map(|p| [255, 255, 255, p[3]]).collect()
        }
        _ => {
            let svg: &[u8] = match art {
                Art::Github => include_bytes!("../assets/icons/github.svg"),
                Art::Discord => include_bytes!("../assets/icons/discord.svg"),
                Art::Kofi => include_bytes!("../assets/icons/kofi.svg"),
                _ => include_bytes!("../assets/icons/bitcoin.svg"),
            };
            let tree = resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()).ok()?;
            let mut pix = resvg::tiny_skia::Pixmap::new(w as u32, h as u32)?;
            let size = tree.size();
            let scale = (w as f32 / size.width()).min(h as f32 / size.height());
            resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pix.as_mut());
            // premultiplied white is just the alpha in every channel
            pix.pixels().iter().flat_map(|p| [255, 255, 255, p.alpha()]).collect()
        }
    };
    let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
    let tex = ctx.load_texture(format!("art-{art:?}-{w}x{h}"), image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    Some(tex)
}

/// paint artwork `h` points tall with its left edge at `left` and its middle at `cy`, snapped to
/// whole pixels so it stays sharp. returns where it went.
pub fn paint_art(ui: &Ui, art: Art, left: f32, cy: f32, h: f32, tint: Color32) -> Rect {
    let ppp = ui.ctx().pixels_per_point();
    let hp = (h * ppp).round().max(1.0);
    let wp = (h * art.aspect() * ppp).round().max(1.0);
    let x = (left * ppp).round() / ppp;
    let y = ((cy - h / 2.0) * ppp).round() / ppp;
    let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(wp / ppp, hp / ppp));
    if let Some(tex) = art_texture(ui.ctx(), art, [wp as usize, hp as usize]) {
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        ui.painter().image(tex.id(), rect, uv, tint);
    }
    rect
}

/// "citron" with the fruit from the original logo standing in for the o: the slice sits on the
/// baseline a little taller than the lowercase letters, the leaves reach up past them
pub fn wordmark(ui: &mut Ui, accent: Color32) {
    let size = 22.0;
    let font = title_sb(size);
    let citr = ui.painter().layout_no_wrap("citr".into(), font.clone(), TEXT);
    let n = ui.painter().layout_no_wrap("n".into(), font.clone(), TEXT);
    let baseline = citr.rows.first().and_then(|r| r.glyphs.first().map(|g| r.pos.y + g.pos.y)).unwrap_or(size * 0.8);
    // schibsted's x-height is 0.53 em; the original slice is 1.17 of it across
    let xh = 0.53 * size;
    let d = 1.17 * xh;
    let fruit_h = d / Art::Fruit.aspect();
    let tag_w = text_width(ui, "v3", mono(10.5)) + 10.0;
    // the "n" brings its own side bearing (about 2 points at this size), so the right gap is mostly
    // the n's own. on the left only the r's arm reaches toward the slice, and up where the slice
    // already curves away, so the slice tucks in close under it
    let (gap_l, gap_r) = (0.5, 0.3);
    let total = citr.size().x + gap_l + d + gap_r + n.size().x + 8.0 + tag_w;
    let (r, _) = ui.allocate_exact_size(Vec2::new(total, 30.0), Sense::hover());
    // the text is centred on the row like everywhere else; everything else hangs off its baseline
    let top = r.center().y - citr.size().y / 2.0;
    let base = top + baseline;
    let p = ui.painter();
    p.galley(Pos2::new(r.left(), top), citr.clone(), TEXT);
    // the slice's middle sits on the middle of the x-height; the png has the leaves above it
    let slice_cy = base - xh / 2.0;
    let fruit_top = slice_cy + d / 2.0 - fruit_h;
    paint_art(ui, Art::Fruit, r.left() + citr.size().x + gap_l, fruit_top + fruit_h / 2.0, fruit_h, accent);
    let nx = r.left() + citr.size().x + gap_l + d + gap_r;
    ui.painter().galley(Pos2::new(nx, top), n.clone(), TEXT);
    let tr = Rect::from_min_size(Pos2::new(nx + n.size().x + 8.0, base - 12.0), Vec2::new(tag_w, 16.0));
    ui.painter().rect_filled(tr, CornerRadius::same(5), alpha(accent, 0.13));
    text(ui, tr.center(), Align2::CENTER_CENTER, "v3", mono(10.5), accent);
}

/// a row in a list of links: brand icon, name, a quiet detail, and on the right either an arrow
/// (it opens something) or a word (it does something here). the hover wash reaches past the
/// content so the icon lines up with the card's other text.
pub fn link_row(ui: &mut Ui, art: Art, name: &str, detail: &str, detail_mono: bool, action: Option<&str>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 31.0), Sense::click());
    let hov = anim(ui, resp.id.with("h"), resp.hovered());
    let p = ui.painter();
    if hov > 0.0 {
        p.rect_filled(rect.expand2(Vec2::new(8.0, 1.0)), CornerRadius::same(8), alpha(RAISED, hov));
    }
    let cy = rect.center().y;
    paint_art(ui, art, rect.left(), cy, 17.0, art.brand());
    let nr = text(ui, Pos2::new(rect.left() + 30.0, cy), Align2::LEFT_CENTER, name, medium(13.0), TEXT);
    let font = if detail_mono { mono(10.5) } else { body(12.0) };
    text(ui, Pos2::new(nr.right() + 10.0, cy + 0.5), Align2::LEFT_CENTER, detail, font, SUB);
    let ink = lerp(SUB, TEXT, hov);
    match action {
        Some(word) => {
            text(ui, Pos2::new(rect.right(), cy), Align2::RIGHT_CENTER, word, body(12.5), ink);
        }
        None => {
            // an arrow out to the top right: it leaves the app
            let c = Pos2::new(rect.right() - 5.0, cy);
            let st = Stroke::new(1.5_f32, ink);
            let (a, b) = (c + Vec2::new(-4.0, 4.0), c + Vec2::new(4.0, -4.0));
            p.line_segment([a, b], st);
            p.line_segment([b, b + Vec2::new(-5.5, 0.0)], st);
            p.line_segment([b, b + Vec2::new(0.0, 5.5)], st);
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
