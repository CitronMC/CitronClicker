//! background click threads; the ui pushes a config snapshot each frame.

pub mod timing;

use crate::os;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use timing::{HumanizedDelay, Rng, SmoothJitter, fixed_delays};

/// lock-free flags shared with the threads. relaxed ordering: advisory gates, not syncing memory.
pub struct EngineSignals {
    pub suspend_left: AtomicBool,
    pub suspend_right: AtomicBool,
    pub panic: AtomicBool,
    pub mc_focused: AtomicBool,
    /// the focused minecraft is bedrock (it reads the wheel as raw input)
    pub mc_bedrock: AtomicBool,
    pub mc_running: AtomicBool,
    pub any_focused: AtomicBool,
    pub running: AtomicBool,
    /// taskbar-hide state. whoever flips it also does the os apply; this is just the shared truth.
    pub taskbar_hidden: AtomicBool,
    /// bumped on every left attack so blockhit can react to the clicker's own hits
    pub left_click_seq: AtomicU64,
    /// set while a rebind is armed: pauses the engine so the bound key doesn't also toggle or click
    pub capturing: AtomicBool,
    /// a macro is running its steps: the clickers, blockhit and the wheel stand aside so none of
    /// their clicks land between a macro's slot switch and its hit
    pub macro_active: AtomicBool,
    /// the clicker threads have a button of their own down right now
    pub left_clicking: AtomicBool,
    pub right_clicking: AtomicBool,
    /// which minecraft was found: window title, then edition and process. empty when none.
    pub mc_label: Mutex<String>,
}

/// per-clicker config the engine reads, built from the ui's Clicker each frame
#[derive(Clone, PartialEq)]
pub struct ClickerSnap {
    pub enabled: bool,
    pub min_cps: f32,
    pub max_cps: f32,
    pub cps: f32,
    pub avoid_gui: bool,
    pub humanize: bool,
    pub jitter: bool,
    pub jitter_intensity: i32,
    pub only_ingame: bool,
    /// afk / no-hold: click continuously while enabled instead of only while the button is held
    pub afk: bool,
    /// double-click: fire a quick second click a few ms after each one (each press reads as two)
    pub double_click: bool,
    /// priming (right clicker): hold right and double-click left to arm or disarm it
    pub priming: bool,
    /// button/key that has to be held to click. 0 = this clicker's own mouse button.
    pub trigger_vk: i32,
    pub suspend_vk: i32,
    pub hotkey_vk: i32,
    pub is_left: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub struct AudioConfig {
    pub enabled: bool,
    pub volume: f32,
    pub pitch_var: bool,
    pub separate: bool,
}

/// keyboard sounds: a mechanical keyboard on every key you press in minecraft
#[derive(Clone, Copy, PartialEq)]
pub struct KeySoundsSnap {
    pub enabled: bool,
    /// index into audio::BOARDS
    pub board: usize,
    /// 0.0..=2.0
    pub volume: f32,
    /// a key coming back up makes its own, lighter sound
    pub release: bool,
    /// keys pressed with a menu or chat open sound too
    pub menus: bool,
    /// the keys citron's macros press sound too
    pub macro_keys: bool,
}

/// which opposite movement keys snaptap looks after
#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SnapKeys {
    #[default]
    Both,
    ForwardBack,
    LeftRight,
}

/// snaptap: of two opposite movement keys held at once, the one pressed last wins
#[derive(Clone, Copy, PartialEq)]
pub struct SnapTapSnap {
    pub enabled: bool,
    pub keys: SnapKeys,
    /// let the keys be while a menu or chat is open
    pub avoid_gui: bool,
    pub hotkey_vk: i32,
}

/// blockhit: after a left attack, tap right click so the sword blocks for a moment. delays are ms.
#[derive(Clone, PartialEq)]
pub struct BlockHitSnap {
    pub enabled: bool,
    pub min_delay: f32,
    pub max_delay: f32,
    pub min_hold: f32,
    pub max_hold: f32,
    pub chance: f32,
    pub only_ingame: bool,
    pub hotkey_vk: i32,
}

/// one step of a macro, already resolved to keys: the ui turns "switch to the axe" into the vk of
/// whatever key that hotbar slot is bound to
#[derive(Clone, Debug, PartialEq)]
pub enum MacroStep {
    /// a hotbar slot's key
    Hotbar(i32),
    /// any other key
    Key(i32),
    Attack,
    Use,
    /// min..max ms, counted from the previous press
    Wait(f32, f32),
    /// `count` attacks, each min..max ms after the one before
    Spam { count: u32, min: f32, max: f32 },
}

#[derive(Clone, PartialEq)]
pub struct MacroSnap {
    pub enabled: bool,
    pub trigger_vk: i32,
    pub only_ingame: bool,
    pub steps: Vec<MacroStep>,
}

/// what a wheel notch turns into
#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WheelClick {
    #[default]
    Attack,
    Use,
    /// one direction attacks, the other uses
    ByDirection,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WheelDir {
    #[default]
    Both,
    Down,
    Up,
}

/// scroll wheel clicker: every notch of the wheel owes a click, paid out at up to max_cps
#[derive(Clone, PartialEq)]
pub struct WheelSnap {
    pub enabled: bool,
    pub click: WheelClick,
    /// by direction: scrolling down attacks and up uses (or the other way round)
    pub down_attacks: bool,
    pub max_cps: f32,
    /// notches per click, 0.25 (four clicks a notch) to 4 (a click every four notches)
    pub per_click: f32,
    pub direction: WheelDir,
    pub only_ingame: bool,
    pub avoid_gui: bool,
    /// keep swallowing the wheel in game even while the clicker is off
    pub disabler: bool,
    pub hotkey_vk: i32,
}

#[derive(Clone, PartialEq)]
pub struct EngineConfig {
    pub left: ClickerSnap,
    pub right: ClickerSnap,
    pub panic_vk: i32,
    pub taskbar_vk: i32,
    pub blockhit: BlockHitSnap,
    pub wheel: WheelSnap,
    pub macros: Vec<MacroSnap>,
    pub audio: AudioConfig,
    pub key_sounds: KeySoundsSnap,
    pub snaptap: SnapTapSnap,
}

pub enum ToggleReq {
    Left,
    Right,
    BlockHit,
    Wheel,
    SnapTap,
}

pub struct EngineHandle {
    pub signals: Arc<EngineSignals>,
    pub config: Arc<Mutex<EngineConfig>>,
    pub toggle_rx: Receiver<ToggleReq>,
    joins: Vec<JoinHandle<()>>,
    hook_tid: u32,
}

