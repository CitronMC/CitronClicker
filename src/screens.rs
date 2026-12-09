//! the three screens (clicker, macros, settings), the title bar and the background, drawn with the
//! widget kit in `ui`. state and engine plumbing stay in main.rs.

use super::*;
use crate::macros::{Group, Step};
use crate::ui::{self, tok::*};
use eframe::egui::{Align, Align2, Layout, Pos2, Rect, RichText, Sense, Ui, Vec2};

const LABEL_W: f32 = 132.0;

/// a keycap only shows when something is bound
fn bound(k: &str) -> Option<&str> {
    let k = k.trim();
    (!k.is_empty() && !k.eq_ignore_ascii_case("none")).then_some(k)
}

fn sub(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(ui::body(12.0)).color(SUB));
}

fn wrapped(ui: &mut Ui, s: &str, size: f32, color: Color32) {
    ui.add(egui::Label::new(RichText::new(s).font(ui::body(size)).color(color)).wrap());
}

/// name on the left, a control on the right. the hint only shows on hover.
fn control_row(ui: &mut Ui, name: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    let row = ui.horizontal(|ui| {
        ui.set_height(40.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            control(ui);
            ui.add_space(6.0);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.label(RichText::new(name).font(ui::body(13.0)).color(TEXT));
            });
        });
    });
    if !hint.is_empty() {
        row.response.on_hover_text(hint);
    }
}

fn toggle_row(ui: &mut Ui, name: &str, hint: &str, v: &mut bool, accent: Color32) {
    control_row(ui, name, hint, |ui| {
        ui::toggle(ui, v, accent);
    });
}

/// title, description, and the key and on switch on the right
fn detail_header(ui: &mut Ui, name: &str, desc: &str, key: &str, listening: bool, on: &mut bool, accent: Color32) -> bool {
    let mut arm = false;
    ui.horizontal_top(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.add_space(0.0);
            ui::toggle(ui, on, accent);
            if ui::keycap(ui, key, listening, accent).clicked() {
                arm = true;
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new(name).font(ui::title(21.0)).color(TEXT));
                wrapped(ui, desc, 12.5, SUB);
            });
        });
    });
    arm
}

pub(crate) fn tray_menu_item(ui: &mut Ui, glyph: char, label: &str, accent: Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    let hov = resp.hovered();
    if hov {
        ui.painter().rect_filled(rect, CornerRadius::same(6), RAISED);
    }
    let col = if hov { accent } else { TEXT };
    ui::icon(ui, Pos2::new(rect.left() + 16.0, rect.center().y), glyph, 15.0, col);
    ui::text(ui, Pos2::new(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, label, ui::medium(13.0), col);
    resp.clicked()
}

/// the "New macro" row at the end of the list
fn new_row(ui: &mut Ui) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let hov = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.14);
    if hov > 0.0 {
        ui.painter().rect_filled(rect, CornerRadius::same(9), ui::alpha(CARD, 0.55 * hov));
    }
    let col = ui::lerp(SUB, TEXT, hov);
    ui::icon(ui, Pos2::new(rect.left() + 14.0, rect.center().y), ic::PLUS, 13.0, col);
    ui::text(ui, Pos2::new(rect.left() + 28.0, rect.center().y), Align2::LEFT_CENTER, "New macro", ui::body(13.0), col);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// what the hotbar strip asks of its caller
#[derive(Default)]
struct StripOut {
    arm: Option<RebindTarget>,
    import: Option<macros::Edition>,
    /// a slot name typed and confirmed
    rename: Option<(u8, String)>,
}

/// the nine hotbar slots with minecraft's key under each. `used` lights a slot and names it. with
/// `edit` the names are the user's to change: a click on a lit slot opens a box in it.
fn hotbar_strip(
    ui: &mut Ui,
    hotbar: &[String; 9],
    used: &[Option<String>],
    rebind: Option<RebindTarget>,
    note: Option<&str>,
    mut edit: Option<&mut Option<(u8, String)>>,
    accent: Color32,
) -> StripOut {
    let mut out = StripOut::default();
    ui.horizontal(|ui| {
        ui.label(RichText::new("Hotbar").font(ui::body(13.0)).color(LABEL));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if ui::text_btn(ui, "Bedrock").on_hover_text("Read the keys Bedrock has saved").clicked() {
                out.import = Some(macros::Edition::Bedrock);
            }
            if ui::text_btn(ui, "Java").on_hover_text("Read the keys from your Java launcher's options.txt").clicked() {
                out.import = Some(macros::Edition::Java);
            }
            sub(ui, "Import keys from");
        });
    });
    let (strip, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 76.0), Sense::hover());
    ui.painter().rect_filled(strip, CornerRadius::same(10), WELL);
    let gap = 5.0;
    let sw = (strip.width() - 12.0 - gap * 8.0) / 9.0;
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    for s in 0..9 {
        let slot_no = s as u8 + 1;
        let x = strip.left() + 6.0 + s as f32 * (sw + gap);
        let cell = Rect::from_min_size(Pos2::new(x, strip.top() + 6.0), Vec2::new(sw, 40.0));
        let name = used.get(s).cloned().flatten();
        let lit = name.is_some();
        ui.painter().rect_filled(cell, CornerRadius::same(6), PANEL);
        ui.painter().rect_stroke(
            cell,
            CornerRadius::same(6),
            Stroke::new(if lit { 1.5_f32 } else { 1.0 }, if lit { accent } else { ui::alpha(TEXT, 0.06) }),
            StrokeKind::Inside,
        );
        let editing = edit
            .as_ref()
            .is_some_and(|e| e.as_ref().is_some_and(|(sl, _)| *sl == slot_no));
        if editing {
            let slot_edit = edit.as_mut().unwrap();
            let (_, draft) = slot_edit.as_mut().unwrap();
            let resp = ui
                .scope(|ui| {
                    ui::field_style(ui, accent);
                    ui.put(
                        cell.shrink2(Vec2::new(3.0, 8.0)),
                        egui::TextEdit::singleline(draft)
                            .font(ui::medium(10.5))
                            .hint_text("Name")
                            .char_limit(macros::MAX_SLOT_NAME)
                            .margin(Vec2::new(5.0, 3.0)),
                    )
                })
                .inner;
            if escape {
                **slot_edit = None; // dropped, nothing renamed
            } else if resp.lost_focus() {
                out.rename = Some((slot_no, draft.clone()));
                **slot_edit = None;
            } else if !resp.has_focus() {
                resp.request_focus();
            }
        } else if let Some(name) = name {
            if name.is_empty() {
                // a slot in use with no name yet: the number, and a nudge where names are editable
                let hint = if edit.is_some() { "name" } else { "" };
                ui::text(ui, cell.center() - Vec2::new(0.0, if hint.is_empty() { 0.0 } else { 5.0 }), Align2::CENTER_CENTER, &slot_no.to_string(), ui::medium(11.0), SUB);
                if !hint.is_empty() {
                    ui::text(ui, cell.center() + Vec2::new(0.0, 7.0), Align2::CENTER_CENTER, hint, ui::body(9.5), MUTED);
                }
            } else {
                let shown = ui::ellipsize(ui, &name, ui::medium(10.0), sw - 8.0);
                ui::text(ui, cell.center(), Align2::CENTER_CENTER, &shown, ui::medium(10.0), TEXT);
            }
            if lit && edit.is_some() {
                let resp = ui.interact(cell, egui::Id::new(("slot_name", s)), Sense::click());
                let mut tip = "Click to name this slot".to_string();
                if !name.is_empty() && ui::ellipsize(ui, &name, ui::medium(10.0), sw - 8.0) != name {
                    tip = format!("{name}\nClick to rename");
                }
                if resp.on_hover_cursor(egui::CursorIcon::Text).on_hover_text(tip).clicked() {
                    if let Some(e) = edit.as_mut() {
                        **e = Some((slot_no, name.clone()));
                    }
                }
            } else if !name.is_empty() && ui::ellipsize(ui, &name, ui::medium(10.0), sw - 8.0) != name {
                ui.interact(cell, egui::Id::new(("slot_full_name", s)), Sense::hover()).on_hover_text(name);
            }
        }
        // the key under the slot is a rebind target of its own
        let kr = Rect::from_min_size(Pos2::new(x, cell.bottom() + 4.0), Vec2::new(sw, 20.0));
        let target = RebindTarget::Hotbar(s);
        let resp = ui.interact(kr, egui::Id::new(("hotbar_key", s)), Sense::click());
        let listening = rebind == Some(target);
        let hov = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.14);
        if hov > 0.0 || listening {
            ui.painter().rect_filled(kr, CornerRadius::same(5), ui::alpha(RAISED, if listening { 1.0 } else { hov }));
        }
        let key = if listening { "…" } else { hotbar[s].as_str() };
        let col = if listening { accent } else if lit { LABEL } else { ui::lerp(MUTED, LABEL, hov) };
        ui::text(ui, kr.center(), Align2::CENTER_CENTER, key, ui::mono(10.5), col);
        if resp.on_hover_text("Click, then press the key Minecraft uses for this slot").clicked() {
            out.arm = Some(target);
        }
    }
    if let Some(note) = note {
        ui.add_space(2.0);
        sub(ui, note);
    }
    out
}

