//! linux input backend. synthetic clicks + motion go through a uinput virtual mouse; the physical
//! mouse button and keyboard keys are read from evdev. both sit below the display server, so this
//! works on x11 AND wayland (unlike XTest, which wayland blocks).
//!
//! needs read/write on /dev/input/* and /dev/uinput — add the user to the `input` group
//! (`sudo usermod -aG input $USER`, then re-login) or run as root. without it the readers/uinput
//! silently fail and the clicker just won't do anything.
//!
//! window-aware features aren't here yet: there's no portable way to read the focused window on
//! wayland, so only-in-game, avoid-gui and the mc badge are effectively no-ops on linux (the
//! clicker runs on whatever's focused while you hold the button).

use evdev::{
    AttributeSet, Device, EventType, InputEvent, InputEventKind, Key, RelativeAxisType,
    uinput::{VirtualDevice, VirtualDeviceBuilder},
};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;

static UINPUT: Mutex<Option<VirtualDevice>> = Mutex::new(None);
static PHYS_LMB: AtomicBool = AtomicBool::new(false);
static PHYS_RMB: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
// evdev codes of keys/buttons (other than left/right) currently held down
static HELD: Mutex<Vec<u16>> = Mutex::new(Vec::new());

pub fn begin_timer_period() {}
pub fn small_icon_px() -> u32 {
    24
}
// no equivalent under x11/wayland yet; the ui-side toggles still work, they just no-op here.
pub fn set_screen_capture_excluded(_excluded: bool) {}
pub fn set_taskbar_hidden(_hidden: bool) {}

/// create the virtual mouse and spawn a reader thread per physical input device. returns 0 (the
/// windows backend returns a thread id here; linux doesn't need one).
pub fn start_input_hook() -> u32 {
    RUNNING.store(true, Ordering::SeqCst);

    // grab the physical devices BEFORE creating our virtual one, so the readers never read our own
    // synthetic events (no feedback loop).
    let devices: Vec<Device> = evdev::enumerate()
        .map(|(_, d)| d)
        .filter(|d| {
            d.supported_keys().is_some_and(|k| {
                k.contains(Key::BTN_LEFT) || k.contains(Key::KEY_SPACE) || k.contains(Key::KEY_A)
            })
        })
        .collect();

    *UINPUT.lock().unwrap() = build_virtual_mouse().ok();

    for dev in devices {
        thread::spawn(move || reader_loop(dev));
    }
    0
}

pub fn stop_input_hook(_tid: u32) {
    RUNNING.store(false, Ordering::SeqCst);
}

fn build_virtual_mouse() -> io::Result<VirtualDevice> {
    let mut keys = AttributeSet::<Key>::new();
    keys.insert(Key::BTN_LEFT);
    keys.insert(Key::BTN_RIGHT);
    keys.insert(Key::BTN_MIDDLE);
    let mut rel = AttributeSet::<RelativeAxisType>::new();
    rel.insert(RelativeAxisType::REL_X);
    rel.insert(RelativeAxisType::REL_Y);
    VirtualDeviceBuilder::new()?
        .name("Citron v2 Virtual Mouse")
        .with_keys(&keys)?
        .with_relative_axes(&rel)?
        .build()
}

fn reader_loop(mut dev: Device) {
    while RUNNING.load(Ordering::SeqCst) {
        let events = match dev.fetch_events() {
            Ok(e) => e,
            Err(_) => {
                thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }
        };
        for ev in events {
            if let InputEventKind::Key(key) = ev.kind() {
                let down = ev.value() != 0; // 1 press, 2 autorepeat, 0 release
                match key {
                    Key::BTN_LEFT => PHYS_LMB.store(down, Ordering::SeqCst),
                    Key::BTN_RIGHT => PHYS_RMB.store(down, Ordering::SeqCst),
                    other => {
                        let code = other.code();
                        let mut held = HELD.lock().unwrap();
                        if down {
                            if !held.contains(&code) {
                                held.push(code);
                            }
                        } else {
                            held.retain(|&c| c != code);
                        }
                    }
                }
            }
        }
    }
}

pub fn physical_button_held(is_left: bool) -> bool {
    if is_left {
        PHYS_LMB.load(Ordering::SeqCst)
    } else {
        PHYS_RMB.load(Ordering::SeqCst)
    }
}

fn emit(events: &[InputEvent]) {
    if let Some(dev) = UINPUT.lock().unwrap().as_mut() {
        let _ = dev.emit(events);
    }
}

pub fn click_down(is_left: bool) {
    let btn = if is_left { Key::BTN_LEFT } else { Key::BTN_RIGHT };
    emit(&[InputEvent::new(EventType::KEY, btn.code(), 1)]);
}