impl EngineHandle {
    pub fn start(
        ctx: egui::Context,
        initial: EngineConfig,
        audio: Option<crate::audio::AudioHandle>,
    ) -> Self {
        os::begin_timer_period();
        let hook_tid = os::start_input_hook();

        let signals = Arc::new(EngineSignals {
            suspend_left: AtomicBool::new(false),
            suspend_right: AtomicBool::new(false),
            panic: AtomicBool::new(false),
            mc_focused: AtomicBool::new(false),
            mc_bedrock: AtomicBool::new(false),
            mc_running: AtomicBool::new(false),
            any_focused: AtomicBool::new(false),
            running: AtomicBool::new(true),
            taskbar_hidden: AtomicBool::new(false),
            left_click_seq: AtomicU64::new(0),
            capturing: AtomicBool::new(false),
            macro_active: AtomicBool::new(false),
            left_clicking: AtomicBool::new(false),
            right_clicking: AtomicBool::new(false),
            mc_label: Mutex::new(String::new()),
        });
        let config = Arc::new(Mutex::new(initial));
        let (tx, rx) = channel::<ToggleReq>();

        let mut joins = Vec::new();
        for is_left in [true, false] {
            let s = signals.clone();
            let c = config.clone();
            let a = audio.clone();
            joins.push(thread::spawn(move || clicker_loop(is_left, s, c, a)));
        }
        // jitter runs on its own ~100hz loop (not per-click) so the motion is smooth like v1
        for is_left in [true, false] {
            let s = signals.clone();
            let c = config.clone();
            joins.push(thread::spawn(move || jitter_loop(is_left, s, c)));
        }
        {
            let s = signals.clone();
            let c = config.clone();
            joins.push(thread::spawn(move || key_poll_loop(s, c, tx, ctx)));
        }
        {
            let s = signals.clone();
            let c = config.clone();
            joins.push(thread::spawn(move || blockhit_loop(s, c)));
        }
        {
            let s = signals.clone();
            let c = config.clone();
            joins.push(thread::spawn(move || macro_loop(s, c)));
        }
        {
            let s = signals.clone();
            let c = config.clone();
            let a = audio.clone();
            joins.push(thread::spawn(move || wheel_loop(s, c, a)));
        }
        {
            let s = signals.clone();
            let c = config.clone();
            let a = audio.clone();
            joins.push(thread::spawn(move || keys_loop(s, c, a)));
        }

        EngineHandle {
            signals,
            config,
            toggle_rx: rx,
            joins,
            hook_tid,
        }
    }

    pub fn shutdown(&mut self) {
        self.signals.running.store(false, Ordering::Relaxed);
        os::stop_input_hook(self.hook_tid);
        for j in self.joins.drain(..) {
            let _ = j.join();
        }
    }
}

/// one thread panicking must not take the whole app down with it. a panic while the config lock is
/// held poisons it, and unwrapping would then kill every later frame too, so recover the guard.
pub fn lock_cfg(cfg: &Mutex<EngineConfig>) -> std::sync::MutexGuard<'_, EngineConfig> {
    cfg.lock().unwrap_or_else(|e| e.into_inner())
}

/// duration from milliseconds. from_secs_f64 panics on nan, negative and absurd values, and these
/// come from config and arithmetic, so clamp instead of trusting them.
fn dur_ms(ms: f64) -> Duration {
    let ms = if ms.is_finite() { ms.clamp(0.0, 10_000.0) } else { 0.0 };
    Duration::from_secs_f64(ms / 1000.0)
}

/// map a ui key-name to a windows vk code (0 = none)
pub fn vk_from_name(name: &str) -> i32 {
    let n = name.trim();
    match n.to_ascii_lowercase().as_str() {
        "" | "none" => 0,
        "left click" => 0x01,
        "right click" => 0x02,
        "middle click" => 0x04,
        "mouse 4" => 0x05,
        "mouse 5" => 0x06,
        "space" => 0x20,
        "shift" => 0x10,
        "ctrl" | "control" => 0x11,
        "alt" => 0x12,
        "tab" => 0x09,
        "caps lock" | "capslock" | "caps" => 0x14,
        "insert" => 0x2D,
        _ => {
            if n.chars().count() == 1 {
                let ch = n.chars().next().unwrap().to_ascii_uppercase();
                if ch.is_ascii_alphanumeric() {
                    return ch as i32;
                }
                0
            } else if let Some(num) = n.strip_prefix(['F', 'f']) {
                match num.parse::<i32>() {
                    Ok(k) if (1..=24).contains(&k) => 0x70 + (k - 1),
                    _ => 0,
                }
            } else {
                0
            }
        }
    }
}

/// keeps the long-run rate accurate by compensating each cycle for dispatch jitter.
struct ClickScheduler {
    start: Instant,
    next_expected: f64,
}

impl ClickScheduler {
    fn new() -> Self {
        Self {
            start: Instant::now(),
            next_expected: 0.0,
        }
    }
    fn reset(&mut self) {
        self.start = Instant::now();
        self.next_expected = 0.0;
    }
    fn next(&mut self, up: f64, down: f64) -> (f64, f64) {
        let total = up + down;
        self.next_expected += total;
        let elapsed = self.start.elapsed().as_secs_f64() * 1000.0;
        let mut needed = self.next_expected - elapsed;
        if needed < 10.0 {
            needed = 10.0;
            self.next_expected = elapsed + 10.0;
        }
        let ratio = if total > 0.0 { up / total } else { 0.9 };
        let comp_up = (needed * ratio).round().max(0.0);
        let comp_down = (needed - comp_up).round().max(0.0);
        (comp_up, comp_down)
    }
}

/// is this clicker's trigger held? remapping it (say to a side button) leaves the real mouse
/// button free, so you can still break blocks without turning the clicker off.
fn trigger_held(snap: &ClickerSnap) -> bool {
    if snap.trigger_vk == 0 {
        os::physical_button_held(snap.is_left)
    } else {
        os::key_held(snap.trigger_vk)
    }
}

/// accurate wait that bails early if the engine stops, a macro starts, or (unless in afk mode)
/// the trigger is released
fn precise_delay(ms: f64, sig: &EngineSignals, snap: &ClickerSnap, require_hold: bool) {
    if ms <= 0.0 {
        return;
    }
    let start = Instant::now();
    let target = dur_ms(ms);
    loop {
        if !sig.running.load(Ordering::Relaxed)
            || sig.macro_active.load(Ordering::Relaxed)
            || (require_hold && !trigger_held(snap))
        {
            break;
        }
        let elapsed = start.elapsed();
        if elapsed >= target {
            break;
        }
        if target - elapsed > Duration::from_millis(2) {
            thread::sleep(Duration::from_millis(1));
        } else {
            std::hint::spin_loop();
        }
    }
}