fn load_bg(path: &std::path::Path) -> Result<egui::ColorImage, String> {
    let img = image::open(path).map_err(|e| format!("Couldn't open that image: {e}"))?;
    // a window this size never needs more than this, and big photos would eat memory as a texture
    let img = if img.width().max(img.height()) > 1920 {
        img.resize(1920, 1920, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

impl CitronApp {
    // ------------------------------------------------------------------------------ background

    pub(crate) fn paint_background(&mut self, ui: &mut Ui, win: Rect) {
        let p = ui.painter().with_clip_rect(win.shrink(6.0));
        match self.background.kind {
            BgKind::None => {}
            // the patterns sit on the panel itself, so they get no dim layer: under one they were
            // too faint to see at all
            BgKind::Grid => {
                let st = Stroke::new(1.0_f32, ui::alpha(TEXT, 0.06));
                let mut x = win.left() + 12.0;
                while x < win.right() {
                    p.line_segment([Pos2::new(x, win.top()), Pos2::new(x, win.bottom())], st);
                    x += 24.0;
                }
                let mut y = win.top() + 12.0;
                while y < win.bottom() {
                    p.line_segment([Pos2::new(win.left(), y), Pos2::new(win.right(), y)], st);
                    y += 24.0;
                }
            }
            BgKind::Dots => {
                let c = ui::alpha(TEXT, 0.17);
                let mut y = win.top() + 9.0;
                while y < win.bottom() {
                    let mut x = win.left() + 9.0;
                    while x < win.right() {
                        p.circle_filled(Pos2::new(x, y), 1.25, c);
                        x += 18.0;
                    }
                    y += 18.0;
                }
            }
            BgKind::Image => {
                self.ensure_bg_texture(ui.ctx());
                if let Some((_, tex)) = &self.bg_tex {
                    // cover: fill the window, crop whatever sticks out, keep it centred
                    let ts = tex.size_vec2();
                    let scale = (win.width() / ts.x).max(win.height() / ts.y);
                    let (uw, vh) = (win.width() / (ts.x * scale), win.height() / (ts.y * scale));
                    let uv = Rect::from_center_size(Pos2::new(0.5, 0.5), Vec2::new(uw, vh));
                    egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
                        .uv(uv)
                        .corner_radius(CornerRadius::same(16))
                        .paint_at(ui, win);
                }
            }
        }
        if self.background.kind == BgKind::Image {
            ui.painter().rect_filled(
                win,
                CornerRadius::same(16),
                ui::alpha(PANEL, self.background.dim / 100.0),
            );
        }
    }

    fn ensure_bg_texture(&mut self, ctx: &egui::Context) {
        let Some(path) = self.background.path.clone() else {
            self.bg_tex = None;
            return;
        };
        let loaded = self.bg_tex.as_ref().is_some_and(|(p, _)| *p == path);
        if loaded || self.bg_failed.as_ref() == Some(&path) {
            return;
        }
        match load_bg(&path) {
            Ok(img) => {
                self.bg_tex = Some((path, ctx.load_texture("citron_bg", img, egui::TextureOptions::LINEAR)));
                self.bg_failed = None;
                self.bg_note = None;
            }
            Err(e) => {
                self.bg_tex = None;
                self.bg_failed = Some(path);
                self.bg_note = Some(e);
            }
        }
    }

    // ------------------------------------------------------------------------------- title bar

    pub(crate) fn title_bar(&mut self, ctx: &egui::Context, ui: &mut Ui) {
        let accent = self.accent;
        let mc = self.engine.signals.mc_running.load(Ordering::Relaxed);
        let mc_label = self.engine.signals.mc_label.lock().map(|l| l.clone()).unwrap_or_default();
        ui.horizontal(|ui| {
            ui.set_height(60.0);
            ui.add_space(20.0);
            ui::wordmark(ui, accent);
            ui.add_space(14.0);
            self.tabs(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                ui.spacing_mut().item_spacing.x = 2.0;
                // with close-to-tray on, the x hides to the tray instead of quitting
                let to_tray = self.tray && self.tray_mgr.is_some();
                if ui::icon_btn(ui, ic::CLOSE, if to_tray { "Hide to tray" } else { "Quit" }).clicked() {
                    if to_tray {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                        self.hidden = true;
                        log_event("hidden to tray (close button)");
                    } else {
                        log_event("exit: close button");
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                if ui::icon_btn(ui, ic::MINUS, "Minimize").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                // the top bar only says something when there's something to say
                if mc {
                    ui.add_space(12.0);
                    let s = "Minecraft found";
                    let w = ui::text_width(ui, s, ui::body(12.5));
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(w + 14.0, 20.0), Sense::hover());
                    ui::status_dot(ui, Pos2::new(r.left() + 3.0, r.center().y), 1.0, accent);
                    ui::text(ui, Pos2::new(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, s, ui::body(12.5), LABEL);
                    // which window the badge means: title, then edition and process
                    if !mc_label.is_empty() {
                        resp.on_hover_text(mc_label.as_str());
                    }
                }
            });
        });
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        let on = usize::from(self.blockhit.enabled) + self.macros.iter().filter(|m| m.enabled).count();
        let items: [(Tab, &str, Option<usize>); 3] = [
            (Tab::Clicker, "Clicker", None),
            (Tab::Macros, "Macros", (on > 0).then_some(on)),
            (Tab::Settings, "Settings", None),
        ];
        let font = ui::medium(13.0);
        let widths: Vec<f32> = items
            .iter()
            .map(|(_, l, n)| {
                ui::text_width(ui, l, font.clone())
                    + 26.0
                    + n.map(|n| ui::text_width(ui, &n.to_string(), ui::mono(11.0)) + 6.0).unwrap_or(0.0)
            })
            .collect();
        let total = widths.iter().sum::<f32>() + 2.0 * (items.len() as f32 - 1.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(total, 34.0), Sense::hover());
        let mut x = rect.left();
        let mut boxes = Vec::new();
        for w in &widths {
            boxes.push(Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(*w, 34.0)));
            x += w + 2.0;
        }
        let sel = items.iter().position(|(t, _, _)| *t == self.tab).unwrap_or(0);
        let px = ui.ctx().animate_value_with_time(egui::Id::new("tab_x"), boxes[sel].left(), 0.16);
        let pw = ui.ctx().animate_value_with_time(egui::Id::new("tab_w"), boxes[sel].width(), 0.16);
        ui.painter().rect_filled(
            Rect::from_min_size(Pos2::new(px, rect.top()), Vec2::new(pw, 34.0)),
            CornerRadius::same(9),
            CARD,
        );
        for ((tab, label, n), b) in items.iter().zip(&boxes) {
            let resp = ui.interact(*b, egui::Id::new(("tab", *label)), Sense::click());
            if resp.clicked() {
                self.tab = *tab;
            }
            let hov = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.14);
            let col = if self.tab == *tab { TEXT } else { ui::lerp(SUB, LABEL, hov) };
            let tx = b.left() + 13.0;
            let r = ui::text(ui, Pos2::new(tx, b.center().y), Align2::LEFT_CENTER, label, font.clone(), col);
            if let Some(n) = n {
                ui::text(ui, Pos2::new(r.right() + 6.0, b.center().y), Align2::LEFT_CENTER, &n.to_string(), ui::mono(11.0), accent);
            }
            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    }

    // --------------------------------------------------------------------------------- clicker

    pub(crate) fn clicker_screen(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        let ctx = ui.ctx().clone();
        let rebind = self.rebind;
        let mut arm: Option<RebindTarget> = None;
        let mut warn = false;
        ui.spacing_mut().item_spacing.y = 12.0;

        ui.horizontal(|ui| {
            ui.set_height(36.0);
            let pages = [ClickerPage::Left, ClickerPage::Right, ClickerPage::Wheel];
            let mut sel = pages.iter().position(|p| *p == self.page).unwrap_or(0);
            if ui::segmented(ui, "clicker_side", &["Left click", "Right click", "Scroll wheel"], &mut sel) {
                self.page = pages[sel];
            }
            let (enabled, hotkey, target) = match self.page {
                ClickerPage::Left => (&mut self.left.enabled, &self.left.hotkey, RebindTarget::Clicker { is_left: true, slot: BindSlot::Hotkey }),
                ClickerPage::Right => (&mut self.right.enabled, &self.right.hotkey, RebindTarget::Clicker { is_left: false, slot: BindSlot::Hotkey }),
                ClickerPage::Wheel => (&mut self.wheel.enabled, &self.wheel.hotkey, RebindTarget::Wheel),
            };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui::toggle(ui, enabled, accent);
                ui.add_space(6.0);
                if ui::keycap(ui, hotkey, rebind == Some(target), accent).clicked() {
                    arm = Some(target);
                }
                ui.label(RichText::new("Toggle").font(ui::body(12.5)).color(SUB));
            });
        });

        if self.page == ClickerPage::Wheel {
            self.wheel_page(ui);
            if let Some(t) = arm {
                self.arm(&ctx, t);
            }
            return;
        }
        let is_left = self.page == ClickerPage::Left;
        let ck = if is_left { &mut self.left } else { &mut self.right };

        ui::card(ui, Vec2::new(20.0, 14.0), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new("Clicks per second").font(ui::title_sb(15.0)).color(TEXT));
            if ck.humanize {
                ui::range_row(ui, "", 0.0, &mut ck.min_cps, &mut ck.max_cps, 1.0..=20.0, 1, "cps", accent);
            } else {
                ui::slider_row(ui, "", 0.0, &mut ck.cps, 1.0..=20.0, 1, "cps", accent);
            }
        });

        ui::card(ui, Vec2::new(20.0, 2.0), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let trig = RebindTarget::Clicker { is_left, slot: BindSlot::Trigger };
            ui.horizontal(|ui| {
                ui.set_height(44.0);
                ui::row_label(ui, "Hold to click", LABEL_W);
                // a keycap like every other bind; unset, it's this clicker's own button
                let shown = if trigger_vk_of(&ck.trigger) == 0 {
                    if is_left { "Left Click" } else { "Right Click" }
                } else {
                    ck.trigger.as_str()
                };
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let cap = ui::keycap(ui, shown, rebind == Some(trig), accent)
                        .on_hover_text("Hold this to click. Esc while binding puts it back to the mouse button");
                    if cap.clicked() {
                        arm = Some(trig);
                    }
                });
            });
            ui::hairline(ui);
            let susp = RebindTarget::Clicker { is_left, slot: BindSlot::Suspend };
            ui.horizontal(|ui| {
                ui.set_height(44.0);
                ui::row_label(ui, "Pause while held", LABEL_W);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui::keycap(ui, &ck.suspend, rebind == Some(susp), accent).clicked() {
                        arm = Some(susp);
                    }
                });
            });
            if ck.jitter {
                ui::hairline(ui);
                let mut v = ck.jitter_strength as f32;
                ui::slider_row(ui, "Jitter strength", LABEL_W, &mut v, 1.0..=10.0, 0, "", accent);
                ck.jitter_strength = v.round() as i32;
            }
        });

        ui::card(ui, Vec2::new(16.0, 6.0), |ui| {
            ui.columns(2, |c| {
                for col in c.iter_mut() {
                    col.spacing_mut().item_spacing.y = 0.0;
                }
                let before = ck.humanize;
                ui::checkbox(&mut c[0], &mut ck.humanize, "Humanize", "", accent)
                    .on_hover_text("Speed drifts inside the range and comes in short bursts, like a real hand");
                if before && !ck.humanize {
                    ck.humanize = true; // stays on until confirmed in the dialog
                    warn = true;
                }
                ui::checkbox(&mut c[1], &mut ck.avoid_gui, "Pause in menus", "", accent)
                    .on_hover_text("Stops while an inventory, chest or menu is open");
                ui::checkbox(&mut c[0], &mut ck.jitter, "Jitter", "", accent).on_hover_text("A small aim shake while clicking");
                ui::checkbox(&mut c[1], &mut ck.only_ingame, "Only in Minecraft", "", accent)
                    .on_hover_text("Only clicks while Minecraft is the active window");
                ui::checkbox(&mut c[0], &mut ck.afk, "AFK", "", accent).on_hover_text("Clicks on its own while on, nothing to hold");
                ui::checkbox(&mut c[1], &mut ck.double_click, "Double click", "", accent)
                    .on_hover_text("Each press registers as two clicks");
                if !is_left {
                    ui::checkbox(&mut c[0], &mut ck.priming, "Priming", "", accent)
                        .on_hover_text(
                            "Hold right click and double-click left to turn the right clicker on or \
                             off. The toggle key still works too. Blockhitting by hand (holding right \
                             while clicking left) can set it off.",
                        );
                }
            });
        });

        if warn {
            self.humanize_warn = Some(is_left);
        }
        if let Some(t) = arm {
            self.arm(&ctx, t);
        }
    }

    /// the scroll wheel clicker: notches become clicks, paid out at up to a max speed
    fn wheel_page(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        // bedrock 1.26 reads the wheel through GameInput, which nothing outside the game can hold
        // back, so there the hotbar turns along with the clicks
        let bedrock = self.engine.signals.mc_label.lock().is_ok_and(|l| l.lines().nth(1).is_some_and(|d| d.starts_with("Bedrock")));
        let w = &mut self.wheel;

        ui::card(ui, Vec2::new(20.0, 14.0), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new("Scroll to click").font(ui::title_sb(15.0)).color(TEXT));
            wrapped(
                ui,
                "Every notch of your scroll wheel becomes a click.",
                12.0,
                SUB,
            );
            if bedrock {
                wrapped(ui, "Bedrock still sees the wheel, so the hotbar turns too.", 12.0, ui::alpha(accent, 0.85));
            }
            ui.add_space(6.0);
            ui::slider_row(ui, "Max speed", LABEL_W, &mut w.max_cps, 5.0..=60.0, 0, "cps", accent);
            ui::slider_row(ui, "Notches per click", LABEL_W, &mut w.per_click, 0.25..=4.0, 2, "", accent);
            if w.per_click < 1.0 {
                sub(ui, &format!("One notch is {} clicks", (1.0 / w.per_click.max(0.25)).round() as i32));
            } else if w.per_click > 1.0 {
                sub(ui, &format!("A click every {:.2} notches", w.per_click));
            }
        });

        ui::card(ui, Vec2::new(20.0, 2.0), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let kinds = [engine::WheelClick::Attack, engine::WheelClick::Use, engine::WheelClick::ByDirection];
            ui.horizontal(|ui| {
                ui.set_height(48.0);
                ui::row_label(ui, "Click", LABEL_W);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut sel = kinds.iter().position(|k| *k == w.click).unwrap_or(0);
                    if ui::segmented(ui, "wheel_click", &["Attack", "Use", "By direction"], &mut sel) {
                        w.click = kinds[sel];
                    }
                });
            });
            if w.click == engine::WheelClick::ByDirection {
                ui::hairline(ui);
                ui.horizontal(|ui| {
                    ui.set_height(48.0);
                    ui::row_label(ui, "Scrolling down", LABEL_W);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut sel = usize::from(!w.down_attacks);
                        if ui::segmented(ui, "wheel_down", &["Attacks", "Uses"], &mut sel) {
                            w.down_attacks = sel == 0;
                        }
                        sub(ui, "and up does the other");
                    });
                });
            }
            ui::hairline(ui);
            let dirs = [engine::WheelDir::Both, engine::WheelDir::Down, engine::WheelDir::Up];
            ui.horizontal(|ui| {
                ui.set_height(48.0);
                ui::row_label(ui, "Direction", LABEL_W);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut sel = dirs.iter().position(|d| *d == w.direction).unwrap_or(0);
                    if ui::segmented(ui, "wheel_dir", &["Both ways", "Down only", "Up only"], &mut sel) {
                        w.direction = dirs[sel];
                    }
                });
            });
        });

        ui::card(ui, Vec2::new(16.0, 6.0), |ui| {
            ui.columns(2, |c| {
                for col in c.iter_mut() {
                    col.spacing_mut().item_spacing.y = 0.0;
                }
                ui::checkbox(&mut c[0], &mut w.only_ingame, "Only in Minecraft", "", accent)
                    .on_hover_text("Only clicks while Minecraft is the active window");
                ui::checkbox(&mut c[1], &mut w.avoid_gui, "Pause in menus", "", accent)
                    .on_hover_text("The wheel is the game's again while an inventory, chest or menu is open");
                ui::checkbox(&mut c[0], &mut w.disabler, "Block the wheel when off", "", accent).on_hover_text(
                    "While the scroll clicker runs, the wheel never reaches the game, so it can't change your hotbar slot. \
                     This keeps it away from the game even while the clicker is off: a wheel disabler",
                );
            });
        });
    }

    // ---------------------------------------------------------------------------------- macros

    pub(crate) fn macros_screen(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        let avail = ui.available_size();
        let mut new_macro = false;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.allocate_ui_with_layout(Vec2::new(184.0, avail.y), Layout::top_down(Align::Min), |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (group, title) in [(Group::Combat, "Combat"), (Group::Movement, "Movement"), (Group::Custom, "Yours")] {
                        ui::group_header(ui, title);
                        if group == Group::Combat {
                            let sel = self.macro_sel == MacroSel::BlockHit;
                            if ui::list_row(ui, "Blockhit", self.blockhit.enabled, sel, bound(&self.blockhit.hotkey), accent).clicked() {
                                self.macro_sel = MacroSel::BlockHit;
                            }
                        }
                        if group == Group::Movement {
                            let sel = self.macro_sel == MacroSel::SnapTap;
                            if ui::list_row(ui, "SnapTap", self.snaptap.enabled, sel, bound(&self.snaptap.hotkey), accent).clicked() {
                                self.macro_sel = MacroSel::SnapTap;
                            }
                        }
                        for i in 0..self.macros.len() {
                            if self.macros[i].group != group {
                                continue;
                            }
                            let m = &self.macros[i];
                            let sel = self.macro_sel == MacroSel::Preset(i);
                            if ui::list_row(ui, &m.name, m.enabled, sel, bound(&m.key), accent).clicked() {
                                self.macro_sel = MacroSel::Preset(i);
                            }
                        }
                        if group == Group::Custom && new_row(ui) {
                            new_macro = true;
                        }
                        ui.add_space(6.0);
                    }
                });
            });
            let w = ui.available_width();
            ui.allocate_ui_with_layout(Vec2::new(w, avail.y), Layout::top_down(Align::Min), |ui| {
                egui::Frame::default()
                    .fill(CARD)
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin { left: 22, right: 18, top: 20, bottom: 14 })
                    .show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        egui::ScrollArea::vertical()
                            .auto_shrink(false)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width() - 6.0);
                                match self.macro_sel {
                                    MacroSel::BlockHit => self.blockhit_detail(ui),
                                    MacroSel::SnapTap => self.snaptap_detail(ui),
                                    MacroSel::Preset(i)
                                        if self.macros.get(i).is_some_and(|m| m.group == Group::Custom) =>
                                    {
                                        self.custom_detail(ui, i)
                                    }
                                    MacroSel::Preset(i) => self.preset_detail(ui, i),
                                }
                            });
                    });
            });
        });
        if new_macro {
            let m = macros::new_custom(&self.macros);
            self.macros.push(m);
            self.macro_sel = MacroSel::Preset(self.macros.len() - 1);
            self.macro_script_draft = None;
            self.macro_script_err = None;
        }
    }

    fn blockhit_detail(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        let ctx = ui.ctx().clone();
        let listening = self.rebind == Some(RebindTarget::BlockHit);
        let b = &mut self.blockhit;
        let arm = detail_header(
            ui,
            "Blockhit",
            "Taps right click after each hit so your sword blocks between attacks.",
            &b.hotkey,
            listening,
            &mut b.enabled,
            accent,
        );
        ui.add_space(14.0);
        egui::Frame::default()
            .fill(PANEL)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(14, 2))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui::range_row(ui, "Delay after hit", 104.0, &mut b.min_delay, &mut b.max_delay, 0.0..=200.0, 0, "ms", accent);
                ui::hairline(ui);
                ui::range_row(ui, "Block length", 104.0, &mut b.min_hold, &mut b.max_hold, 10.0..=400.0, 0, "ms", accent);
                ui::hairline(ui);
                ui::slider_row(ui, "Chance per hit", 104.0, &mut b.chance, 0.0..=100.0, 0, "%", accent);
            });
        ui.add_space(6.0);
        ui::checkbox(ui, &mut b.only_ingame, "Only in Minecraft", "", accent);
        if arm {
            self.arm(&ctx, RebindTarget::BlockHit);
        }
    }

    fn snaptap_detail(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        let ctx = ui.ctx().clone();
        let listening = self.rebind == Some(RebindTarget::SnapTap);
        let t = &mut self.snaptap;
        let arm = detail_header(
            ui,
            "SnapTap",
            "Hold two opposite movement keys and the one you pressed last wins. Let go of it and the other one takes over again.",
            &t.hotkey,
            listening,
            &mut t.enabled,
            accent,
        );
        ui.add_space(14.0);
        egui::Frame::default()
            .fill(PANEL)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(14, 2))
            .show(ui, |ui| {
                let keys = [engine::SnapKeys::Both, engine::SnapKeys::ForwardBack, engine::SnapKeys::LeftRight];
                ui.horizontal(|ui| {
                    ui.set_height(48.0);
                    ui::row_label(ui, "Keys", 104.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let mut sel = keys.iter().position(|k| *k == t.keys).unwrap_or(0);
                        if ui::segmented(ui, "snap_keys", &["Both pairs", "Forward & back", "Left & right"], &mut sel) {
                            t.keys = keys[sel];
                        }
                    });
                });
            });
        ui.add_space(6.0);
        ui::checkbox(ui, &mut t.avoid_gui, "Pause in menus", "", accent)
            .on_hover_text("Chat, inventories and menus get your keys exactly as you press them");
        ui.add_space(4.0);
        sub(ui, "Only in Minecraft. It uses the movement keys from the running game's controls, or W A S D.");
        if arm {
            self.arm(&ctx, RebindTarget::SnapTap);
        }
    }

    fn preset_detail(&mut self, ui: &mut Ui, i: usize) {
        let accent = self.accent;
        let ctx = ui.ctx().clone();
        let rebind = self.rebind;
        let hotbar = self.hotbar.clone();
        let note = self.hotbar_note.clone();
        let mut arm: Option<RebindTarget> = None;
        let mut copy = false;
        let Some(m) = self.macros.get_mut(i) else { return };

        if detail_header(ui, &m.name, &m.desc, &m.key, rebind == Some(RebindTarget::Macro(i)), &mut m.enabled, accent) {
            arm = Some(RebindTarget::Macro(i));
        }
        ui.add_space(16.0);

        // the slots this macro uses are lit and named
        let used: Vec<Option<String>> = (1..=9u8)
            .map(|s| m.roles.iter().find(|r| r.slot == s).map(|r| r.name.clone()))
            .collect();
        let strip = hotbar_strip(ui, &hotbar, &used, rebind, note.as_deref(), None, accent);
        arm = arm.or(strip.arm);
        ui.add_space(14.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Steps").font(ui::body(13.0)).color(LABEL));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                copy = ui::text_btn(ui, "Copy to my macros").clicked();
            });
        });
        ui.add_space(2.0);
        egui::Frame::default()
            .fill(PANEL)
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(12, 2))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let n = m.steps.len();
                for si in 0..n {
                    let left = matches!(m.steps[si], Step::Attack { .. });
                    ui.horizontal(|ui| {
                        ui.set_height(42.0);
                        ui.spacing_mut().item_spacing.x = 10.0;
                        ui.label(RichText::new(format!("{}", si + 1)).font(ui::mono(10.5)).color(MUTED));
                        match &mut m.steps[si] {
                            Step::Slot { role, label } => {
                                ui.label(RichText::new(label.as_str()).font(ui::body(13.0)).color(TEXT));
                                let role = *role;
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if let Some(r) = m.roles.get_mut(role) {
                                        let mut v = r.slot as f32;
                                        if ui::num_box(ui, &mut v, 1.0..=9.0, 0, 40.0, accent).changed() {
                                            r.slot = v.round().clamp(1.0, 9.0) as u8;
                                        }
                                        sub(ui, "slot");
                                    }
                                });
                            }
                            Step::Attack { label } | Step::Use { label } => {
                                ui.label(RichText::new(label.as_str()).font(ui::body(13.0)).color(TEXT));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    sub(ui, if left { "left click" } else { "right click" });
                                });
                            }
                            Step::Wait { label, min, max } => {
                                // fixed label width so every wait's slider starts at the same x.
                                // two ends: the wait is picked between them each run
                                ui::row_label(ui, label, 150.0);
                                ui::range_controls(ui, label, min, max, 0.0..=500.0, 0, "ms", accent);
                            }
                            Step::Spam { label, count, min, max } => {
                                // count, then the gap between hits: "20 x 40-50 ms"
                                let lw = ui::text_width(ui, label, ui::body(13.0)) + 4.0;
                                ui::row_label(ui, label, lw);
                                let mut c = *count as f32;
                                if ui::num_box(ui, &mut c, 1.0..=macros::MAX_SPAM as f32, 0, 38.0, accent)
                                    .on_hover_text("How many hits")
                                    .changed()
                                {
                                    *count = c.round().clamp(1.0, macros::MAX_SPAM as f32) as u32;
                                }
                                sub(ui, "×");
                                ui::range_controls(ui, label, min, max, 20.0..=macros::MAX_SPAM_GAP, 0, "ms", accent);
                            }
                            // custom-macro steps; presets never hold them
                            Step::Hotbar { .. } | Step::Key { .. } => {}
                        }
                    });
                    if si + 1 < n {
                        ui::hairline(ui);
                    }
                }
            });
        ui.add_space(6.0);
        ui::checkbox(ui, &mut m.only_ingame, "Only in Minecraft", "", accent);

        if let Some(edition) = strip.import {
            self.import_hotbar(edition);
        }
        if copy {
            let c = macros::copy_of(&self.macros[i], &self.macros);
            self.macros.push(c);
            self.macro_sel = MacroSel::Preset(self.macros.len() - 1);
            self.macro_script_draft = None;
            self.macro_script_err = None;
        }
        if let Some(t) = arm {
            self.arm(&ctx, t);
        }
    }

    /// a macro of the user's own: named here, built as a list of steps or written as a script. both
    /// views edit the same steps.
    fn custom_detail(&mut self, ui: &mut Ui, i: usize) {
        let accent = self.accent;
        let ctx = ui.ctx().clone();
        let rebind = self.rebind;
        let hotbar = self.hotbar.clone();
        let note = self.hotbar_note.clone();
        let mut arm: Option<RebindTarget> = None;
        let mut delete = false;
        let mut edited = false; // a visual change: the script gets rewritten from the steps
        let mut view = usize::from(self.macro_script_view);
        // a script that doesn't parse yet is kept here until it does, so typing isn't lost
        let mut draft = self.macro_script_draft.take().filter(|(di, _)| *di == i).map(|(_, t)| t);
        let mut err = self.macro_script_err.take().filter(|_| draft.is_some());
        let Some(m) = self.macros.get_mut(i) else { return };

        ui.horizontal(|ui| {
            ui.set_height(32.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui::toggle(ui, &mut m.enabled, accent);
                if ui::keycap(ui, &m.key, rebind == Some(RebindTarget::Macro(i)), accent).clicked() {
                    arm = Some(RebindTarget::Macro(i));
                }
                ui.add_space(8.0);
                let w = ui.available_width();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui::text_field(ui, &mut m.name, "Name", w, ui::title_sb(16.0), accent);
                });
            });
        });
        ui.add_space(14.0);

        // a slot lights when a step switches to it; its name is whatever the user called it
        let used: Vec<Option<String>> = (1..=9u8)
            .map(|s| {
                m.steps
                    .iter()
                    .any(|st| matches!(st, Step::Hotbar { slot } if *slot == s))
                    .then(|| macros::slot_name(m, s).unwrap_or("").to_string())
            })
            .collect();
        let strip = hotbar_strip(ui, &hotbar, &used, rebind, note.as_deref(), Some(&mut self.slot_edit), accent);
        arm = arm.or(strip.arm);
        if let Some((slot, name)) = &strip.rename {
            macros::set_slot_name(m, *slot, name);
        }
        ui.add_space(14.0);

        ui.horizontal(|ui| {
            ui.set_height(34.0);
            ui::segmented(ui, "macro_view", &["Visual", "Script"], &mut view);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                // two clicks to delete: the first arms it for a few seconds
                let did = egui::Id::new(("delete_macro", m.id.as_str()));
                let now = ui.input(|inp| inp.time);
                let armed = ui.data(|d| d.get_temp::<f64>(did)).is_some_and(|t| now - t < 4.0);
                if armed {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
                }
                if ui::text_btn(ui, if armed { "Click again to delete" } else { "Delete" }).clicked() {
                    if armed {
                        delete = true;
                        ui.data_mut(|d| d.remove::<f64>(did));
                    } else {
                        ui.data_mut(|d| d.insert_temp(did, now));
                    }
                }
            });
        });
        ui.add_space(8.0);

        if view == 0 {
            let mut action: Option<(usize, i32)> = None; // -1 up, 1 down, 0 remove
            egui::Frame::default()
                .fill(PANEL)
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(12, 2))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let n = m.steps.len();
                    if n == 0 {
                        ui.horizontal(|ui| {
                            ui.set_height(42.0);
                            sub(ui, "No steps yet");
                        });
                    }
                    for si in 0..n {
                        ui.horizontal(|ui| {
                            ui.set_height(42.0);
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(RichText::new(format!("{}", si + 1)).font(ui::mono(10.5)).color(MUTED));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                if ui::mini_icon(ui, ic::TRASH, "Remove", true, true).clicked() {
                                    action = Some((si, 0));
                                }
                                if ui::mini_icon(ui, ic::DOWN, "Move down", si + 1 < n, false).clicked() {
                                    action = Some((si, 1));
                                }
                                if ui::mini_icon(ui, ic::UP, "Move up", si > 0, false).clicked() {
                                    action = Some((si, -1));
                                }
                                ui.add_space(10.0);
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    let body = |ui: &mut Ui, s: &str| {
                                        ui.label(RichText::new(s).font(ui::body(13.0)).color(TEXT));
                                    };
                                    match &mut m.steps[si] {
                                        Step::Hotbar { slot } => {
                                            body(ui, "Switch to slot");
                                            let mut v = *slot as f32;
                                            if ui::num_box(ui, &mut v, 1.0..=9.0, 0, 40.0, accent).changed() {
                                                *slot = v.round().clamp(1.0, 9.0) as u8;
                                                edited = true;
                                            }
                                            // the key only needs showing when it isn't the slot's own number
                                            let key = &hotbar[(*slot).clamp(1, 9) as usize - 1];
                                            if *key != slot.to_string() {
                                                ui.label(RichText::new(format!("key {key}")).font(ui::mono(11.0)).color(SUB));
                                            }
                                        }
                                        Step::Attack { .. } => {
                                            body(ui, "Attack");
                                            sub(ui, "left click");
                                        }
                                        Step::Use { .. } => {
                                            body(ui, "Use");
                                            sub(ui, "right click");
                                        }
                                        Step::Wait { min, max, .. } => {
                                            ui::row_label(ui, "Wait", 46.0);
                                            if ui::range_controls(ui, "wait", min, max, 0.0..=macros::MAX_WAIT, 0, "ms", accent) {
                                                edited = true;
                                            }
                                        }
                                        Step::Spam { count, min, max, .. } => {
                                            ui::row_label(ui, "Spam", 38.0);
                                            let mut c = *count as f32;
                                            if ui::num_box(ui, &mut c, 1.0..=macros::MAX_SPAM as f32, 0, 38.0, accent)
                                                .on_hover_text("How many hits")
                                                .changed()
                                            {
                                                *count = c.round().clamp(1.0, macros::MAX_SPAM as f32) as u32;
                                                edited = true;
                                            }
                                            sub(ui, "×");
                                            if ui::range_controls(ui, "spam", min, max, 20.0..=macros::MAX_SPAM_GAP, 0, "ms", accent) {
                                                edited = true;
                                            }
                                        }
                                        Step::Key { key } => {
                                            body(ui, "Press");
                                            let target = RebindTarget::MacroStep(i, si);
                                            if ui::keycap(ui, key, rebind == Some(target), accent).clicked() {
                                                arm = Some(target);
                                            }
                                        }
                                        Step::Slot { .. } => {}
                                    }
                                });
                            });
                        });
                        if si + 1 < n {
                            ui::hairline(ui);
                        }
                    }
                });
            if let Some((si, op)) = action {
                match op {
                    0 => {
                        m.steps.remove(si);
                    }
                    -1 if si > 0 => m.steps.swap(si, si - 1),
                    1 if si + 1 < m.steps.len() => m.steps.swap(si, si + 1),
                    _ => {}
                }
                edited = true;
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                let full = m.steps.len() >= 64;
                for (name, step) in [
                    ("+ Slot", Step::Hotbar { slot: 1 }),
                    ("+ Attack", Step::attack()),
                    ("+ Use", Step::use_item()),
                    ("+ Wait", Step::wait_range(60.0, 70.0)),
                    ("+ Spam", Step::spam(10, 40.0, 60.0)),
                    ("+ Key", Step::Key { key: "F".into() }),
                ] {
                    if ui::button(ui, name, false, LABEL).clicked() && !full {
                        let is_key = matches!(step, Step::Key { .. });
                        m.steps.push(step);
                        edited = true;
                        if is_key {
                            // straight into listening, so the next key pressed becomes the step
                            arm = Some(RebindTarget::MacroStep(i, m.steps.len() - 1));
                        }
                    }
                }
            });
        } else {
            let mut text = draft.clone().unwrap_or_else(|| m.script.clone());
            let rows = text.lines().count().max(8);
            if ui::code_editor(ui, &mut text, rows, accent).changed() {
                match macros::parse_script(&text) {
                    Ok(steps) => {
                        m.steps = steps;
                        m.script = text;
                        draft = None;
                        err = None;
                    }
                    Err(e) => {
                        draft = Some(text);
                        err = Some(e);
                    }
                }
            }
            ui.add_space(4.0);
            match &err {
                Some(e) => {
                    ui.label(RichText::new(e).font(ui::body(12.0)).color(AMBER));
                }
                None => {
                    ui.label(
                        RichText::new("slot 1-9   attack   use   wait <ms|lo-hi>   spam <n> <ms|lo-hi>   key <name>   # comment")
                            .font(ui::mono(10.5))
                            .color(SUB),
                    );
                    sub(ui, "Steps with no wait between them go out together, in the same game tick. A wait counts from the press before it; 60-70 lands in the next tick.");
                }
            }
        }
        ui.add_space(6.0);
        ui::checkbox(ui, &mut m.only_ingame, "Only in Minecraft", "", accent);

        if edited {
            m.script = macros::to_script(&m.steps);
            draft = None;
            err = None;
        }
        self.macro_script_draft = draft.map(|t| (i, t));
        self.macro_script_err = err;
        self.macro_script_view = view == 1;
        if let Some(edition) = strip.import {
            self.import_hotbar(edition);
        }
        if delete {
            self.macros.remove(i);
            self.macro_sel = MacroSel::BlockHit;
            self.macro_script_draft = None;
            self.macro_script_err = None;
            if matches!(self.rebind, Some(RebindTarget::Macro(_) | RebindTarget::MacroStep(..))) {
                self.rebind = None;
            }
            return;
        }
        if let Some(t) = arm {
            self.arm(&ctx, t);
        }
    }

    /// read the hotbar keys the game saved. every launcher keeps its own options.txt, so the newest
    /// one with hotbar keys in it wins; with none found, the file is asked for.
    fn import_hotbar(&mut self, edition: macros::Edition) {
        let java = edition == macros::Edition::Java;
        // the game that's running wins: that's the one the keys are for
        let running = java
            .then(os::running_java)
            .flatten()
            .map(|j| {
                let name = j.version.clone().unwrap_or_else(|| {
                    // an instance folder is named for the instance; ".minecraft" is just where it lives
                    let mut parts = j.game_dir.iter().rev().map(|p| p.to_string_lossy().to_string());
                    let last = parts.next().unwrap_or_default();
                    if last.eq_ignore_ascii_case(".minecraft") || last.eq_ignore_ascii_case("minecraft") {
                        parts.next().unwrap_or(last)
                    } else {
                        last
                    }
                });
                (j.game_dir.join("options.txt"), format!("the running game ({name})"))
            })
            .filter(|(p, _)| macros::hotbar_from_options(p).is_some());
        let found = running.into_iter().chain(macros::options_candidates(edition));
        let (path, source) = match found.into_iter().next() {
            Some((p, label)) => (p, label),
            None => {
                let picked = rfd::FileDialog::new()
                    .add_filter("Minecraft options", &["txt"])
                    .set_title(if java { "Find your Minecraft options.txt" } else { "Find Bedrock's options.txt" })
                    .pick_file();
                let Some(p) = picked else { return };
                (p, String::new())
            }
        };
        let keys = if java { macros::hotbar_from_options(&path) } else { macros::hotbar_from_bedrock(&path) };
        match keys {
            Some(keys) => {
                let mut got = 0;
                for (slot, k) in self.hotbar.iter_mut().zip(keys) {
                    if let Some(k) = k {
                        *slot = k;
                        got += 1;
                    }
                }
                let from = if source.is_empty() { String::new() } else { format!(" from {source}") };
                self.hotbar_note = Some(if got == 9 {
                    format!("Imported all nine hotbar keys{from}")
                } else {
                    format!("Imported {got} of 9 keys{from}; set the rest by clicking them")
                });
            }
            None => {
                self.hotbar_note = Some(if java {
                    "No Java hotbar keys in that file".into()
                } else {
                    "No Bedrock hotbar keys in that file".into()
                })
            }
        }
    }

    // -------------------------------------------------------------------------------- settings

    /// two columns whose last cards stretch to the bottom, so the page fills the window at any
    /// size without scrolling
    pub(crate) fn settings_screen(&mut self, ui: &mut Ui) {
        ui.columns(2, |c| {
            let (l, r) = c.split_at_mut(1);
            let (left, right) = (&mut l[0], &mut r[0]);
            left.spacing_mut().item_spacing.y = 12.0;
            right.spacing_mut().item_spacing.y = 12.0;
            self.look_card(left);
            self.sounds_card(left);
            self.window_card(right);
            self.keys_card(right);
            self.about_card(right);
        });
    }

    fn look_card(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        ui::card(ui, Vec2::new(20.0, 16.0), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui::card_title(ui, "Look");
            ui.horizontal(|ui| {
                ui.set_height(30.0);
                ui.label(RichText::new("Accent").font(ui::body(13.0)).color(LABEL));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;
                    let swatches = [
                        ("Chalk", Color32::from_rgb(0xec, 0xee, 0xe6)),
                        ("Coral", Color32::from_rgb(0xff, 0x8a, 0x6b)),
                        ("Violet", Color32::from_rgb(0xb9, 0xa4, 0xff)),
                        ("Amber", AMBER),
                        ("Cyan", Color32::from_rgb(0x5f, 0xd4, 0xe8)),
                        ("Lime", LIME),
                    ];
                    for (name, c) in swatches {
                        let (r, resp) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                        let hov = ui.ctx().animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.14);
                        let p = ui.painter();
                        if self.accent == c {
                            p.circle_stroke(r.center(), 11.5, Stroke::new(1.5_f32, c));
                            p.circle_filled(r.center(), 7.5, c);
                        } else {
                            p.circle_filled(r.center(), 9.0 + hov, c);
                        }
                        if resp.on_hover_text(name).clicked() {
                            self.accent = c;
                        }
                    }
                });
            });
            ui.label(RichText::new("Background").font(ui::body(13.0)).color(LABEL));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (kind, name) in [
                    (BgKind::None, "None"),
                    (BgKind::Grid, "Grid"),
                    (BgKind::Dots, "Dots"),
                    (BgKind::Image, "Image"),
                ] {
                    if ui::chip(ui, name, self.background.kind == kind, accent).clicked() {
                        self.background.kind = kind;
                    }
                }
            });
            if self.background.kind == BgKind::Image {
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 74.0 - 8.0;
                    let edit = ui::text_field(ui, &mut self.bg_input, "Paste an image path", w, ui::body(12.5), accent);
                    let commit = edit.lost_focus() || (edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if commit {
                        let t = self.bg_input.trim().trim_matches('"');
                        if !t.is_empty() {
                            self.background.path = Some(std::path::PathBuf::from(t));
                            self.bg_failed = None;
                        }
                    }
                    if ui::button(ui, "Browse", false, TEXT).clicked() {
                        if let Some(p) = rfd::FileDialog::new()
                            .add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp"])
                            .set_title("Choose a background")
                            .pick_file()
                        {
                            self.bg_input = p.display().to_string();
                            self.background.path = Some(p);
                            self.bg_failed = None;
                        }
                    }
                });
                if let Some(note) = &self.bg_note {
                    ui.label(RichText::new(note).font(ui::body(12.0)).color(AMBER));
                }
            }
            if self.background.kind == BgKind::Image {
                ui::slider_row(ui, "Dim", 44.0, &mut self.background.dim, 0.0..=95.0, 0, "%", accent);
            }
        });
    }

    fn sounds_card(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        ui::card_fill(ui, Vec2::new(20.0, 16.0), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui::card_title(ui, "Sounds");
            ui::checkbox(ui, &mut self.sounds_on, "Click sounds", "", accent);
            ui::slider_row(ui, "Volume", 56.0, &mut self.volume, 0.0..=100.0, 0, "%", accent);
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui::chip(ui, "Default", self.pack == Pack::Default, accent).clicked() {
                    self.pack = Pack::Default;
                }
                if ui::chip(ui, "Custom .wav", self.pack == Pack::Custom, accent).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("WAV audio", &["wav"])
                        .set_title("Choose click sound")
                        .pick_file()
                    {
                        if let Ok(bytes) = std::fs::read(&path) {
                            if audio::validate_wav(&bytes).is_ok() {
                                if let Some(a) = &self.audio {
                                    a.set_custom(bytes);
                                }
                                self.custom_wav = Some(path);
                                self.pack = Pack::Custom;
                                self.last_pack = Pack::Custom;
                            }
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui::button(ui, "Play", false, TEXT).clicked() {
                        if let Some(a) = &self.audio {
                            a.preview(self.volume / 100.0, self.pitch_var, self.separate);
                        }
                    }
                });
            });
            if self.pack == Pack::Custom {
                if let Some(name) = self.custom_wav.as_ref().and_then(|p| p.file_name()) {
                    sub(ui, &name.to_string_lossy());
                }
            }
            ui.add_space(2.0);
            ui.columns(2, |c| {
                ui::checkbox(&mut c[0], &mut self.pitch_var, "Pitch variance", "", accent)
                    .on_hover_text("Each click a little higher or lower than the last, like a real mouse");
                ui::checkbox(&mut c[1], &mut self.separate, "Press and release", "", accent)
                    .on_hover_text("A second, lighter sound when the button comes back up");
            });
            ui.add_space(6.0);
            ui::hairline(ui);
            ui.add_space(6.0);
            self.keyboard_sounds(ui);
        });
    }

    /// citron java's keyboard sounds: a mechanical keyboard on every key pressed in the game
    fn keyboard_sounds(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        let k = &mut self.key_sounds;
        let board_w = 104.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let w = ui.available_width() - board_w - 8.0;
            ui.allocate_ui(Vec2::new(w, 36.0), |ui| {
                ui::checkbox(ui, &mut k.enabled, "Keyboard sounds", "", accent).on_hover_text(
                    "A good mechanical keyboard on every key you press in Minecraft. Only you hear it; your keys stay as they are",
                );
            });
            let mut board = k.board.min(audio::BOARDS.len() - 1);
            if ui::dropdown(ui, "key_board", &audio::BOARDS, &mut board, board_w, accent) {
                k.board = board;
                if let Some(a) = &self.audio {
                    a.preview_board(board, k.volume / 100.0, k.release);
                }
            }
        });
        ui::slider_row(ui, "Volume", 56.0, &mut k.volume, 0.0..=200.0, 0, "%", accent);
        ui.columns(2, |c| {
            ui::checkbox(&mut c[0], &mut k.release, "Release sound", "", accent)
                .on_hover_text("A key coming back up makes its own, lighter sound");
            ui::checkbox(&mut c[1], &mut k.menus, "In menus", "", accent)
                .on_hover_text("Keys pressed with chat, an inventory or a menu open sound too");
        });
    }

    fn window_card(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        ui::card(ui, Vec2::new(20.0, 14.0), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui::card_title(ui, "Window");
            ui.add_space(4.0);
            toggle_row(ui, "Start with Windows", "Opens quietly in the background", &mut self.start_system, accent);
            ui::hairline(ui);
            toggle_row(ui, "Close to tray", "The X hides Citron instead of quitting", &mut self.tray, accent);
            ui::hairline(ui);
            toggle_row(ui, "Hide from capture", "Invisible to recordings and screen share", &mut self.screen_hide, accent);
        });
    }

    fn keys_card(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        let ctx = ui.ctx().clone();
        let rebind = self.rebind;
        let mut arm = None;
        ui::card(ui, Vec2::new(20.0, 14.0), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui::card_title(ui, "Keys");
            ui.add_space(4.0);
            control_row(ui, "Panic", "Stops everything and quits", |ui| {
                if ui::keycap(ui, &self.panic_key, rebind == Some(RebindTarget::Panic), accent).clicked() {
                    arm = Some(RebindTarget::Panic);
                }
            });
            ui::hairline(ui);
            control_row(ui, "Hide from taskbar", "Press again to bring it back", |ui| {
                if ui::keycap(ui, &self.taskbar_key, rebind == Some(RebindTarget::Taskbar), accent).clicked() {
                    arm = Some(RebindTarget::Taskbar);
                }
            });
        });
        if let Some(t) = arm {
            self.arm(&ctx, t);
        }
    }

    fn about_card(&mut self, ui: &mut Ui) {
        let accent = self.accent;
        ui::card_fill(ui, Vec2::new(20.0, 14.0), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui::card_title(ui, "About");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(env!("CARGO_PKG_VERSION")).font(ui::mono(11.5)).color(SUB));
                });
            });
            ui.add_space(4.0);
            // a ready update takes the place of the switch, so the card never grows past its
            // neighbour; the switch is back after the restart
            if let Some(v) = self.update_ready.clone() {
                let mut restart = false;
                ui.horizontal(|ui| {
                    ui.set_height(40.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(8.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.0, AMBER);
                    ui.label(RichText::new(format!("{v} is ready")).font(ui::body(13.0)).color(TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        restart = ui::button(ui, "Restart to update", true, AMBER).clicked();
                    });
                });
                if restart {
                    self.restart_into_update(ui.ctx());
                }
            } else {
                toggle_row(ui, "Update automatically", "Downloads in the background", &mut self.autoupdate, accent);
            }
            ui.add_space(6.0);
            ui::hairline(ui);
            ui.add_space(6.0);
            self.about_links(ui);
        });
    }

    /// start the staged exe and close this one. the new process waits for our lock to go.
    fn restart_into_update(&mut self, ctx: &egui::Context) {
        if let Ok(exe) = std::env::current_exe() {
            match std::process::Command::new(&exe).arg("--relaunch").spawn() {
                Ok(_) => {
                    log_event("exit: restarting into the staged update");
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(e) => log_event(&format!("restart failed: {e}")),
            }
        }
    }

    /// where to find citron and how to support it, one per row with the brand's own icon
    fn about_links(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (art, name, detail, url) in [
            (ui::Art::Github, "GitHub", "center2055/CitronClicker", "https://github.com/center2055/CitronClicker"),
            (ui::Art::Discord, "Discord", "Join the community", "https://discord.gg/f7JTg86r8A"),
            (ui::Art::Kofi, "Ko-fi", "Buy me a coffee", "https://ko-fi.com/center2055"),
        ] {
            if ui::link_row(ui, art, name, detail, false, None).on_hover_text(url).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
        }
        let copied = self.btc_copied.is_some_and(|t| t.elapsed().as_secs_f32() < 1.5);
        let short = format!("{}…{}", &BTC_ADDR[..10], &BTC_ADDR[BTC_ADDR.len() - 6..]);
        let btc = ui::link_row(ui, ui::Art::Bitcoin, "Bitcoin", &short, true, Some(if copied { "Copied" } else { "Copy" }));
        if btc.on_hover_text(BTC_ADDR).clicked() {
            ui.ctx().copy_text(BTC_ADDR.to_string());
            self.btc_copied = Some(std::time::Instant::now());
        }
        if copied {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
    }

    // ------------------------------------------------------------------------- overlays, notes

    pub(crate) fn humanize_modal(&mut self, ctx: &egui::Context) {
        let Some(is_left) = self.humanize_warn else { return };
        let accent = self.accent;
        let (mut keep, mut disable) = (false, false);
        // egui::Modal keeps its content the top interactable layer, so a click on the dim area
        // can't bury the buttons
        let resp = egui::Modal::new(egui::Id::new("hz_modal"))
            .frame(
                egui::Frame::default()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0_f32, ui::alpha(TEXT, 0.08)))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(RichText::new("Turn off humanized timing?").font(ui::title_sb(16.0)).color(TEXT));
                wrapped(
                    ui,
                    "Perfectly even clicks hit harder, but they're also far easier to spot. Some \
                     servers' anticheat flags regular timing and bans the account. Keeping it on is \
                     strongly recommended.",
                    12.5,
                    SUB,
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    keep = ui::button(ui, "Keep it on", true, accent).clicked();
                    disable = ui::button(ui, "Turn it off", false, LABEL).clicked();
                });
            });
        if resp.should_close() {
            keep = true;
        }
        if disable {
            if is_left {
                self.left.humanize = false;
            } else {
                self.right.humanize = false;
            }
            self.humanize_warn = None;
        } else if keep {
            self.humanize_warn = None;
        }
    }
}