pub fn click_up(is_left: bool) {
    let btn = if is_left { Key::BTN_LEFT } else { Key::BTN_RIGHT };
    emit(&[InputEvent::new(EventType::KEY, btn.code(), 0)]);
}

pub fn jitter_move(dx: i32, dy: i32) {
    emit(&[
        InputEvent::new(EventType::RELATIVE, RelativeAxisType::REL_X.0, dx),
        InputEvent::new(EventType::RELATIVE, RelativeAxisType::REL_Y.0, dy),
    ]);
}

pub fn key_held(vk: i32) -> bool {
    match vk {
        0 => return false,
        0x01 => return physical_button_held(true),
        0x02 => return physical_button_held(false),
        _ => {}
    }
    let code = match vk_to_evdev(vk) {
        Some(c) => c,
        None => return false,
    };
    HELD.lock().unwrap().contains(&code)
}

/// map a windows virtual-key code (what the ui stores) to an evdev key code.
fn vk_to_evdev(vk: i32) -> Option<u16> {
    use evdev::Key as K;
    let k = match vk {
        0x04 => K::BTN_MIDDLE,
        0x05 => K::BTN_SIDE,  // mouse 4
        0x06 => K::BTN_EXTRA, // mouse 5
        0x08 => K::KEY_BACKSPACE,
        0x09 => K::KEY_TAB,
        0x0D => K::KEY_ENTER,
        0x10 => K::KEY_LEFTSHIFT,
        0x11 => K::KEY_LEFTCTRL,
        0x12 => K::KEY_LEFTALT,
        0x14 => K::KEY_CAPSLOCK,
        0x1B => K::KEY_ESC,
        0x20 => K::KEY_SPACE,
        0x30 => K::KEY_0,
        0x31 => K::KEY_1,
        0x32 => K::KEY_2,
        0x33 => K::KEY_3,
        0x34 => K::KEY_4,
        0x35 => K::KEY_5,
        0x36 => K::KEY_6,
        0x37 => K::KEY_7,
        0x38 => K::KEY_8,
        0x39 => K::KEY_9,
        0x41 => K::KEY_A,
        0x42 => K::KEY_B,
        0x43 => K::KEY_C,
        0x44 => K::KEY_D,
        0x45 => K::KEY_E,
        0x46 => K::KEY_F,
        0x47 => K::KEY_G,
        0x48 => K::KEY_H,
        0x49 => K::KEY_I,
        0x4A => K::KEY_J,
        0x4B => K::KEY_K,
        0x4C => K::KEY_L,
        0x4D => K::KEY_M,
        0x4E => K::KEY_N,
        0x4F => K::KEY_O,
        0x50 => K::KEY_P,
        0x51 => K::KEY_Q,
        0x52 => K::KEY_R,
        0x53 => K::KEY_S,
        0x54 => K::KEY_T,
        0x55 => K::KEY_U,
        0x56 => K::KEY_V,
        0x57 => K::KEY_W,
        0x58 => K::KEY_X,
        0x59 => K::KEY_Y,
        0x5A => K::KEY_Z,
        0x70 => K::KEY_F1,
        0x71 => K::KEY_F2,
        0x72 => K::KEY_F3,
        0x73 => K::KEY_F4,
        0x74 => K::KEY_F5,
        0x75 => K::KEY_F6,
        0x76 => K::KEY_F7,
        0x77 => K::KEY_F8,
        0x78 => K::KEY_F9,
        0x79 => K::KEY_F10,
        0x7A => K::KEY_F11,
        0x7B => K::KEY_F12,
        _ => return None,
    };
    Some(k.code())
}

// no portable focused-window query on wayland, so these stay permissive: the clicker isn't gated
// off and the badge isn't stuck waiting.
pub fn cursor_visible() -> bool {
    false
}
pub fn any_window_focused() -> bool {
    true
}
pub fn is_minecraft_active() -> bool {
    true
}
pub fn is_minecraft_running() -> bool {
    true
}
pub fn foreground_is_self() -> bool {
    false
}

/// add/remove a freedesktop autostart entry (~/.config/autostart/citron-v2.desktop)
pub fn set_autostart(enabled: bool) {
    let home = match std::env::var_os("HOME") {
        Some(h) => h,
        None => return,
    };
    let dir = std::path::Path::new(&home).join(".config/autostart");
    let file = dir.join("citron-v2.desktop");
    if enabled {
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(exe) = std::env::current_exe() {
            let entry = format!(
                "[Desktop Entry]\nType=Application\nName=Citron v2\nExec=\"{}\"\nX-GNOME-Autostart-enabled=true\n",
                exe.display()
            );
            let _ = std::fs::write(&file, entry);
        }
    } else {
        let _ = std::fs::remove_file(&file);
    }
}

// single-instance + tray restore aren't wired up on linux yet
pub fn acquire_single_instance() -> bool {
    true
}
pub fn focus_existing_window() {}
