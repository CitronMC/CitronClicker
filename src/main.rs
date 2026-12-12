#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use egui::{Color32, CornerRadius, Stroke, StrokeKind};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::sync::atomic::Ordering;

mod audio;
mod engine;
mod macros;
mod os;
mod screens;
mod tray;
mod ui;
mod update;

use engine::{ClickerSnap, EngineConfig, EngineHandle, MacroSnap, MacroStep, ToggleReq};
use ui::tok;

const BTC_ADDR: &str = "bc1q0gvnvrr0a64kpxylwgqkvlp5gt4c48jqxy9jy2";
const WIN_W: f32 = 720.0;
const WIN_H: f32 = 640.0;

mod ic {
    pub const MINUS: char = '\u{e11c}';
    pub const CLOSE: char = '\u{e1b2}';
    pub const POWER: char = '\u{e140}';
    pub const TRAY: char = '\u{e42c}';
    pub const PLUS: char = '\u{e13d}';
    pub const UP: char = '\u{e070}';
    pub const DOWN: char = '\u{e06d}';
    pub const TRASH: char = '\u{e18e}';
}

/// panics are invisible in a windows-subsystem build: there's no console, so a crash just makes the
/// window vanish with nothing to report. write them to a file next to the exe instead.
fn install_crash_log() {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let msg = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(no message)".into());
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let where_ = info
            .location()
            .map(|l| format!("{}:{}", l.file(), l.line()))
            .unwrap_or_else(|| "unknown".into());
        let text = format!(
            "\n=== citron v{} panic (unix {}) ===\nthread: {}\nmessage: {}\nat: {}\nbacktrace:\n{}\n",
            env!("CARGO_PKG_VERSION"),
            secs,
            std::thread::current().name().unwrap_or("unnamed"),
            msg,
            where_,
            std::backtrace::Backtrace::force_capture(),
        );
        append_log(&text);
        prev(info);
    }));
}

/// append a line to the log. also used for session markers: if a run logs a start with no matching
/// exit and no panic, it died in native code (gpu driver, overlay hook), which no rust hook can see.
fn append_log(text: &str) {
    for path in crash_log_paths() {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            if f.write_all(text.as_bytes()).is_ok() {
                return;
            }
        }
    }
}

fn log_event(what: &str) {
    if preview() {
        return;
    }
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    append_log(&format!("citron v{} [unix {}] {}\n", env!("CARGO_PKG_VERSION"), secs, what));
}

/// in order of reliability. appdata first: a downloads folder can be covered by controlled folder
/// access, which blocks the write silently, and that is exactly how you end up with no log at all.
fn crash_log_paths() -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let dir = std::path::PathBuf::from(local).join("Citron v2");
        let _ = std::fs::create_dir_all(&dir);
        v.push(dir.join("citron-crash.log"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            v.push(dir.join("citron-crash.log"));
        }
    }
    v.push(std::env::temp_dir().join("citron-crash.log"));
    v
}

#[cfg(test)]
mod bind_tests {
    use super::*;

    #[test]
    fn primary_clicks_cannot_drive_toggles_or_panic() {
        assert!(is_primary_click("Left Click"));
        assert!(is_primary_click(" right click "));
        assert!(!is_primary_click("Mouse 4"));
        assert!(!is_primary_click("Middle Click"));
        assert!(binds_action(RebindTarget::Panic));
        assert!(binds_action(RebindTarget::Taskbar));
        assert!(binds_action(RebindTarget::Macro(0)));
        assert!(binds_action(RebindTarget::MacroStep(0, 0)));
        assert!(binds_action(RebindTarget::Clicker { is_left: true, slot: BindSlot::Hotkey }));
        assert!(!binds_action(RebindTarget::Clicker { is_left: false, slot: BindSlot::Trigger }));
        assert!(!binds_action(RebindTarget::Clicker { is_left: true, slot: BindSlot::Suspend }));
    }
}

#[cfg(test)]
mod crash_log_tests {
    /// a diagnostic that silently fails to write is worse than none, so prove it lands on disk
    #[test]
    fn panic_is_written_to_a_log() {
        for p in super::crash_log_paths() {
            let _ = std::fs::remove_file(p);
        }
        super::install_crash_log();
        let _ = std::panic::catch_unwind(|| panic!("citron marker panic"));
        let found = super::crash_log_paths().iter().any(|p| {
            std::fs::read_to_string(p)
                .map(|s| s.contains("citron marker panic") && s.contains("main.rs:"))
                .unwrap_or(false)
        });
        assert!(found, "crash log was not written");
    }
}

/// `--preview`: a throwaway run for screenshots and testing. it ignores the single-instance lock
/// and never saves the config or logs, so it can't disturb a real session that's open at the same
/// time.
static PREVIEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn preview() -> bool {
    PREVIEW.load(Ordering::Relaxed)
}