fn clicker_loop(
    is_left: bool,
    sig: Arc<EngineSignals>,
    cfg: Arc<Mutex<EngineConfig>>,
    audio: Option<crate::audio::AudioHandle>,
) {
    let mut rng = Rng::seeded(if is_left { 0xA17 } else { 0xB29 });
    let mut hd = HumanizedDelay::new();
    let mut sched = ClickScheduler::new();
    let mut was_clicking = false;
    let mut phys_was = true; // need a release before the first standalone edge counts
    let mut dbl_down = false; // an injected double-click press is currently held
    let mut ours_down = false; // a click of ours is down: its release gets the release sound

    while sig.running.load(Ordering::Relaxed) {
        let (snap, audio_cfg) = {
            let c = lock_cfg(&cfg);
            (
                if is_left { c.left.clone() } else { c.right.clone() },
                c.audio,
            )
        };

        let suspend = if is_left {
            sig.suspend_left.load(Ordering::Relaxed)
        } else {
            sig.suspend_right.load(Ordering::Relaxed)
        };
        let focus_ok = if snap.only_ingame {
            sig.mc_focused.load(Ordering::Relaxed)
        } else {
            sig.any_focused.load(Ordering::Relaxed)
        };
        // avoid-gui's cursor check only makes sense in-game (cursor hidden in play, shown in
        // menus). in "any window" mode the cursor is always visible so don't let it block.
        let gui_block = snap.avoid_gui && snap.only_ingame && os::cursor_visible();
        // afk mode drops the hold-to-click requirement: once enabled (and gated by focus/suspend/
        // avoid-gui), it clicks on its own. otherwise the physical button must be held.
        let hold = snap.afk || trigger_held(&snap);
        let should = snap.enabled
            && !sig.panic.load(Ordering::Relaxed)
            && !sig.capturing.load(Ordering::Relaxed)
            && !sig.macro_active.load(Ordering::Relaxed)
            && !os::foreground_is_self() // never click into our own window
            && focus_ok
            && !gui_block
            && !suspend
            && hold;
        let clicking_flag = if is_left { &sig.left_clicking } else { &sig.right_clicking };

        if should {
            if !was_clicking {
                sched.reset();
                was_clicking = true;
                clicking_flag.store(true, Ordering::Relaxed);
            }
            let (up_ms, down_ms) = if snap.humanize {
                hd.get_delays(snap.min_cps, snap.max_cps, &mut rng)
            } else {
                fixed_delays(snap.cps)
            };
            let (comp_up, comp_down) = sched.next(up_ms, down_ms);

            os::click_up(is_left);
            if audio_cfg.separate && ours_down {
                play_release(&audio, audio_cfg);
            }
            ours_down = false;
            precise_delay(comp_up, &sig, &snap, !snap.afk);
            if (!snap.afk && !trigger_held(&snap)) || sig.macro_active.load(Ordering::Relaxed) {
                continue; // released mid-cycle (or a macro took over); next loop's else emits the trailing up
            }
            os::click_down(is_left);
            ours_down = true;
            if is_left {
                sig.left_click_seq.fetch_add(1, Ordering::Relaxed);
            }
            play_click(&audio, audio_cfg);
            let mut main_hold = comp_down;
            if snap.double_click {
                // a rapid second click a few ms after the first, nested inside the hold so the
                // cycle rate is unchanged: each press just registers as two clicks.
                // the release has to last long enough for the game to actually see a separate
                // click; a 2-3ms blip gets swallowed and just reads as one held press.
                let dh = rng.range(5, 9) as f64;
                let dg = rng.range(12, 20) as f64;
                precise_delay(dh, &sig, &snap, !snap.afk);
                os::click_up(is_left);
                if audio_cfg.separate {
                    play_release(&audio, audio_cfg);
                }
                precise_delay(dg, &sig, &snap, !snap.afk);
                if (snap.afk || trigger_held(&snap)) && !sig.macro_active.load(Ordering::Relaxed) {
                    os::click_down(is_left);
                    play_click(&audio, audio_cfg);
                }
                main_hold = (comp_down - dh - dg).max(2.0);
            }
            precise_delay(main_hold, &sig, &snap, !snap.afk);
        } else {
            if was_clicking {
                os::click_up(is_left);
                if audio_cfg.separate && ours_down {
                    play_release(&audio, audio_cfg);
                }
                ours_down = false;
                was_clicking = false;
                clicking_flag.store(false, Ordering::Relaxed);
            }
            // double-click with the autoclicker idle: split the user's own press into two so a
            // manual click still reads as two. same gates as clicking, so panic, suspend,
            // only-in-game and avoid-gui all still stop it.
            let dbl = snap.double_click
                && !sig.panic.load(Ordering::Relaxed)
                && !sig.capturing.load(Ordering::Relaxed)
                && !sig.macro_active.load(Ordering::Relaxed)
                && !os::foreground_is_self()
                && focus_ok
                && !gui_block
                && !suspend;
            let phys = os::physical_button_held(is_left);
            if dbl_down && !phys {
                os::click_up(is_left); // never leave an injected press stuck down
                dbl_down = false;
            }
            if dbl && phys && !phys_was {
                // this path doubles a real click, so the wait tracks the physical button rather
                // than a remapped trigger
                let mut phys_snap = snap.clone();
                phys_snap.trigger_vk = 0;
                // let the real press land, then release long enough for the game to register a
                // distinct second click before re-pressing
                precise_delay(rng.range(5, 9) as f64, &sig, &phys_snap, true);
                os::click_up(is_left);
                precise_delay(rng.range(12, 20) as f64, &sig, &phys_snap, true);
                // only re-press if they're still holding, else we'd strand the button down
                if os::physical_button_held(is_left) {
                    os::click_down(is_left);
                    play_click(&audio, audio_cfg);
                    dbl_down = true;
                }
            }
            phys_was = phys;
            thread::sleep(Duration::from_millis(if dbl { 2 } else { 8 }));
        }
    }

    if was_clicking || dbl_down {
        os::click_up(is_left); // don't leave a button stuck down on shutdown
    }
}