fn main() -> eframe::Result {
    install_crash_log();
    PREVIEW.store(std::env::args().any(|a| a == "--preview"), Ordering::Relaxed);
    log_event("session start");
    if !preview() {
        // single instance only. if one's already running, focus it and bail. after "restart to
        // update" the old instance is still shutting down for a moment, so that launch waits for
        // the lock instead of giving up at once.
        let relaunch = std::env::args().any(|a| a == "--relaunch");
        let mut got = os::acquire_single_instance();
        for _ in 0..100 {
            if got || !relaunch {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            got = os::acquire_single_instance();
        }
        if !got {
            log_event("exit: another instance already running");
            os::focus_existing_window();
            return Ok(());
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([WIN_W, WIN_H])
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(true)
            .with_icon(Arc::new(load_icon())),
        // eframe always loads persisted geometry (persist_window only gates saving), so force
        // the size in window_builder: it runs last and overrides the restored geometry. it opens
        // at the default size and can grow from there with the grip, never shrink below it.
        persist_window: false,
        window_builder: Some(Box::new(|vb| {
            vb.with_inner_size([WIN_W, WIN_H]).with_min_inner_size([WIN_W, WIN_H])
        })),
        // the window is called Citron now, but the config stays where v2 kept it, so nobody's
        // settings vanish on the upgrade
        persistence_path: eframe::storage_dir("Citron v2").map(|d| d.join("app.ron")),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Citron",
        options,
        Box::new(|cc| {
            ui::setup_fonts(&cc.egui_ctx);
            ui::setup_style(&cc.egui_ctx);
            Ok(Box::new(CitronApp::new(cc)))
        }),
    );
    match &result {
        Ok(()) => log_event("exit: window closed normally"),
        Err(e) => log_event(&format!("exit: eframe error: {e}")),
    }
    result
}

fn load_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/citron_fruit.png"))
        .expect("logo")
        .to_rgba8();
    let (w, h) = (img.width(), img.height());
    let side = w.max(h);
    let mut canvas = image::RgbaImage::new(side, side);
    let (ox, oy) = ((side - w) / 2, (side - h) / 2);
    for (x, y, p) in img.enumerate_pixels() {
        canvas.put_pixel(ox + x, oy + y, image::Rgba([200, 241, 53, p[3]]));
    }
    egui::IconData {
        rgba: canvas.into_raw(),
        width: side,
        height: side,
    }
}

/// build the tray icon at exactly `px` square so the shell draws it 1:1 instead of rescaling
/// our full-size source. same lime silhouette as the window icon.
fn load_tray_icon(px: u32) -> (Vec<u8>, u32, u32) {
    let img = image::load_from_memory(include_bytes!("../assets/citron_fruit.png"))
        .expect("icon")
        .to_rgba8();
    let mut lime = image::RgbaImage::new(img.width(), img.height());
    for (x, y, p) in img.enumerate_pixels() {
        lime.put_pixel(x, y, image::Rgba([200, 241, 53, p[3]]));
    }
    let scale = px as f32 / img.width().max(img.height()) as f32;
    let nw = ((img.width() as f32 * scale).round() as u32).max(1);
    let nh = ((img.height() as f32 * scale).round() as u32).max(1);
    let resized = image::imageops::resize(&lime, nw, nh, image::imageops::FilterType::Lanczos3);
    let mut canvas = image::RgbaImage::new(px, px);
    image::imageops::overlay(&mut canvas, &resized, ((px - nw) / 2) as i64, ((px - nh) / 2) as i64);
    (canvas.into_raw(), px, px)
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Clicker,
    Macros,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum BindSlot {
    Suspend,
    Hotkey,
    Trigger,
}

#[derive(Clone, Copy, PartialEq)]
enum RebindTarget {
    Clicker { is_left: bool, slot: BindSlot },
    Panic,
    Taskbar,
    BlockHit,
    /// the scroll wheel clicker's toggle
    Wheel,
    SnapTap,
    /// a macro's trigger key, by index into `macros`
    Macro(usize),
    /// the key minecraft uses for hotbar slot n (0-based)
    Hotbar(usize),
    /// the key of a custom macro's key step: (macro index, step index)
    MacroStep(usize, usize),
}

/// which entry the macros list has open: blockhit is a preset there, it just runs on its own engine
#[derive(Clone, Copy, PartialEq)]
enum MacroSel {
    BlockHit,
    SnapTap,
    Preset(usize),
}

/// which clicker the clicker screen is showing
#[derive(Clone, Copy, PartialEq)]
enum ClickerPage {
    Left,
    Right,
    Wheel,
}

fn default_panic_key() -> String {
    "F8".into()
}

fn default_taskbar_key() -> String {
    "Insert".into()
}

#[derive(PartialEq, Clone, Copy, Serialize, Deserialize)]
enum Pack {
    Default,
    Custom,
}

fn default_cps() -> f32 {
    13.0
}

fn default_jitter_strength() -> i32 {
    2
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Clicker {
    enabled: bool,
    min_cps: f32,
    max_cps: f32,
    #[serde(default = "default_cps")]
    cps: f32,
    suspend: String,
    hotkey: String,
    avoid_gui: bool,
    humanize: bool,
    jitter: bool,
    #[serde(default = "default_jitter_strength")]
    jitter_strength: i32,
    only_ingame: bool,
    #[serde(default)]
    afk: bool,
    #[serde(default)]
    double_click: bool,
    /// button to hold instead of this clicker's own. empty = default.
    #[serde(default)]
    trigger: String,
    /// right clicker only: hold right and double-click left to toggle it
    #[serde(default)]
    priming: bool,
}

/// blockhit settings: tap right click just after a hit so the sword blocks between attacks
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct BlockHit {
    enabled: bool,
    min_delay: f32,
    max_delay: f32,
    min_hold: f32,
    max_hold: f32,
    chance: f32,
    only_ingame: bool,
    hotkey: String,
}

impl Default for BlockHit {
    fn default() -> Self {
        Self {
            enabled: false,
            min_delay: 20.0,
            max_delay: 60.0,
            min_hold: 60.0,
            max_hold: 140.0,
            chance: 100.0,
            only_ingame: true,
            hotkey: "None".into(),
        }
    }
}

/// scroll wheel clicker: every notch of the wheel becomes a click
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Wheel {
    enabled: bool,
    click: engine::WheelClick,
    /// by direction: scrolling down attacks (else it uses, and up attacks)
    down_attacks: bool,
    max_cps: f32,
    per_click: f32,
    direction: engine::WheelDir,
    only_ingame: bool,
    avoid_gui: bool,
    disabler: bool,
    hotkey: String,
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            enabled: false,
            click: engine::WheelClick::Attack,
            down_attacks: true,
            max_cps: 30.0,
            per_click: 1.0,
            direction: engine::WheelDir::Both,
            only_ingame: true,
            avoid_gui: true,
            disabler: false,
            hotkey: "None".into(),
        }
    }
}

fn key_sounds_snap(k: &KeySounds) -> engine::KeySoundsSnap {
    engine::KeySoundsSnap {
        enabled: k.enabled,
        board: k.board.min(audio::BOARDS.len() - 1),
        volume: (k.volume / 100.0).clamp(0.0, 2.0),
        release: k.release,
        menus: k.menus,
        macro_keys: k.macro_keys,
    }
}

fn snaptap_snap(t: &SnapTap) -> engine::SnapTapSnap {
    engine::SnapTapSnap {
        enabled: t.enabled,
        keys: t.keys,
        avoid_gui: t.avoid_gui,
        hotkey_vk: engine::vk_from_name(&t.hotkey),
    }
}

fn wheel_snap(w: &Wheel) -> engine::WheelSnap {
    engine::WheelSnap {
        enabled: w.enabled,
        click: w.click,
        down_attacks: w.down_attacks,
        max_cps: w.max_cps,
        per_click: w.per_click,
        direction: w.direction,
        only_ingame: w.only_ingame,
        avoid_gui: w.avoid_gui,
        disabler: w.disabler,
        hotkey_vk: engine::vk_from_name(&w.hotkey),
    }
}

/// keyboard sounds: a mechanical keyboard on every key pressed in minecraft (citron java's and
/// citron bedrock's module, with their recordings)
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct KeySounds {
    enabled: bool,
    /// index into audio::BOARDS
    board: usize,
    /// percent, up to 200
    volume: f32,
    release: bool,
    menus: bool,
    macro_keys: bool,
}

impl Default for KeySounds {
    fn default() -> Self {
        Self { enabled: false, board: 1, volume: 100.0, release: true, menus: true, macro_keys: true }
    }
}

/// snaptap: of two opposite movement keys held at once, the newest wins
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct SnapTap {
    enabled: bool,
    keys: engine::SnapKeys,
    avoid_gui: bool,
    hotkey: String,
}

impl Default for SnapTap {
    fn default() -> Self {
        Self { enabled: false, keys: engine::SnapKeys::Both, avoid_gui: true, hotkey: "None".into() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
enum BgKind {
    #[default]
    None,
    Grid,
    Dots,
    Image,
}

/// what sits behind the cards. cards stay opaque so text is always on a calm surface; the
/// background only shows around them, under a dim layer of the panel colour.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Background {
    kind: BgKind,
    path: Option<std::path::PathBuf>,
    dim: f32,
}

impl Default for Background {
    fn default() -> Self {
        Self { kind: BgKind::None, path: None, dim: 60.0 }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Config {
    left: Clicker,
    right: Clicker,
    right_hold: bool,
    sounds_on: bool,
    pack: Pack,
    volume: f32,
    separate: bool,
    pitch_var: bool,
    accent: [u8; 3],
    start_system: bool,
    tray: bool,
    autoupdate: bool,
    #[serde(default = "default_panic_key")]
    panic_key: String,
    #[serde(default)]
    screen_hide: bool,
    #[serde(default = "default_taskbar_key")]
    taskbar_key: String,
    #[serde(default)]
    blockhit: BlockHit,
    #[serde(default)]
    wheel: Wheel,
    #[serde(default)]
    custom_wav: Option<std::path::PathBuf>,
    #[serde(default)]
    macros: Vec<macros::Macro>,
    #[serde(default = "macros::default_hotbar")]
    hotbar: [String; 9],
    #[serde(default)]
    background: Background,
    /// the window size from last time, in points; grown with the grip
    #[serde(default)]
    win_size: Option<[f32; 2]>,
    #[serde(default)]
    key_sounds: KeySounds,
    #[serde(default)]
    snaptap: SnapTap,
}

struct CitronApp {
    tab: Tab,
    page: ClickerPage,
    left: Clicker,
    right: Clicker,
    wheel: Wheel,
    right_hold: bool,
    sounds_on: bool,
    pack: Pack,
    volume: f32,
    separate: bool,
    pitch_var: bool,
    accent: Color32,
    start_system: bool,
    tray: bool,
    autoupdate: bool,
    saved: Option<Config>,
    engine: EngineHandle,
    last_pushed: Option<EngineConfig>,
    humanize_warn: Option<bool>,
    rebind: Option<RebindTarget>,
    rebind_armed_at: u64,
    panic_key: String,
    audio: Option<audio::AudioHandle>,
    last_pack: Pack,
    custom_wav: Option<std::path::PathBuf>,
    tray_mgr: Option<tray::TrayManager>,
    hidden: bool,
    quitting: bool,
    tray_menu: Option<egui::Pos2>,
    tray_menu_focused: bool,
    menu_focus_pending: bool,
    btc_copied: Option<std::time::Instant>,
    tray_applied: Option<bool>,
    autostart_applied: Option<bool>,
    screen_hide: bool,
    taskbar_key: String,
    blockhit: BlockHit,
    macros: Vec<macros::Macro>,
    hotbar: [String; 9],
    macro_sel: MacroSel,
    /// result of the last options.txt import, shown under the hotbar
    hotbar_note: Option<String>,
    /// a custom macro's hotbar slot being named, with the text so far
    slot_edit: Option<(u8, String)>,
    /// custom macros: showing the script instead of the visual steps
    macro_script_view: bool,
    /// the script being typed, while it doesn't parse yet, and why
    macro_script_draft: Option<(usize, String)>,
    macro_script_err: Option<String>,
    background: Background,
    win_size: Option<[f32; 2]>,
    key_sounds: KeySounds,
    snaptap: SnapTap,
    /// the saved window size has been applied (first frame only)
    size_applied: bool,
    /// a newer version is staged over this exe; restarting picks it up
    update_ready: Option<String>,
    /// the decoded background and the file it came from, so it only reloads when the path changes
    bg_tex: Option<(std::path::PathBuf, egui::TextureHandle)>,
    bg_failed: Option<std::path::PathBuf>,
    bg_input: String,
    bg_note: Option<String>,
    screen_applied: Option<bool>,
}

/// empty, "Default" or "None" means the clicker keeps its own mouse button as the trigger
fn trigger_vk_of(name: &str) -> i32 {
    let n = name.trim();
    if n.is_empty() || n.eq_ignore_ascii_case("default") || n.eq_ignore_ascii_case("none") {
        0
    } else {
        engine::vk_from_name(n)
    }
}

fn snap_of(ck: &Clicker, is_left: bool) -> ClickerSnap {
    ClickerSnap {
        enabled: ck.enabled,
        min_cps: ck.min_cps,
        max_cps: ck.max_cps,
        cps: ck.cps,
        avoid_gui: ck.avoid_gui,
        humanize: ck.humanize,
        jitter: ck.jitter,
        jitter_intensity: ck.jitter_strength,
        only_ingame: ck.only_ingame,
        afk: ck.afk,
        double_click: ck.double_click,
        trigger_vk: trigger_vk_of(&ck.trigger),
        priming: ck.priming,
        suspend_vk: engine::vk_from_name(&ck.suspend),
        hotkey_vk: engine::vk_from_name(&ck.hotkey),
        is_left,
    }
}

impl CitronApp {
    fn new(cc: &eframe::CreationContext) -> Self {
        let clicker = |enabled, min_cps, max_cps, cps, suspend: &str, hotkey: &str| Clicker {
            enabled,
            min_cps,
            max_cps,
            cps,
            suspend: suspend.into(),
            hotkey: hotkey.into(),
            avoid_gui: true,
            humanize: true,
            jitter: false,
            jitter_strength: 2,
            only_ingame: true,
            afk: false,
            double_click: false,
            trigger: "Default".into(),
            priming: false,
        };
        let left = clicker(true, 13.0, 19.0, 16.0, "Mouse 5", "V");
        let right = clicker(false, 8.0, 12.0, 10.0, "None", "None");
        let audio = audio::AudioHandle::spawn();
        // the real config (macros included) goes in on the first frame through sync_engine
        let engine = EngineHandle::start(
            cc.egui_ctx.clone(),
            EngineConfig {
                left: snap_of(&left, true),
                right: snap_of(&right, false),
                panic_vk: engine::vk_from_name("F8"),
                taskbar_vk: engine::vk_from_name("Insert"),
                blockhit: engine::BlockHitSnap {
                    enabled: false,
                    min_delay: 20.0,
                    max_delay: 60.0,
                    min_hold: 60.0,
                    max_hold: 140.0,
                    chance: 100.0,
                    only_ingame: true,
                    hotkey_vk: 0,
                },
                wheel: wheel_snap(&Wheel::default()),
                macros: Vec::new(),
                audio: engine::AudioConfig {
                    enabled: true,
                    volume: 0.70,
                    pitch_var: true,
                    separate: false,
                },
                key_sounds: key_sounds_snap(&KeySounds::default()),
                snaptap: snaptap_snap(&SnapTap::default()),
            },
            audio.clone(),
        );
        let (tray_rgba, tray_w, tray_h) = load_tray_icon(os::small_icon_px());
        let tray_mgr = tray::TrayManager::new(tray_rgba, tray_w, tray_h);
        let mut app = Self {
            tab: Tab::Clicker,
            page: ClickerPage::Left,
            left,
            right,
            wheel: Wheel::default(),
            right_hold: true,
            sounds_on: true,
            pack: Pack::Default,
            volume: 70.0,
            separate: false,
            pitch_var: true,
            accent: tok::LIME,
            start_system: false,
            tray: false,
            autoupdate: true,
            saved: None,
            engine,
            last_pushed: None,
            humanize_warn: None,
            rebind: None,
            rebind_armed_at: 0,
            panic_key: "F8".into(),
            audio,
            last_pack: Pack::Default,
            custom_wav: None,
            tray_mgr,
            hidden: false,
            quitting: false,
            tray_menu: None,
            tray_menu_focused: false,
            menu_focus_pending: false,
            btc_copied: None,
            tray_applied: None,
            autostart_applied: None,
            screen_hide: false,
            taskbar_key: "Insert".into(),
            blockhit: BlockHit::default(),
            macros: macros::presets(),
            hotbar: macros::default_hotbar(),
            macro_sel: MacroSel::BlockHit,
            hotbar_note: None,
            slot_edit: None,
            macro_script_view: false,
            macro_script_draft: None,
            macro_script_err: None,
            background: Background::default(),
            win_size: None,
            key_sounds: KeySounds::default(),
            snaptap: SnapTap::default(),
            size_applied: false,
            update_ready: None,
            bg_tex: None,
            bg_failed: None,
            bg_input: String::new(),
            bg_note: None,
            screen_applied: None,
        };
        // `--preview --fresh` starts from the defaults instead of the saved config
        let fresh = preview() && std::env::args().any(|a| a == "--fresh");
        if let (Some(storage), false) = (cc.storage, fresh) {
            if let Some(cfg) = eframe::get_value::<Config>(storage, "config") {
                app.apply(cfg);
            }
        }
        // `--tab macros|settings`, `--right`, `--wheel` and `--macro <id>` open straight onto a
        // screen, for screenshots and testing
        let args: Vec<String> = std::env::args().collect();
        let arg = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
        match arg("--tab").as_deref() {
            Some("macros") => app.tab = Tab::Macros,
            Some("settings") => app.tab = Tab::Settings,
            _ => {}
        }
        if args.iter().any(|a| a == "--right") {
            app.page = ClickerPage::Right;
        }
        if args.iter().any(|a| a == "--wheel") {
            app.page = ClickerPage::Wheel;
        }
        if let Some(k) = arg("--macro").and_then(|id| app.macros.iter().position(|m| m.id == id)) {
            app.macro_sel = MacroSel::Preset(k);
        }
        if arg("--macro").as_deref() == Some("snaptap") {
            app.macro_sel = MacroSel::SnapTap;
        }
        if args.iter().any(|a| a == "--new-macro") {
            let m = macros::new_custom(&app.macros);
            app.macros.push(m);
            app.macro_sel = MacroSel::Preset(app.macros.len() - 1);
            app.tab = Tab::Macros;
        }
        if args.iter().any(|a| a == "--script") {
            app.macro_script_view = true;
        }
        if preview() && args.iter().any(|a| a == "--fake-update") {
            app.update_ready = Some("3.0.1".into());
        }
        // in-game testing: `--bind <macro id>=<key>` turns a macro on with that trigger,
        // `--bind blockhit=<key>` does the same for blockhit, `--bind left=<key>` only sets the
        // left clicker's toggle (it starts off), and `--afk-left` makes it click without a hold.
        // preview only, so none of it is ever saved.
        if preview() {
            // `--custom "slot 2;attack;wait 60-70;slot 1"` adds a custom macro (ids custom-1, ...)
            for (i, a) in args.iter().enumerate() {
                let Some(src) = (a == "--custom").then(|| args.get(i + 1)).flatten() else { continue };
                match macros::parse_script(&src.replace(';', "
")) {
                    Ok(steps) => {
                        let mut m = macros::new_custom(&app.macros);
                        m.script = macros::to_script(&steps);
                        m.steps = steps;
                        app.macros.push(m);
                    }
                    Err(e) => log_event(&format!("--custom: {e}")),
                }
            }
            for (i, a) in args.iter().enumerate() {
                let Some((id, key)) = (a == "--bind").then(|| args.get(i + 1)).flatten().and_then(|v| v.split_once('=')) else {
                    continue;
                };
                match id {
                    "blockhit" => {
                        app.blockhit.hotkey = key.into();
                        app.blockhit.enabled = true;
                    }
                    "snaptap" => {
                        app.snaptap.hotkey = key.into();
                        app.snaptap.enabled = true;
                    }
                    "wheel" => {
                        app.wheel.hotkey = key.into();
                        app.wheel.enabled = true;
                    }
                    "left" | "right" => {
                        let ck = if id == "left" { &mut app.left } else { &mut app.right };
                        ck.hotkey = key.into();
                        ck.enabled = false;
                    }
                    _ => {
                        if let Some(m) = app.macros.iter_mut().find(|m| m.id == id) {
                            m.key = key.into();
                            m.enabled = true;
                        }
                    }
                }
            }
            if args.iter().any(|a| a == "--afk-left") {
                app.left.afk = true;
            }
            if args.iter().any(|a| a == "--keysounds") {
                app.key_sounds.enabled = true;
            }
            // the scroll clicker in any window, so the wheel block can be tried on a test window
            if args.iter().any(|a| a == "--wheel-anywhere") {
                app.wheel.only_ingame = false;
            }
            // snaptap in any window, taking keys a test program types
            if args.iter().any(|a| a == "--snaptap-anywhere") {
                os::set_test_input(true);
                app.snaptap.avoid_gui = false;
            }
        }
        if let Some(p) = arg("--bg") {
            app.background.kind = BgKind::Image;
            app.bg_input = p.clone();
            app.background.path = Some(p.into());
        }
        // a tray icon that failed to build must not leave the setting on: the close button would
        // hide the window with no icon left to bring it back
        log_event(&format!(
            "tray icon {} / close-to-tray {}",
            if app.tray_mgr.is_some() { "ok" } else { "FAILED" },
            app.tray
        ));
        if app.tray_mgr.is_none() && app.tray {
            app.tray = false;
            log_event("tray unavailable, close-to-tray forced off");
        }
        // clear leftovers from a prior update, then maybe check for a newer release in the
        // background. it stages over this exe for the next launch.
        update::startup_cleanup();
        if app.autoupdate {
            update::spawn_check();
        }
        app
    }

    fn snapshot(&self) -> Config {
        Config {
            left: self.left.clone(),
            right: self.right.clone(),
            right_hold: self.right_hold,
            sounds_on: self.sounds_on,
            pack: self.pack,
            volume: self.volume,
            separate: self.separate,
            pitch_var: self.pitch_var,
            accent: [self.accent.r(), self.accent.g(), self.accent.b()],
            start_system: self.start_system,
            tray: self.tray,
            autoupdate: self.autoupdate,
            panic_key: self.panic_key.clone(),
            screen_hide: self.screen_hide,
            taskbar_key: self.taskbar_key.clone(),
            blockhit: self.blockhit.clone(),
            wheel: self.wheel.clone(),
            custom_wav: self.custom_wav.clone(),
            macros: self.macros.clone(),
            hotbar: self.hotbar.clone(),
            background: self.background.clone(),
            win_size: self.win_size,
            key_sounds: self.key_sounds.clone(),
            snaptap: self.snaptap.clone(),
        }
    }

    /// heal configs saved before binds were guarded. a panic key on left click quits on the first
    /// click, so settings can't be reached to undo it, and reinstalling keeps the config.
    fn fix_primary_click_binds(&mut self) {
        let mut fixed = Vec::new();
        if is_primary_click(&self.panic_key) {
            self.panic_key = default_panic_key();
            fixed.push("panic key".to_string());
        }
        if is_primary_click(&self.taskbar_key) {
            self.taskbar_key = default_taskbar_key();
            fixed.push("taskbar key".to_string());
        }
        for (name, key) in [
            ("left hotkey", &mut self.left.hotkey),
            ("right hotkey", &mut self.right.hotkey),
            ("blockhit hotkey", &mut self.blockhit.hotkey),
            ("scroll clicker hotkey", &mut self.wheel.hotkey),
            ("snaptap hotkey", &mut self.snaptap.hotkey),
        ] {
            if is_primary_click(key) {
                *key = "None".into();
                fixed.push(name.to_string());
            }
        }
        for m in &mut self.macros {
            if is_primary_click(&m.key) {
                m.key = "None".into();
                fixed.push(format!("{} key", m.name));
            }
        }
        if !fixed.is_empty() {
            log_event(&format!("reset {} (was bound to a left/right click)", fixed.join(", ")));
        }
    }

    fn apply(&mut self, c: Config) {
        self.left = c.left;
        self.right = c.right;
        self.right_hold = c.right_hold;
        self.sounds_on = c.sounds_on;
        self.pack = c.pack;
        self.volume = c.volume;
        self.separate = c.separate;
        self.pitch_var = c.pitch_var;
        // v2's lime was a touch warmer; move anyone still on it to the v3 lime
        self.accent = if c.accent == [216, 242, 74] {
            tok::LIME
        } else {
            Color32::from_rgb(c.accent[0], c.accent[1], c.accent[2])
        };
        self.start_system = c.start_system;
        self.tray = c.tray;
        self.autoupdate = c.autoupdate;
        self.panic_key = c.panic_key;
        self.screen_hide = c.screen_hide;
        self.taskbar_key = c.taskbar_key;
        self.blockhit = c.blockhit;
        self.wheel = c.wheel;
        self.custom_wav = c.custom_wav;
        self.macros = macros::merge(&c.macros);
        self.hotbar = c.hotbar;
        self.background = c.background;
        self.win_size = c.win_size;
        self.key_sounds = c.key_sounds;
        self.snaptap = c.snaptap;
        self.bg_input = self
            .background
            .path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.fix_primary_click_binds();
        self.last_pack = self.pack;
        // reload a saved custom sound, fall back to default if it's gone/bad
        if self.pack == Pack::Custom {
            let loaded = self.custom_wav.as_ref().and_then(|p| std::fs::read(p).ok());
            match loaded {
                Some(bytes) if audio::validate_wav(&bytes).is_ok() => {
                    if let Some(a) = &self.audio {
                        a.set_custom(bytes);
                    }
                }
                _ => {
                    self.pack = Pack::Default;
                    self.custom_wav = None;
                    self.last_pack = Pack::Default;
                }
            }
        }
    }

    /// the key a hotbar slot (1-9) is bound to in minecraft, as a vk
    fn hotbar_vk(&self, slot: u8) -> i32 {
        let i = slot.clamp(1, 9) as usize - 1;
        engine::vk_from_name(&self.hotbar[i])
    }

    fn macro_snaps(&self) -> Vec<MacroSnap> {
        self.macros
            .iter()
            .map(|m| MacroSnap {
                enabled: m.enabled,
                trigger_vk: engine::vk_from_name(&m.key),
                only_ingame: m.only_ingame,
                steps: m
                    .steps
                    .iter()
                    .map(|s| match s {
                        macros::Step::Slot { role, .. } => {
                            MacroStep::Hotbar(m.roles.get(*role).map(|r| self.hotbar_vk(r.slot)).unwrap_or(0))
                        }
                        macros::Step::Attack { .. } => MacroStep::Attack,
                        macros::Step::Use { .. } => MacroStep::Use,
                        macros::Step::Wait { min, max, .. } => MacroStep::Wait(*min, max.max(*min)),
                        macros::Step::Spam { count, min, max, .. } => {
                            MacroStep::Spam { count: *count, min: *min, max: max.max(*min) }
                        }
                        macros::Step::Hotbar { slot, .. } => MacroStep::Hotbar(self.hotbar_vk(*slot)),
                        macros::Step::Key { key } => MacroStep::Key(engine::vk_from_name(key)),
                    })
                    .collect(),
            })
            .collect()
    }

    fn to_engine_config(&self) -> EngineConfig {
        EngineConfig {
            left: snap_of(&self.left, true),
            right: snap_of(&self.right, false),
            panic_vk: engine::vk_from_name(&self.panic_key),
            taskbar_vk: engine::vk_from_name(&self.taskbar_key),
            blockhit: engine::BlockHitSnap {
                enabled: self.blockhit.enabled,
                min_delay: self.blockhit.min_delay,
                max_delay: self.blockhit.max_delay,
                min_hold: self.blockhit.min_hold,
                max_hold: self.blockhit.max_hold,
                chance: self.blockhit.chance,
                only_ingame: self.blockhit.only_ingame,
                hotkey_vk: engine::vk_from_name(&self.blockhit.hotkey),
            },
            wheel: wheel_snap(&self.wheel),
            macros: self.macro_snaps(),
            audio: engine::AudioConfig {
                enabled: self.sounds_on,
                volume: self.volume / 100.0,
                pitch_var: self.pitch_var,
                separate: self.separate,
            },
            key_sounds: key_sounds_snap(&self.key_sounds),
            snaptap: snaptap_snap(&self.snaptap),
        }
    }

    fn sync_engine(&mut self) {
        while let Ok(req) = self.engine.toggle_rx.try_recv() {
            match req {
                ToggleReq::Left => self.left.enabled = !self.left.enabled,
                ToggleReq::Right => self.right.enabled = !self.right.enabled,
                ToggleReq::BlockHit => self.blockhit.enabled = !self.blockhit.enabled,
                ToggleReq::Wheel => self.wheel.enabled = !self.wheel.enabled,
                ToggleReq::SnapTap => self.snaptap.enabled = !self.snaptap.enabled,
            }
        }
        let ec = self.to_engine_config();
        if self.last_pushed.as_ref() != Some(&ec) {
            *engine::lock_cfg(&self.engine.config) = ec.clone();
            self.last_pushed = Some(ec);
        }
    }

    fn sync_system(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            // our own close (x button, panic key) lands here too; those log their own line first
            log_event("close requested");
        }
        // intercept os-level closes (alt+f4, taskbar close) while close-to-tray is on: cancel and
        // hide instead. `quitting` lets the tray's quit menu force a real exit through here.
        if !self.quitting
            && self.tray
            && self.tray_mgr.is_some()
            && ctx.input(|i| i.viewport().close_requested())
        {
            if self.engine.signals.panic.load(Ordering::Relaxed) {
                // panic = force-quit, let the close through instead of hiding
                self.quitting = true;
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.hidden = true;
                log_event("hidden to tray (os close intercepted)");
            }
        }
        if self.autostart_applied != Some(self.start_system) {
            os::set_autostart(self.start_system);
            self.autostart_applied = Some(self.start_system);
        }
        if self.tray_applied != Some(self.tray) {
            if let Some(t) = &self.tray_mgr {
                t.set_visible(self.tray);
            }
            if !self.tray && self.hidden {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                self.hidden = false;
            }
            self.tray_applied = Some(self.tray);
        }
        // poll returns an owned action so no tray_mgr borrow is held across the match
        let action = self.tray_mgr.as_ref().and_then(|t| t.poll());
        match action {
            Some(tray::TrayAction::Show) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.hidden = false;
                self.tray_menu = None;
            }
            Some(tray::TrayAction::Menu { x, y }) => {
                // physical cursor px -> egui logical points
                let ppp = ctx.pixels_per_point();
                self.tray_menu = Some(egui::pos2(x as f32 / ppp, y as f32 / ppp));
                self.tray_menu_focused = false;
                self.menu_focus_pending = true;
                ctx.request_repaint();
            }
            None => {}
        }
        // keep polling the tray while its icon is up: the window may be hidden or behind the
        // game, and tray menu clicks must still be handled
        if self.tray && self.tray_mgr.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    // screenshare exclusion is a plain toggle applied here. taskbar hide is hotkey-only and runs
    // on the engine thread (so it works while the game is focused), so it's not handled here.
    fn apply_window_features(&mut self) {
        if self.screen_applied != Some(self.screen_hide) {
            os::set_screen_capture_excluded(self.screen_hide);
            self.screen_applied = Some(self.screen_hide);
        }
    }

    // themed tray menu viewport, kept alive only while open or while the window is hidden in the
    // tray. keeping it absent during normal use avoids its per-frame visibility churn interfering
    // with the main window's input.
    fn tray_menu_popup(&mut self, ctx: &egui::Context) {
        let needed = self.tray
            && self.tray_mgr.is_some()
            && (self.tray_menu.is_some() || self.hidden);
        if !needed {
            return;
        }
        let open = self.tray_menu.is_some();
        // tray sits bottom-right, so pop up-left of the cursor. parked off-screen while closed.
        let pos = match self.tray_menu {
            Some(c) => egui::pos2((c.x - 188.0).max(4.0), (c.y - 84.0).max(4.0)),
            None => egui::pos2(-2000.0, -2000.0),
        };
        let accent = self.accent;
        let grab = self.menu_focus_pending;
        let (mut show, mut quit, mut esc, mut focused_now) = (false, false, false, false);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("tray_menu"),
            egui::ViewportBuilder::default()
                .with_position(pos)
                .with_inner_size([188.0, 76.0])
                .with_decorations(false)
                .with_resizable(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_visible(false),
            |ctx, _| {
                // toggle visibility/position each frame instead of recreating the window
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(open));
                if !open {
                    return;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                if grab {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                focused_now = ctx.input(|i| i.focused);
                esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
                let area = ctx.content_rect();
                egui::Area::new(egui::Id::new("tray_menu_area"))
                    .fixed_pos(area.min)
                    .show(ctx, |ui| {
                        egui::Frame::default()
                            .fill(tok::CARD)
                            .stroke(Stroke::new(1.0_f32, ui::alpha(tok::TEXT, 0.08)))
                            .inner_margin(egui::Margin::same(6))
                            .show(ui, |ui| {
                                ui.set_width(area.width() - 12.0);
                                ui.spacing_mut().item_spacing.y = 4.0;
                                if screens::tray_menu_item(ui, ic::TRAY, "Show Citron", accent) {
                                    show = true;
                                }
                                if screens::tray_menu_item(ui, ic::POWER, "Quit", accent) {
                                    quit = true;
                                }
                            });
                    });
            },
        );
        if !open {
            return;
        }
        self.menu_focus_pending = false;
        if focused_now {
            self.tray_menu_focused = true;
        }
        let lost_focus = self.tray_menu_focused && !focused_now;
        if show {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.hidden = false;
            self.tray_menu = None;
            self.tray_menu_focused = false;
        } else if quit {
            self.engine.shutdown();
            self.tray_mgr = None;
            log_event("exit: quit from tray");
            std::process::exit(0);
        } else if esc || lost_focus {
            self.tray_menu = None;
            self.tray_menu_focused = false;
        } else {
            ctx.request_repaint();
        }
    }

    /// take the next key press for `target`
    fn arm(&mut self, ctx: &egui::Context, target: RebindTarget) {
        self.rebind = Some(target);
        self.rebind_armed_at = ctx.cumulative_frame_nr();
    }

    /// grab the first key or mouse press while a rebind is armed and store it as a name
    fn capture_rebind(&mut self, ctx: &egui::Context) {
        let Some(target) = self.rebind else { return };
        let armed_at = self.rebind_armed_at;
        let this_frame = ctx.cumulative_frame_nr();
        let mut captured: Option<String> = ctx.input(|i| {
            for ev in &i.events {
                match ev {
                    egui::Event::Key { key, pressed: true, repeat: false, .. } => {
                        if let Some(name) = key_name(*key) {
                            return Some(name.to_string());
                        }
                    }
                    egui::Event::PointerButton { button, pressed: true, .. } => {
                        if this_frame == armed_at {
                            continue; // ignore the click that armed the rebind
                        }
                        return Some(button_name(*button).to_string());
                    }
                    _ => {}
                }
            }
            None
        });
        // caps lock has no egui key event, poll it directly (skip the arming frame)
        if captured.is_none() && this_frame != armed_at && os::key_held(0x14) {
            captured = Some("Caps Lock".to_string());
        }
        // modifiers (shift/ctrl/alt) don't arrive as egui Key events either
        if captured.is_none() && this_frame != armed_at {
            let m = ctx.input(|i| i.modifiers);
            if m.shift {
                captured = Some("Shift".to_string());
            } else if m.ctrl {
                captured = Some("Ctrl".to_string());
            } else if m.alt {
                captured = Some("Alt".to_string());
            }
        }
        if let Some(name) = captured {
            // a left/right click can't drive a toggle or the panic key: it would fire on every
            // click, and a panic key on left click quits on the next click, so settings could
            // never be reached again to undo it. a click like that cancels the rebind instead.
            if !(is_primary_click(&name) && binds_action(target)) {
                match target {
                    RebindTarget::Clicker { is_left, slot } => {
                        let ck = if is_left { &mut self.left } else { &mut self.right };
                        match slot {
                            BindSlot::Suspend => ck.suspend = name,
                            BindSlot::Hotkey => ck.hotkey = name,
                            BindSlot::Trigger => ck.trigger = name,
                        }
                    }
                    RebindTarget::Panic => self.panic_key = name,
                    RebindTarget::Taskbar => self.taskbar_key = name,
                    RebindTarget::BlockHit => self.blockhit.hotkey = name,
                    RebindTarget::Wheel => self.wheel.hotkey = name,
                    RebindTarget::SnapTap => self.snaptap.hotkey = name,
                    RebindTarget::Macro(i) => {
                        if let Some(m) = self.macros.get_mut(i) {
                            m.key = name;
                        }
                    }
                    RebindTarget::Hotbar(i) => {
                        // escape clears a toggle bind, but a hotbar slot always has some key
                        if name != "None" {
                            self.hotbar[i] = name;
                        }
                    }
                    RebindTarget::MacroStep(mi, si) => {
                        if name != "None" {
                            if let Some(m) = self.macros.get_mut(mi) {
                                if let Some(macros::Step::Key { key }) = m.steps.get_mut(si) {
                                    *key = name;
                                }
                                m.script = macros::to_script(&m.steps);
                            }
                        }
                    }
                }
            }
            self.rebind = None;
        }
        ctx.request_repaint();
    }
}

impl Drop for CitronApp {
    fn drop(&mut self) {
        self.engine.shutdown();
    }
}

/// left/right click. fine for a trigger or suspend, never for a toggle or the panic key
fn is_primary_click(name: &str) -> bool {
    let n = name.trim();
    n.eq_ignore_ascii_case("left click") || n.eq_ignore_ascii_case("right click")
}

/// binds where a left/right click is refused. most fire an action on press, so a primary click
/// would fire it on every click; a hotbar or macro step key has attack and use for clicks already,
/// so a stray click there just cancels the rebind.
fn binds_action(target: RebindTarget) -> bool {
    match target {
        RebindTarget::Clicker { slot, .. } => slot == BindSlot::Hotkey,
        RebindTarget::Panic
        | RebindTarget::Taskbar
        | RebindTarget::BlockHit
        | RebindTarget::Wheel
        | RebindTarget::SnapTap
        | RebindTarget::Macro(_)
        | RebindTarget::Hotbar(_)
        | RebindTarget::MacroStep(..) => true,
    }
}

fn key_name(k: egui::Key) -> Option<&'static str> {
    use egui::Key::*;
    Some(match k {
        Escape => "None",
        Space => "Space",
        Tab => "Tab",
        Insert => "Insert",
        A => "A", B => "B", C => "C", D => "D", E => "E", F => "F", G => "G", H => "H",
        I => "I", J => "J", K => "K", L => "L", M => "M", N => "N", O => "O", P => "P",
        Q => "Q", R => "R", S => "S", T => "T", U => "U", V => "V", W => "W", X => "X",
        Y => "Y", Z => "Z",
        Num0 => "0", Num1 => "1", Num2 => "2", Num3 => "3", Num4 => "4",
        Num5 => "5", Num6 => "6", Num7 => "7", Num8 => "8", Num9 => "9",
        F1 => "F1", F2 => "F2", F3 => "F3", F4 => "F4", F5 => "F5", F6 => "F6",
        F7 => "F7", F8 => "F8", F9 => "F9", F10 => "F10", F11 => "F11", F12 => "F12",
        _ => return None,
    })
}

fn button_name(b: egui::PointerButton) -> &'static str {
    use egui::PointerButton::*;
    match b {
        Primary => "Left Click",
        Secondary => "Right Click",
        Middle => "Middle Click",
        Extra1 => "Mouse 4",
        Extra2 => "Mouse 5",
    }
}

impl eframe::App for CitronApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if preview() {
            return;
        }
        let snap = self.snapshot();
        eframe::set_value(storage, "config", &snap);
        self.saved = Some(snap);
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        std::time::Duration::from_secs(1)
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // bring back the size from last time (the window opens at the default size, then grows)
        if !self.size_applied {
            self.size_applied = true;
            if !preview() {
                os::mark_own_window();
            }
            if let Some([w, h]) = self.win_size {
                if w > WIN_W || h > WIN_H {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w.max(WIN_W), h.max(WIN_H))));
                }
            }
        }
        // launched again while we run: that launch already put the window up, catch up with it
        if os::show_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.hidden = false;
            self.tray_menu = None;
        }
        let win = ctx.content_rect();
        if win.width() >= WIN_W - 1.0 && win.height() >= WIN_H - 1.0 {
            self.win_size = Some([win.width(), win.height()]);
        }
        if self.update_ready.is_none() {
            self.update_ready = update::staged();
        }
        ui.painter().rect_filled(win, CornerRadius::same(16), tok::PANEL);
        self.paint_background(ui, win);
        ui.painter().rect_stroke(
            win.shrink(0.5),
            CornerRadius::same(16),
            Stroke::new(1.0_f32, ui::alpha(tok::TEXT, 0.07)),
            StrokeKind::Inside,
        );

        // window drag from empty space. added before the panels so widgets take clicks first; a
        // drag on empty space falls through here and moves the window.
        let win_drag = ui.interact(win, egui::Id::new("window_drag"), egui::Sense::click_and_drag());
        if win_drag.drag_started() && self.rebind.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }

        self.capture_rebind(&ctx);

        egui::Panel::top("titlebar")
            .frame(egui::Frame::default())
            .show_separator_line(false)
            .show_inside(ui, |ui| self.title_bar(&ctx, ui));
        egui::CentralPanel::default()
            .frame(egui::Frame::default().inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 2,
                bottom: 16,
            }))
            .show_inside(ui, |ui| {
                match self.tab {
                    Tab::Clicker => self.clicker_screen(ui),
                    Tab::Macros => self.macros_screen(ui),
                    Tab::Settings => self.settings_screen(ui),
                }
            });

        // the resize grip: two short diagonals in the corner. registered after everything else so
        // it wins the press over the window-drag area underneath it.
        let grip = egui::Rect::from_min_max(win.right_bottom() - egui::vec2(22.0, 22.0), win.right_bottom());
        let gr = ui.interact(grip, egui::Id::new("resize_grip"), egui::Sense::drag());
        if gr.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(egui::viewport::ResizeDirection::SouthEast));
        }
        let hov = ctx.animate_bool_with_time(gr.id, gr.hovered() || gr.dragged(), 0.14);
        let ink = ui::lerp(ui::alpha(tok::TEXT, 0.38), ui::alpha(tok::TEXT, 0.8), hov);
        let c = win.right_bottom() - egui::vec2(7.0, 7.0);
        let st = Stroke::new(2.0_f32, ink);
        ui.painter().line_segment([c + egui::vec2(-11.0, 0.0), c + egui::vec2(0.0, -11.0)], st);
        ui.painter().line_segment([c + egui::vec2(-5.5, 0.0), c + egui::vec2(0.0, -5.5)], st);
        gr.on_hover_cursor(egui::CursorIcon::ResizeNwSe);

        self.humanize_modal(&ctx);
        self.sync_engine();

        // pack changed -> tell the audio thread which sound to load (custom is set at pick time)
        if self.pack != self.last_pack {
            if self.pack == Pack::Default {
                if let Some(a) = &self.audio {
                    a.set_default();
                }
            }
            self.last_pack = self.pack;
        }

        // pause the engine while a rebind is armed so the bound key can't toggle/click. typing
        // into one of our own text boxes is the same thing: a name shouldn't flip hotkeys
        let typing = ctx.input(|i| i.focused) && ctx.text_edit_focused();
        self.engine
            .signals
            .capturing
            .store(self.rebind.is_some() || typing, Ordering::Relaxed);

        self.sync_system(&ctx);
        self.tray_menu_popup(&ctx);
        self.apply_window_features();

        if self.saved.as_ref() != Some(&self.snapshot()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(1100));
        }
    }
}