// aim-shake while the button is held in-game. own ~100hz loop (not the click rate) so the sine
// path stays smooth. gated the same as clicking.
fn jitter_loop(is_left: bool, sig: Arc<EngineSignals>, cfg: Arc<Mutex<EngineConfig>>) {
    let mut rng = Rng::seeded(if is_left { 0xC17 } else { 0xD29 });
    let mut jit = SmoothJitter::new();
    while sig.running.load(Ordering::Relaxed) {
        let snap = {
            let c = lock_cfg(&cfg);
            if is_left { c.left.clone() } else { c.right.clone() }
        };
        let suspend = if is_left {
            sig.suspend_left.load(Ordering::Relaxed)
        } else {
            sig.suspend_right.load(Ordering::Relaxed)
        };
        let focus_ok = if snap.only_ingame {
            sig.mc_focused.load(Ordering::Relaxed)
        } else {
            sig.any_focused.load(Ordering::Relaxed)
        };
        let gui_block = snap.avoid_gui && snap.only_ingame && os::cursor_visible();
        let active = snap.enabled
            && snap.jitter
            && !sig.panic.load(Ordering::Relaxed)
            && !sig.capturing.load(Ordering::Relaxed)
            && !os::foreground_is_self()
            && focus_ok
            && !gui_block
            && !suspend
            && (snap.afk || trigger_held(&snap));
        if active {
            if let Some((dx, dy)) = jit.next(snap.jitter_intensity, &mut rng) {
                os::jitter_move(dx, dy);
            }
            thread::sleep(Duration::from_millis(10));
        } else {
            jit.reset();
            thread::sleep(Duration::from_millis(16));
        }
    }
}

// blockhit: right after a left attack, tap right click so the sword blocks for a moment, then
// release before the next hit. arsenic does this internally off the target's hurtTime; we can't read
// game state from outside, so we time it from our own attacks instead. delays and the skip chance
// are randomised so it isn't a fixed pattern after every single hit.
fn blockhit_loop(sig: Arc<EngineSignals>, cfg: Arc<Mutex<EngineConfig>>) {
    let mut rng = Rng::seeded(0xB10C);
    let mut last_seq = 0u64;
    let mut phys_was = true;
    let mut blocking = false;
    let mut release_at = Instant::now();
    let mut press_at: Option<Instant> = None;

    while sig.running.load(Ordering::Relaxed) {
        let bh = { lock_cfg(&cfg).blockhit.clone() };
        let focus_ok = if bh.only_ingame {
            sig.mc_focused.load(Ordering::Relaxed)
        } else {
            sig.any_focused.load(Ordering::Relaxed)
        };
        let ok = bh.enabled
            && !sig.panic.load(Ordering::Relaxed)
            && !sig.capturing.load(Ordering::Relaxed)
            && !sig.macro_active.load(Ordering::Relaxed)
            && !os::foreground_is_self()
            && focus_ok;

        let now = Instant::now();
        if blocking && (!ok || now >= release_at) {
            os::click_up(false);
            blocking = false;
        }
        if !ok {
            // stay in sync while idle so re-enabling doesn't fire on a stale edge
            press_at = None;
            phys_was = os::physical_button_held(true);
            last_seq = sig.left_click_seq.load(Ordering::Relaxed);
            thread::sleep(Duration::from_millis(8));
            continue;
        }

        // an attack is either one the clicker fired or, with it idle, a manual press
        let seq = sig.left_click_seq.load(Ordering::Relaxed);
        let phys = os::physical_button_held(true);
        let attacked = seq != last_seq || (phys && !phys_was);
        last_seq = seq;
        phys_was = phys;

        if attacked {
            // always come out of the block for the hit itself, so a hold longer than the click
            // period can't sit on top of the next attack. hold then acts as an upper bound.
            if blocking {
                os::click_up(false);
                blocking = false;
            }
            if press_at.is_none()
                && !os::physical_button_held(false) // don't fight a block they're already holding
                && rng.unit() * 100.0 < bh.chance as f64
            {
                press_at =
                    Some(now + dur_ms(pick(bh.min_delay, bh.max_delay, &mut rng)));
            }
        }
        if let Some(t) = press_at {
            if now >= t {
                os::click_down(false);
                blocking = true;
                release_at = now + dur_ms(pick(bh.min_hold, bh.max_hold, &mut rng));
                press_at = None;
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    if blocking {
        os::click_up(false); // never leave the block stuck down
    }
}

// macros: a trigger press runs the steps once, in order. one runs at a time on this thread, and a
// panic, a capture or the engine stopping cuts it off between steps. key and click holds are
// short and slightly random so the presses don't land on an exact beat.
fn macro_loop(sig: Arc<EngineSignals>, cfg: Arc<Mutex<EngineConfig>>) {
    let mut rng = Rng::seeded(0x3AC0);
    let mut was: Vec<bool> = Vec::new();
    while sig.running.load(Ordering::Relaxed) {
        let macros = { lock_cfg(&cfg).macros.clone() };
        // a held trigger needs a release before it counts, also right after startup or a rebind
        was.resize(macros.len(), true);
        if sig.capturing.load(Ordering::Relaxed) {
            was.iter_mut().for_each(|w| *w = true);
            thread::sleep(Duration::from_millis(10));
            continue;
        }
        for (i, m) in macros.iter().enumerate() {
            let held = m.trigger_vk != 0 && os::key_held(m.trigger_vk);
            let pressed = held && !was[i];
            was[i] = held;
            if !pressed || !m.enabled || sig.panic.load(Ordering::Relaxed) || os::foreground_is_self() {
                continue;
            }
            let focus_ok = if m.only_ingame {
                sig.mc_focused.load(Ordering::Relaxed)
            } else {
                sig.any_focused.load(Ordering::Relaxed)
            };
            if focus_ok {
                run_macro(&m.steps, &sig, &mut rng);
            }
        }
        thread::sleep(Duration::from_millis(4));
    }
}

/// split steps into bursts: the presses that go out together in one game tick. the game reads
/// input once a tick (50 ms) and always handles slot keys before clicks, and only the last slot
/// key of a tick counts, so a burst holds slot and other keys first, then at most one attack and
/// one use. a step that the game would otherwise reorder or merge (a switch after a click, a
/// second slot, the same click again) starts the next burst, a tick later. waits and spams stand
/// on their own.
fn bursts(steps: &[MacroStep]) -> Vec<Vec<MacroStep>> {
    let mut out: Vec<Vec<MacroStep>> = Vec::new();
    let mut cur: Vec<MacroStep> = Vec::new();
    for s in steps {
        let has = |f: &dyn Fn(&MacroStep) -> bool| cur.iter().any(f);
        let click = |x: &MacroStep| matches!(x, MacroStep::Attack | MacroStep::Use);
        let split = match s {
            MacroStep::Wait(..) | MacroStep::Spam { .. } => true,
            MacroStep::Hotbar(vk) => {
                has(&click) || has(&|x: &MacroStep| matches!(x, MacroStep::Hotbar(v) if v != vk))
            }
            MacroStep::Key(vk) => has(&click) || has(&|x: &MacroStep| matches!(x, MacroStep::Key(v) if v == vk)),
            MacroStep::Attack => has(&|x: &MacroStep| *x == MacroStep::Attack),
            MacroStep::Use => has(&|x: &MacroStep| *x == MacroStep::Use),
        };
        if split && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        match s {
            MacroStep::Wait(..) | MacroStep::Spam { .. } => out.push(vec![s.clone()]),
            // the same slot twice in a row is one press
            MacroStep::Hotbar(vk) if cur.contains(&MacroStep::Hotbar(*vk)) => {}
            _ => cur.push(s.clone()),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// presses that belong together (switch, then hit) go out in one call: the same tick, whatever
/// the frame rate. a wait is counted from the previous press, not from its release, and the
/// default waits sit at 60-70 ms, which is never the same tick again and nearly always the next.
/// two bursts with no wait between them are spaced the same way.
fn run_macro(steps: &[MacroStep], sig: &EngineSignals, rng: &mut Rng) {
    let alive = || {
        sig.running.load(Ordering::Relaxed)
            && !sig.panic.load(Ordering::Relaxed)
            && !sig.capturing.load(Ordering::Relaxed)
    };
    let wait_until = |t: Instant| {
        while Instant::now() < t && alive() {
            let left = t.saturating_duration_since(Instant::now());
            if left > Duration::from_millis(2) {
                thread::sleep(Duration::from_millis(1));
            } else {
                std::hint::spin_loop();
            }
        }
    };
    // the clickers back off (their delays bail on this flag) and release their button. a click
    // of theirs after our slot switch would reset the attack cooldown the macro is counting on.
    sig.macro_active.store(true, Ordering::Relaxed);
    let settle = Instant::now() + Duration::from_millis(40);
    while Instant::now() < settle
        && (sig.left_clicking.load(Ordering::Relaxed) || sig.right_clicking.load(Ordering::Relaxed))
    {
        thread::sleep(Duration::from_millis(1));
    }

    let mut last_press: Option<Instant> = None;
    // the previous burst pressed something and no wait has come since
    let mut pressed_since_wait = false;
    for burst in bursts(steps) {
        if !alive() {
            break;
        }
        match &burst[0] {
            MacroStep::Wait(min, max) => {
                let from = last_press.unwrap_or_else(Instant::now);
                wait_until(from + dur_ms(pick(*min, *max, rng)));
                pressed_since_wait = false;
            }
            MacroStep::Spam { count, min, max } => {
                for _ in 0..*count {
                    if !alive() {
                        break;
                    }
                    let gap = pick(*min, *max, rng);
                    if let Some(t) = last_press {
                        wait_until(t + dur_ms(gap));
                    }
                    // held for a good part of the gap, never so long the next press runs into it
                    let hold = rng.range(8, 16).min(((gap * 0.45) as i32).max(3));
                    os::press_many(&[0x01]);
                    last_press = Some(Instant::now());
                    sig.left_click_seq.fetch_add(1, Ordering::Relaxed);
                    thread::sleep(Duration::from_millis(hold as u64));
                    os::release_many(&[0x01]);
                }
                pressed_since_wait = true;
            }
            _ => {
                if pressed_since_wait {
                    // straight after another burst: a tick later, so the game sees them in order
                    if let Some(t) = last_press {
                        wait_until(t + dur_ms(pick(60.0, 70.0, rng)));
                    }
                }
                let vks: Vec<i32> = burst
                    .iter()
                    .filter_map(|s| match s {
                        MacroStep::Hotbar(vk) | MacroStep::Key(vk) => Some(*vk),
                        MacroStep::Attack => Some(0x01),
                        MacroStep::Use => Some(0x02),
                        _ => None,
                    })
                    .filter(|vk| *vk != 0)
                    .collect();
                if vks.is_empty() {
                    continue;
                }
                if vks.contains(&0x01) && !vks.contains(&0x02) && os::button_down(false) {
                    // attacks are dropped while an item is in use, and a right click let go in the
                    // same tick still counts as in use for that tick: release it first and give
                    // the game a tick to notice. the hand or blockhit may have been holding it.
                    os::release_many(&[0x02]);
                    wait_until(Instant::now() + dur_ms(pick(60.0, 70.0, rng)));
                    if !alive() {
                        break;
                    }
                }
                os::press_many(&vks);
                last_press = Some(Instant::now());
                pressed_since_wait = true;
                if vks.contains(&0x01) {
                    sig.left_click_seq.fetch_add(1, Ordering::Relaxed);
                }
                thread::sleep(Duration::from_millis(rng.range(12, 24) as u64));
                os::release_many(&vks);
            }
        }
    }
    sig.macro_active.store(false, Ordering::Relaxed);
}

// scroll wheel clicker: a notch of the wheel owes a click (or a fraction or several, per
// "notches per click"), paid out no faster than max cps. owed clicks are forgotten when the wheel
// turns the other way or sits still for 300 ms, so a flick never keeps clicking on its own. the
// hook can swallow the wheel at the same time so the game never sees it change the hotbar slot.
fn wheel_loop(sig: Arc<EngineSignals>, cfg: Arc<Mutex<EngineConfig>>, audio: Option<crate::audio::AudioHandle>) {
    let mut rng = Rng::seeded(0x5C70);
    let mut acc: i32 = 0; // wheel units toward the next click, signed by direction
    let mut owed: u32 = 0;
    let mut owed_left = true;
    let mut last_notch = Instant::now();
    let mut next_ok = Instant::now();
    let mut down: Option<bool> = None; // a press of ours held right now, by button
    let mut release_at = Instant::now();

    while sig.running.load(Ordering::Relaxed) {
        let (w, audio_cfg) = {
            let c = lock_cfg(&cfg);
            (c.wheel.clone(), c.audio)
        };
        let focus_ok = if w.only_ingame {
            sig.mc_focused.load(Ordering::Relaxed)
        } else {
            sig.any_focused.load(Ordering::Relaxed)
        };
        // in a menu the wheel is the game's again, scroll clicker or disabler alike
        let in_play = !(w.avoid_gui && w.only_ingame && os::cursor_visible());
        let base = !sig.panic.load(Ordering::Relaxed)
            && !sig.capturing.load(Ordering::Relaxed)
            && !os::foreground_is_self()
            && focus_ok
            && in_play;
        let active = w.enabled && base && !sig.macro_active.load(Ordering::Relaxed);
        // the disabler only ever takes the wheel away from the game itself, never from other apps
        let disable = w.disabler
            && !sig.panic.load(Ordering::Relaxed)
            && !sig.capturing.load(Ordering::Relaxed)
            && sig.mc_focused.load(Ordering::Relaxed)
            && !os::cursor_visible();
        // the wheel is the clicker's while it runs: if the game saw it too, every notch would also
        // change the hotbar slot
        os::set_wheel_block(active || disable, sig.mc_bedrock.load(Ordering::Relaxed));

        let delta = os::take_wheel();
        let now = Instant::now();
        if let Some(left) = down {
            if now >= release_at {
                os::click_up(left);
                if audio_cfg.separate {
                    play_release(&audio, audio_cfg);
                }
                down = None;
            }
        }
        if !active {
            acc = 0;
            owed = 0;
            thread::sleep(Duration::from_millis(8));
            continue;
        }
        if delta != 0 {
            let wanted = match w.direction {
                WheelDir::Both => true,
                WheelDir::Down => delta < 0,
                WheelDir::Up => delta > 0,
            };
            if wanted {
                if acc != 0 && (acc > 0) != (delta > 0) {
                    acc = 0; // turned the other way: start over
                    owed = 0;
                }
                acc += delta;
                let per = (w.per_click.clamp(0.25, 4.0) * 120.0).round() as i32;
                let n = acc.abs() / per;
                if n > 0 {
                    acc -= n * per * acc.signum();
                    let left = match w.click {
                        WheelClick::Attack => true,
                        WheelClick::Use => false,
                        WheelClick::ByDirection => (delta < 0) == w.down_attacks,
                    };
                    if owed > 0 && left != owed_left {
                        owed = 0;
                    }
                    owed_left = left;
                    // a quick spin can't bank more than a moment's worth of clicks
                    let cap = 3.max(2 * (120.0 / w.per_click.max(0.25)).ceil() as u32);
                    owed = (owed + n as u32).min(cap);
                }
                last_notch = now;
            }
        }
        if owed > 0 && now.duration_since(last_notch) > Duration::from_millis(300) {
            owed = 0;
            acc = 0;
        }
        if owed > 0 && down.is_none() && now >= next_ok {
            os::click_down(owed_left);
            if owed_left {
                sig.left_click_seq.fetch_add(1, Ordering::Relaxed);
            }
            play_click(&audio, audio_cfg);
            down = Some(owed_left);
            release_at = now + dur_ms(rng.range(6, 14) as f64);
            next_ok = now + dur_ms(1000.0 / w.max_cps.clamp(1.0, 60.0) as f64);
            owed -= 1;
        }
        thread::sleep(Duration::from_millis(1));
    }
    if let Some(left) = down {
        os::click_up(left);
    }
    os::set_wheel_block(false, false);
}

/// the game's movement keys as vks, forward, back, left, right: the running java minecraft's own
/// binds when its options.txt says, else wasd
fn movement_vks() -> [u16; 4] {
    let mut keys = [0x57, 0x53, 0x41, 0x44];
    let binds = os::running_java().and_then(|j| crate::macros::movement_from_options(&j.game_dir.join("options.txt")));
    for (i, k) in binds.into_iter().flatten().enumerate() {
        let vk = k.as_deref().map(vk_from_name).unwrap_or(0);
        // keyboard keys only: snaptap can't stand between two mouse buttons
        if vk > 0x06 && vk < 0x100 {
            keys[i] = vk as u16;
        }
    }
    keys
}

/// which recording a key gets: the spacebar its own, the long keys theirs (as citron java has it)
fn key_size(vk: u16) -> usize {
    match vk {
        0x20 => crate::audio::SPACE,
        0x0D | 0x08 | 0x10 | 0xA0 | 0xA1 | 0x6B | 0x60 => crate::audio::WIDE,
        _ => crate::audio::KEY,
    }
}

/// where a key sits in the board's spread of pitches, -1..1, the same every time (citron java's
/// keyOffset), so each key sounds a little different from the next like on a real keyboard
fn key_offset(vk: u16) -> f32 {
    let mut h = (vk as u32).wrapping_mul(0x9E37_79B9);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 32767.5 - 1.0
}

/// what keyboard sounds remembers about each key
struct KeyState {
    /// its press sounded, so its release may
    down: [bool; 256],
    down_at: [Option<Instant>; 256],
    /// when a macro last tapped it
    tapped: [Option<Instant>; 256],
}

/// keyboard sounds and snaptap: both read the keyboard hook. snaptap is switched on in the hook
/// only while the game has the keys (and not in a menu, if asked), so it never changes typing
/// anywhere else.
fn keys_loop(sig: Arc<EngineSignals>, cfg: Arc<Mutex<EngineConfig>>, audio: Option<crate::audio::AudioHandle>) {
    let rx = os::key_events();
    let mut ks = KeyState { down: [false; 256], down_at: [None; 256], tapped: [None; 256] };
    let mut snap_live: (u8, [u16; 4]) = (0, [0; 4]);
    let mut move_keys = [0x57u16, 0x53, 0x41, 0x44];
    let mut keys_read: Option<Instant> = None;
    while sig.running.load(Ordering::Relaxed) {
        let (sounds, st) = {
            let c = lock_cfg(&cfg);
            (c.key_sounds, c.snaptap)
        };
        let mc = sig.mc_focused.load(Ordering::Relaxed);
        let menu = os::cursor_visible();

        // snaptap: the binds are read again every few seconds, so a change in the game's controls
        // reaches it without a restart
        if st.enabled && mc && keys_read.is_none_or(|t| t.elapsed() > Duration::from_secs(4)) {
            move_keys = movement_vks();
            keys_read = Some(Instant::now());
        }
        let live = st.enabled
            && mc
            && !(st.avoid_gui && menu)
            && !sig.panic.load(Ordering::Relaxed)
            && !sig.capturing.load(Ordering::Relaxed);
        let pairs = match st.keys {
            SnapKeys::Both => 0b11,
            SnapKeys::ForwardBack => 0b01,
            SnapKeys::LeftRight => 0b10,
        };
        let want = if live { (pairs, move_keys) } else { (0, move_keys) };
        if want.0 != snap_live.0 || (want.0 != 0 && want.1 != snap_live.1) {
            os::set_snaptap(want.0, want.1);
            snap_live = want;
        }

        let Some(rx) = rx.as_ref() else {
            thread::sleep(Duration::from_millis(20));
            continue;
        };
        let first = match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(ev) => ev,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        };
        for ev in std::iter::once(first).chain(rx.try_iter()) {
            key_sound(ev, &sounds, mc, menu, &mut ks, &audio);
        }
    }
    os::set_snaptap(0, [0; 4]);
}

/// one key's sound, as citron java plays them: a held key repeating makes no sound, a release
/// sounds only if its press did, and a key a macro taps comes back up after about as long as a
/// finger keeps it down, however fast its release really followed
fn key_sound(ev: os::KeyEvent, s: &KeySoundsSnap, mc: bool, menu: bool, ks: &mut KeyState, audio: &Option<crate::audio::AudioHandle>) {
    let vk = ev.vk as usize;
    if vk == 0 || vk >= 256 || ev.from == os::KeyFrom::SnapTap {
        return;
    }
    let now = Instant::now();
    if ev.down {
        if ks.down[vk] {
            return;
        }
        let ours = ev.from == os::KeyFrom::Citron;
        if !s.enabled || !mc || (ours && !s.macro_keys) || (!ours && menu && !s.menus) {
            return;
        }
        if ours {
            // a burst of taps of one key sounds once
            if ks.tapped[vk].is_some_and(|t| now.duration_since(t) < Duration::from_millis(30)) {
                return;
            }
            ks.tapped[vk] = Some(now);
        }
        ks.down[vk] = true;
        ks.down_at[vk] = Some(now);
        play_key(audio, s, ev.vk, false, Duration::ZERO);
    } else {
        if !ks.down[vk] {
            return;
        }
        ks.down[vk] = false;
        if !s.enabled || !s.release {
            return;
        }
        let held = ks.down_at[vk].map(|t| now.duration_since(t)).unwrap_or(Duration::MAX);
        let delay = if held < Duration::from_millis(40) {
            Duration::from_millis(45 + (crate::audio::rand_unit() * 45.0) as u64).saturating_sub(held)
        } else {
            Duration::ZERO
        };
        play_key(audio, s, ev.vk, true, delay);
    }
}

fn play_key(audio: &Option<crate::audio::AudioHandle>, s: &KeySoundsSnap, vk: u16, release: bool, delay: Duration) {
    let Some(a) = audio else { return };
    // each key its own pitch within 4%, and every press a touch more
    let jitter = (crate::audio::rand_unit() - 0.5) * 0.6;
    let speed = 1.0 + 0.04 * (key_offset(vk) + jitter);
    let key = crate::audio::KeyParams { board: s.board, size: key_size(vk), release, volume: s.volume, speed };
    a.play_key(key, delay);
}

/// uniform pick between two ms bounds, in either order
fn pick(a: f32, b: f32, rng: &mut Rng) -> f64 {
    let (lo, hi) = (a.min(b) as f64, a.max(b) as f64);
    lo + rng.unit() * (hi - lo)
}

fn play_click(audio: &Option<crate::audio::AudioHandle>, cfg: AudioConfig) {
    if let (Some(a), true) = (audio, cfg.enabled) {
        a.play(click_params(cfg));
    }
}

/// the button coming back up, with "separate press and release"
fn play_release(audio: &Option<crate::audio::AudioHandle>, cfg: AudioConfig) {
    if let (Some(a), true) = (audio, cfg.enabled) {
        a.play_release(click_params(cfg));
    }
}

fn click_params(cfg: AudioConfig) -> crate::audio::PlayParams {
    let speed = if cfg.pitch_var { crate::audio::pitch_jitter() } else { 1.0 };
    crate::audio::PlayParams { volume: cfg.volume, speed }
}

/// the two left presses of a priming gesture have to land this close together
const PRIME_WINDOW: Duration = Duration::from_millis(400);

/// double-click detector for priming. two presses inside PRIME_WINDOW fire once, and the pair is
/// consumed, so a third press starts a new double instead of toggling straight back.
struct PrimeGesture {
    first: Option<Instant>,
}

impl PrimeGesture {
    fn reset(&mut self) {
        self.first = None;
    }

    fn press(&mut self, now: Instant) -> bool {
        match self.first {
            Some(t) if now.duration_since(t) <= PRIME_WINDOW => {
                self.first = None;
                true
            }
            _ => {
                self.first = Some(now);
                false
            }
        }
    }
}

fn key_poll_loop(
    sig: Arc<EngineSignals>,
    cfg: Arc<Mutex<EngineConfig>>,
    tx: Sender<ToggleReq>,
    ctx: egui::Context,
) {
    let mut left_was = true; // need a release before the first edge counts
    let mut right_was = true;
    let mut panic_was = true;
    let mut taskbar_was = true;
    let mut blockhit_was = true;
    let mut wheel_was = true;
    let mut snap_was = true;
    let mut prime_lmb_was = true; // physical left, for press edges
    let mut prime = PrimeGesture { first: None };
    let mut last_focus = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(Instant::now);

    while sig.running.load(Ordering::Relaxed) {
        // while a rebind is armed, don't toggle/suspend on the bound key. holding *_was true means
        // the still-held key needs a release before it fires.
        if sig.capturing.load(Ordering::Relaxed) {
            left_was = true;
            right_was = true;
            panic_was = true;
            taskbar_was = true;
            blockhit_was = true;
            wheel_was = true;
            snap_was = true;
            prime_lmb_was = true;
            prime.reset();
            sig.suspend_left.store(false, Ordering::Relaxed);
            sig.suspend_right.store(false, Ordering::Relaxed);
            os::set_capture(false, false);
            thread::sleep(Duration::from_millis(10));
            continue;
        }

        let snap = { lock_cfg(&cfg).clone() };

        sig.suspend_left.store(
            snap.left.suspend_vk != 0 && os::key_held(snap.left.suspend_vk),
            Ordering::Relaxed,
        );
        sig.suspend_right.store(
            snap.right.suspend_vk != 0 && os::key_held(snap.right.suspend_vk),
            Ordering::Relaxed,
        );

        // linux: grab the physical mouse while a hold-mode clicker is enabled so the held button
        // can't mask injected clicks under wayland. afk mode holds nothing, so it doesn't grab.
        let panicking = sig.panic.load(Ordering::Relaxed);
        os::set_capture(
            snap.left.enabled && !snap.left.afk && !panicking,
            snap.right.enabled && !snap.right.afk && !panicking,
        );

        // flip the live config here so the clicker stops/starts instantly, without waiting on a ui
        // frame: citron is usually occluded behind the game where request_repaint may not paint, so
        // a toggle-off sometimes didn't take. the ToggleReq just syncs the ui widget.
        edge(snap.left.hotkey_vk, &mut left_was, || {
            lock_cfg(&cfg).left.enabled ^= true;
            let _ = tx.send(ToggleReq::Left);
            ctx.request_repaint();
        });
        edge(snap.right.hotkey_vk, &mut right_was, || {
            lock_cfg(&cfg).right.enabled ^= true;
            let _ = tx.send(ToggleReq::Right);
            ctx.request_repaint();
        });
        edge(snap.blockhit.hotkey_vk, &mut blockhit_was, || {
            lock_cfg(&cfg).blockhit.enabled ^= true;
            let _ = tx.send(ToggleReq::BlockHit);
            ctx.request_repaint();
        });
        edge(snap.wheel.hotkey_vk, &mut wheel_was, || {
            lock_cfg(&cfg).wheel.enabled ^= true;
            let _ = tx.send(ToggleReq::Wheel);
            ctx.request_repaint();
        });
        edge(snap.snaptap.hotkey_vk, &mut snap_was, || {
            lock_cfg(&cfg).snaptap.enabled ^= true;
            let _ = tx.send(ToggleReq::SnapTap);
            ctx.request_repaint();
        });

        // priming: hold right and double-click left to arm or disarm the right clicker, as an
        // alternative to its hotkey. edges come from the physical hook state, so our own injected
        // clicks never count toward the double.
        let lmb = os::physical_button_held(true);
        let lmb_edge = lmb && !prime_lmb_was;
        prime_lmb_was = lmb;
        let right_focus = if snap.right.only_ingame {
            sig.mc_focused.load(Ordering::Relaxed)
        } else {
            sig.any_focused.load(Ordering::Relaxed)
        };
        if snap.right.priming
            && !sig.panic.load(Ordering::Relaxed)
            && right_focus
            && !os::foreground_is_self()
            && os::physical_button_held(false)
        {
            if lmb_edge && prime.press(Instant::now()) {
                lock_cfg(&cfg).right.enabled ^= true;
                let _ = tx.send(ToggleReq::Right);
                ctx.request_repaint();
            }
        } else {
            prime.reset();
        }
        if snap.panic_vk != 0 {
            let p = os::key_held(snap.panic_vk);
            if p && !panic_was {
                sig.panic.store(true, Ordering::Relaxed);
                crate::log_event("panic key pressed, quitting");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close); // panic = quit
                ctx.request_repaint();
            }
            panic_was = p;
        }

        // edge-toggle the shared flag and apply straight to the window here (must work while the
        // game is focused and our ui isn't repainting, like the clicker toggle).
        if snap.taskbar_vk != 0 {
            let p = os::key_held(snap.taskbar_vk);
            if p && !taskbar_was {
                let now = !sig.taskbar_hidden.load(Ordering::Relaxed);
                sig.taskbar_hidden.store(now, Ordering::Relaxed);
                os::set_taskbar_hidden(now);
                ctx.request_repaint();
            }
            taskbar_was = p;
        } else {
            taskbar_was = true;
        }

        if last_focus.elapsed() >= Duration::from_millis(150) {
            let mc = os::is_minecraft_active();
            sig.mc_focused.store(mc, Ordering::Relaxed);
            sig.mc_bedrock.store(mc && os::bedrock_active(), Ordering::Relaxed);
            let label = os::minecraft_label();
            sig.mc_running.store(label.is_some(), Ordering::Relaxed);
            if let Ok(mut l) = sig.mc_label.lock() {
                let label = label.unwrap_or_default();
                if *l != label {
                    *l = label;
                }
            }
            sig.any_focused
                .store(os::any_window_focused(), Ordering::Relaxed);
            last_focus = Instant::now();
        }

        thread::sleep(Duration::from_millis(10));
    }
}

fn edge(vk: i32, was: &mut bool, on_press: impl FnOnce()) {
    if vk == 0 {
        *was = true;
        return;
    }
    let p = os::key_held(vk);
    if p && !*was {
        on_press();
    }
    *was = p;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bursts_keep_the_order_the_game_would_lose() {
        use MacroStep::*;
        let (s1, s2, s3) = (Hotbar(0x31), Hotbar(0x32), Hotbar(0x33));
        // stun slam: switch+hit, wait, switch+hit, wait, switch
        let b = bursts(&[s2.clone(), Attack, Wait(60.0, 70.0), s3.clone(), Attack, Wait(100.0, 100.0), s1.clone()]);
        assert_eq!(b.len(), 5);
        assert_eq!(b[0], vec![s2.clone(), Attack]);
        assert_eq!(b[2], vec![s3.clone(), Attack]);
        // a hit then a switch: the game would switch first inside one tick
        assert_eq!(bursts(&[Attack, s2.clone()]), vec![vec![Attack], vec![s2.clone()]]);
        // two different slots: only the higher one would count in one tick
        assert_eq!(bursts(&[s3.clone(), s1.clone()]), vec![vec![s3.clone()], vec![s1.clone()]]);
        // the same slot twice is one press; two attacks are two ticks
        assert_eq!(bursts(&[s1.clone(), s1.clone(), Attack, Attack]), vec![vec![s1.clone(), Attack], vec![Attack]]);
        // attack and use can share a tick; a key after a click can't
        assert_eq!(bursts(&[Attack, Use, Key(0x20)]), vec![vec![Attack, Use], vec![Key(0x20)]]);
    }

    #[test]
    fn priming_needs_two_presses_inside_the_window() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut g = PrimeGesture { first: None };
        assert!(!g.press(t0));
        assert!(g.press(t0 + ms(200)));
        // the pair is consumed, so the next press starts over instead of toggling back
        assert!(!g.press(t0 + ms(300)));

        let mut g = PrimeGesture { first: None };
        assert!(!g.press(t0));
        assert!(!g.press(t0 + ms(600)), "too slow to count as a double");
        assert!(g.press(t0 + ms(700)), "the late press becomes the new first");

        let mut g = PrimeGesture { first: None };
        assert!(!g.press(t0));
        g.reset();
        assert!(!g.press(t0 + ms(100)), "letting go of right in between cancels the first press");
    }
}
