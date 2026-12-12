//! windows input backend: sendinput clicks, a wh_mouse_ll hook for physical-hold detection, plus
//! mc/foreground detection.

use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::thread;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::Media::timeBeginPeriod;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, GetCurrentProcessId, OpenEventW, SetEvent, WaitForSingleObject, GetCurrentThread, GetCurrentThreadId, OpenProcess, SetThreadPriority,
    THREAD_PRIORITY_TIME_CRITICAL,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MAPVK_VK_TO_VSC, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, MapVirtualKeyW,
    SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, CallNextHookEx, DispatchMessageW, EnumWindows,
    GetClassNameW, GetPropW, InternalGetWindowText, SetPropW, GetCursorInfo, GetForegroundWindow, GetMessageW, GetSystemMetrics,
    GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, KBDLLHOOKSTRUCT, LLKHF_EXTENDED,
    LLKHF_INJECTED, LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, PostThreadMessageW, SM_CXSMICON, SW_RESTORE,
    SetForegroundWindow, SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL, WM_QUIT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongW, SW_HIDE, SW_SHOW, SetWindowDisplayAffinity, SetWindowLongW,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

static PHYS_LMB: AtomicBool = AtomicBool::new(false);
static PHYS_RMB: AtomicBool = AtomicBool::new(false);
static HOOK_INSTALLED: AtomicBool = AtomicBool::new(false);
static SEND_LOCK: Mutex<()> = Mutex::new(());
/// wheel units turned since the engine last looked (120 per notch on most mice, away = positive)
static WHEEL_ACC: AtomicI32 = AtomicI32::new(0);
/// while set, wheel events stop at the hook and never reach the game
static WHEEL_BLOCK: AtomicBool = AtomicBool::new(false);
/// what citron puts in the extra info of the keys it presses, so the keyboard hook can tell its
/// own presses from yours
const CITRON_MARK: usize = 0xC17C_11C4;
/// the same for the presses snaptap makes when it lets a held key go or presses it again
const SNAP_MARK: usize = 0xC17C_5AB0;
/// where the keyboard hook sends what it sees (keyboard sounds read it)
static KEY_TX: OnceLock<mpsc::SyncSender<super::KeyEvent>> = OnceLock::new();
/// snaptap's pairs: bit 0 forward and back, bit 1 left and right. 0 while it's off
static SNAP_PAIRS: AtomicU8 = AtomicU8::new(0);
/// preview testing only: snaptap also takes keys another program types (not our own), so a test
/// can drive it, and runs in any window
static TEST_INPUT: AtomicBool = AtomicBool::new(false);
/// snaptap's keys and what it did with them. only the hook thread and set_snaptap touch it, never
/// for longer than a few instructions
static SNAP: Mutex<super::snaptap::SnapState> = Mutex::new(super::snaptap::SnapState::new());

/// input the hooks want sent. a hook must never call SendInput itself: the injected event has to
/// pass the same hooks, and once that wait hung the hook thread and every other program's
/// SendInput with it, for good. so the hooks hand it to the injector thread and return at once.
enum Inject {
    Key((u16, bool), bool),
}
static INJECT_TX: OnceLock<mpsc::SyncSender<Inject>> = OnceLock::new();

/// queue input for the injector thread. never waits: a full queue drops it
fn inject(what: Inject) {
    if let Some(tx) = INJECT_TX.get() {
        let _ = tx.try_send(what);
    }
}

/// the injector thread, started once with the first hook. it sends what the hooks queued, right
/// away and ahead of the click threads
fn start_injector() {
    if INJECT_TX.get().is_some() {
        return;
    }
    let (tx, rx) = mpsc::sync_channel::<Inject>(256);
    if INJECT_TX.set(tx).is_err() {
        return;
    }
    thread::spawn(move || {
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }
        while let Ok(what) = rx.recv() {
            match what {
                Inject::Key(sc, up) => snap_send(sc, up),
            }
        }
    });
}

pub fn begin_timer_period() {
    // 1ms timer res so sleep(1) is tight enough to only spin the last ~2ms of a cycle
    unsafe {
        timeBeginPeriod(1);
    }
}

// linux-only: grabbing the physical mouse to unmask injected clicks. windows doesn't need it.
pub fn set_capture(_left: bool, _right: bool) {}

/// tray icon size for the current dpi (16px @ 100%, 24 @ 150%). render at exactly this so the
/// shell draws it 1:1 instead of rescaling.
pub fn small_icon_px() -> u32 {
    let s = unsafe { GetSystemMetrics(SM_CXSMICON) };
    if s <= 0 { 16 } else { s as u32 }
}

/// low-level mouse hook. runs on the pump thread, must never block/alloc/panic. only physical
/// (non-injected) events touch the flags so our own clicks don't feed back. the wheel is counted
/// here too, and swallowed (a nonzero return ends the hook chain) while the engine asks for it.
unsafe extern "system" fn ll_mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        if wparam as u32 == WM_MOUSEWHEEL {
            // the wheel counts whoever turned it: mouse software (smooth scrolling, remapped
            // buttons) sends its wheel as injected input, which would otherwise slip past the
            // clicker and the block and change the hotbar slot.
            // the high word is a signed delta: +120 per notch away, -120 toward you
            let delta = (info.mouseData >> 16) as u16 as i16 as i32;
            WHEEL_ACC.fetch_add(delta, Ordering::Relaxed);
            if WHEEL_BLOCK.load(Ordering::Relaxed) {
                // swallowing it keeps the window's wheel message from java. bedrock 1.26 reads the
                // wheel through GameInput, which no hook reaches and which ignores input sent by
                // other programs, so there nothing from outside the game can keep it
                return 1;
            }
        } else if info.flags & LLMHF_INJECTED == 0 {
            match wparam as u32 {
                WM_LBUTTONDOWN => PHYS_LMB.store(true, Ordering::Relaxed),
                WM_LBUTTONUP => PHYS_LMB.store(false, Ordering::Relaxed),
                WM_RBUTTONDOWN => PHYS_RMB.store(true, Ordering::Relaxed),
                WM_RBUTTONUP => PHYS_RMB.store(false, Ordering::Relaxed),
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

/// low-level keyboard hook, on the same pump thread as the mouse one. tells keyboard sounds about
/// every key, and runs snaptap, which can swallow a key and press or lift its opposite.
unsafe extern "system" fn ll_key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam != 0 {
        let k = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let from = match k.dwExtraInfo {
            CITRON_MARK => super::KeyFrom::Citron,
            SNAP_MARK => super::KeyFrom::SnapTap,
            _ => super::KeyFrom::You,
        };
        if let Some(tx) = KEY_TX.get() {
            let _ = tx.try_send(super::KeyEvent { vk: k.vkCode as u16, down, from });
        }
        // snaptap only rewrites what your own fingers do
        let yours = k.flags & LLKHF_INJECTED == 0
            || (TEST_INPUT.load(Ordering::Relaxed) && from == super::KeyFrom::You);
        if yours && SNAP_PAIRS.load(Ordering::Relaxed) != 0 {
            let ext = k.flags & LLKHF_EXTENDED != 0;
            if snap_key(k.vkCode as u16, down, k.scanCode as u16, ext) {
                return 1;
            }
        }
    }
    unsafe { CallNextHookEx(ptr::null_mut(), code, wparam, lparam) }
}

/// snaptap for one of your keys. true: swallow it, the game already has it the right way round.
fn snap_key(vk: u16, down: bool, scan: u16, ext: bool) -> bool {
    let pairs = SNAP_PAIRS.load(Ordering::Relaxed);
    // set_snaptap holds it for a moment while switching; that one key goes through untouched
    let Ok(mut st) = SNAP.try_lock() else { return false };
    let act = st.key(pairs, vk, down, (scan, ext));
    drop(st);
    if let Some((sc, up)) = act.send {
        inject(Inject::Key(sc, up));
    }
    act.swallow
}

/// one key by scancode, marked as snaptap's. never call it from a hook (see Inject)
fn snap_send((scan, ext): (u16, bool), up: bool) {
    if scan == 0 {
        return;
    }
    let mut flags = KEYEVENTF_SCANCODE;
    if ext {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: 0, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: SNAP_MARK } },
    };
    unsafe {
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    }
}

/// turn snaptap on for `pairs` (bit 0 forward and back, bit 1 left and right; 0 turns it off),
/// with the game's movement keys in the order forward, back, left, right. a key it had lifted
/// that you still hold goes back down, so turning it off never leaves you stopped.
pub fn set_snaptap(pairs: u8, keys: [u16; 4]) {
    let mut st = SNAP.lock().unwrap_or_else(|e| e.into_inner());
    let press_again = st.stop();
    if pairs != 0 {
        // whatever you're already holding counts as held, so the first opposite press works
        let held = keys.map(|vk| {
            let down = vk != 0 && unsafe { (GetAsyncKeyState(vk as i32) as u16 & 0x8000) != 0 };
            down.then(|| (unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16, false))
        });
        st.start(keys, held);
    }
    SNAP_PAIRS.store(pairs, Ordering::Relaxed);
    drop(st);
    for sc in press_again {
        snap_send(sc, false);
    }
}

/// every key the hook sees from now on. the first call gets them; later calls get None.
pub fn key_events() -> Option<mpsc::Receiver<super::KeyEvent>> {
    let (tx, rx) = mpsc::sync_channel(512);
    KEY_TX.set(tx).ok()?;
    Some(rx)
}

/// preview testing: snaptap takes typed test input and works in any window
pub fn set_test_input(on: bool) {
    TEST_INPUT.store(on, Ordering::Relaxed);
}

pub fn test_input() -> bool {
    TEST_INPUT.load(Ordering::Relaxed)
}

/// swallow (or pass on) the wheel from here on
pub fn set_wheel_block(block: bool) {
    WHEEL_BLOCK.store(block, Ordering::Relaxed);
}

/// wheel units turned since the last call, signed (away from you is positive)
pub fn take_wheel() -> i32 {
    WHEEL_ACC.swap(0, Ordering::Relaxed)
}

/// is the button down as the system sees it, our own injected presses included
pub fn button_down(is_left: bool) -> bool {
    let vk = if is_left { 0x01 } else { 0x02 };
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

/// spawn the hook thread (installs wh_mouse_ll + pumps). returns its tid for shutdown.
pub fn start_input_hook() -> u32 {
    start_injector();
    let (tx, rx) = mpsc::channel::<u32>();
    thread::spawn(move || unsafe {
        let hmod = GetModuleHandleW(ptr::null());
        // the hooks hold up every mouse and key event on the desktop until they return, and
        // windows drops a hook that's late too often. a busy game and the click threads must never
        // starve this thread, so it runs ahead of them; it only ever works for microseconds.
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(ll_mouse_proc), hmod, 0);
        let kb_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_key_proc), hmod, 0);
        let tid = GetCurrentThreadId();
        if hook.is_null() {
            if !kb_hook.is_null() {
                UnhookWindowsHookEx(kb_hook);
            }
            let _ = tx.send(0);
            return;
        }
        HOOK_INSTALLED.store(true, Ordering::Relaxed);
        let _ = tx.send(tid);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // must unhook on the same thread that installed it
        SNAP_PAIRS.store(0, Ordering::Relaxed);
        UnhookWindowsHookEx(hook);
        if !kb_hook.is_null() {
            UnhookWindowsHookEx(kb_hook);
        }
        HOOK_INSTALLED.store(false, Ordering::Relaxed);
    });
    rx.recv().unwrap_or(0)
}

pub fn stop_input_hook(thread_id: u32) {
    if thread_id != 0 {
        unsafe {
            PostThreadMessageW(thread_id, WM_QUIT, 0, 0);
        }
    }
}

pub fn physical_button_held(is_left: bool) -> bool {
    if HOOK_INSTALLED.load(Ordering::Relaxed) {
        if is_left {
            PHYS_LMB.load(Ordering::Relaxed)
        } else {
            PHYS_RMB.load(Ordering::Relaxed)
        }
    } else {
        // before the hook is up (or on failure); nothing injecting yet to confuse us
        let vk = if is_left { 0x01 } else { 0x02 };
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }
}

fn send_mouse(flags: u32, dx: i32, dy: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // serialize every sendinput (both clickers + jitter): interleaved injection breaks
    // uwp/bedrock. held only around the call, never across a delay.
    let _g = SEND_LOCK.lock().unwrap();
    unsafe {
        SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn click_down(is_left: bool) {
    send_mouse(
        if is_left {
            MOUSEEVENTF_LEFTDOWN
        } else {
            MOUSEEVENTF_RIGHTDOWN
        },
        0,
        0,
    );
}

pub fn click_up(is_left: bool) {
    send_mouse(
        if is_left {
            MOUSEEVENTF_LEFTUP
        } else {
            MOUSEEVENTF_RIGHTUP
        },
        0,
        0,
    );
}

pub fn jitter_move(dx: i32, dy: i32) {
    send_mouse(MOUSEEVENTF_MOVE, dx, dy);
}

/// press several keys (or mouse buttons) for a macro in one sendinput call, so they reach the game
/// as one batch of events: a slot switch and its hit are then read in the same tick. keys go by
/// scancode, so they land on the same physical key whatever the keyboard layout; mouse-button
/// binds go out as mouse events.
pub fn press_many(vks: &[i32]) {
    send_many(vks, false);
}

/// release in reverse order of the press
pub fn release_many(vks: &[i32]) {
    send_many(vks, true);
}

fn send_many(vks: &[i32], up: bool) {
    let mut inputs: Vec<INPUT> = Vec::with_capacity(vks.len());
    if up {
        inputs.extend(vks.iter().rev().filter_map(|&vk| input_for(vk, true)));
    } else {
        inputs.extend(vks.iter().filter_map(|&vk| input_for(vk, false)));
    }
    if inputs.is_empty() {
        return;
    }
    let _g = SEND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32);
    }
}

fn input_for(vk: i32, up: bool) -> Option<INPUT> {
    let input = match vk {
        0 => return None,
        0x01 | 0x02 | 0x04 | 0x05 | 0x06 => {
            let (down_f, up_f, data) = match vk {
                0x01 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
                0x02 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
                0x04 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
                0x05 => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 1),
                _ => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, 2),
            };
            INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: data,
                        dwFlags: if up { up_f } else { down_f },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            }
        }
        _ => {
            let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
            let mut flags = KEYEVENTF_SCANCODE;
            // insert/delete/home/end/page/arrow keys live on the extended scancode page
            if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E) {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            if up {
                flags |= KEYEVENTF_KEYUP;
            }
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT { wVk: 0, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: CITRON_MARK },
                },
            }
        }
    };
    Some(input)
}

pub fn cursor_visible() -> bool {
    unsafe {
        let mut ci: CURSORINFO = std::mem::zeroed();
        ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        if GetCursorInfo(&mut ci) != 0 {
            ci.flags & CURSOR_SHOWING != 0
        } else {
            false
        }
    }
}

pub fn key_held(vk: i32) -> bool {
    if vk == 0 {
        return false;
    }
    // mouse-button binds use the physical flags (getasynckeystate would see our own clicks)
    if (vk == 0x01 || vk == 0x02) && HOOK_INSTALLED.load(Ordering::Relaxed) {
        return physical_button_held(vk == 0x01);
    }
    unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
}

pub fn any_window_focused() -> bool {
    unsafe { !GetForegroundWindow().is_null() }
}

/// true if we're the first instance. holds a named mutex for the whole process so a second launch
/// can detect us. the handle leaks on purpose: the os frees the mutex when we exit (even on a
/// hard kill), so the next launch starts clean.
pub fn acquire_single_instance() -> bool {
    let name = wide("Citron_v2_single_instance\0");
    unsafe {
        let h = CreateMutexW(ptr::null(), 1, name.as_ptr());
        if h.is_null() {
            return true; // couldn't create one, don't block startup
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(h);
            return false;
        }
        let evt = CreateEventW(ptr::null(), 0, 0, wide(SHOW_EVENT).as_ptr());
        if !evt.is_null() {
            let _ = SHOW_EVT.set(evt as usize);
        }
        true
    }
}

/// a second launch sets this to ask the running one to come forward
const SHOW_EVENT: &str = "Local\\Citron_v3_show\0";
/// the property our main window carries. Citron Bedrock's window is called Citron as well, so a
/// title says nothing about whose window it is.
const WINDOW_MARK: &str = "CitronV3Window\0";
static SHOW_EVT: OnceLock<usize> = OnceLock::new();

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// true once each time a second launch asked us to show ourselves
pub fn show_requested() -> bool {
    SHOW_EVT
        .get()
        .is_some_and(|&h| unsafe { WaitForSingleObject(h as HANDLE, 0) } == WAIT_OBJECT_0)
}

/// the first top-level window `pick` takes, hidden ones included
fn find_window(pick: &dyn Fn(HWND) -> bool) -> HWND {
    struct Find<'a> {
        pick: &'a dyn Fn(HWND) -> bool,
        found: HWND,
    }
    unsafe extern "system" fn each(hwnd: HWND, lparam: isize) -> i32 {
        let f = unsafe { &mut *(lparam as *mut Find) };
        if (f.pick)(hwnd) {
            f.found = hwnd;
            return 0;
        }
        1
    }
    let mut f = Find { pick, found: ptr::null_mut() };
    unsafe { EnumWindows(Some(each), &mut f as *mut Find as isize) };
    f.found
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

/// best effort: bring the running instance forward, even out of the tray, and tell it so it knows
/// it's showing again
pub fn focus_existing_window() {
    let me = unsafe { GetCurrentProcessId() };
    let mark = wide(WINDOW_MARK);
    let mut hwnd = find_window(&|h| window_pid(h) != me && !unsafe { GetPropW(h, mark.as_ptr()) }.is_null());
    if hwnd.is_null() {
        // a build from before the mark (v2 shares the lock): a winit window called Citron.
        // Citron Bedrock's window has a class of its own, so this never lands on it
        hwnd = find_window(&|h| window_pid(h) != me && stored_title(h) == "Citron" && window_class(h) == "Window Class");
    }
    unsafe {
        if !hwnd.is_null() {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
        }
        let evt = OpenEventW(EVENT_MODIFY_STATE, 0, wide(SHOW_EVENT).as_ptr());
        if !evt.is_null() {
            SetEvent(evt);
            CloseHandle(evt);
        }
    }
}

/// put our mark on the main window, so a second launch finds it and not Citron Bedrock's
pub fn mark_own_window() {
    let hwnd = self_hwnd();
    if !hwnd.is_null() {
        unsafe { SetPropW(hwnd, wide(WINDOW_MARK).as_ptr(), 1 as HANDLE) };
    }
}

/// our main window: one of our own process (the tray menu is too, so the title picks between them)
fn self_hwnd() -> HWND {
    let me = unsafe { GetCurrentProcessId() };
    find_window(&|h| window_pid(h) == me && stored_title(h) == "Citron")
}

/// a window's title as windows keeps it. GetWindowTextW asks a window of our own process for it
/// with a message, and on the first frame, before the window is up, that kept it from ever
/// showing; this reads it without asking.
fn stored_title(hwnd: HWND) -> String {
    read_w(|p, c| unsafe { InternalGetWindowText(hwnd, p, c) })
}

/// hide (or restore) the window from screen capture / screen-share. WDA_EXCLUDEFROMCAPTURE (0x11,
/// win10 2004+) keeps it on-screen for the user but blanks it out of any capture; WDA_NONE (0)
/// restores normal capture. silently no-ops on older windows (the call just fails).
pub fn set_screen_capture_excluded(excluded: bool) {
    let hwnd = self_hwnd();
    if hwnd.is_null() {
        return;
    }
    unsafe {
        SetWindowDisplayAffinity(hwnd, if excluded { 0x11 } else { 0x00 });
    }
}

/// hide (or restore) the taskbar button by flipping WS_EX_TOOLWINDOW/WS_EX_APPWINDOW. the shell only
/// re-reads that style when the window is shown, so re-show it, but only if it was already visible,
/// so toggling this from the tray while we're tucked away doesn't pop the window back open.
pub fn set_taskbar_hidden(hidden: bool) {
    let hwnd = self_hwnd();
    if hwnd.is_null() {
        return;
    }
    unsafe {
        let visible = IsWindowVisible(hwnd) != 0;
        if visible {
            ShowWindow(hwnd, SW_HIDE);
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let ex = if hidden {
            (ex & !(WS_EX_APPWINDOW as i32)) | WS_EX_TOOLWINDOW as i32
        } else {
            (ex & !(WS_EX_TOOLWINDOW as i32)) | WS_EX_APPWINDOW as i32
        };
        SetWindowLongW(hwnd, GWL_EXSTYLE, ex);
        if visible {
            ShowWindow(hwnd, SW_SHOW);
        }
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "Citron";
// entries from earlier names, cleaned up below so an old autostart can't point at a dead exe
const RUN_NAMES_LEGACY: [&str; 2] = ["Citron v2", "Citron Clicker Premium"];

/// add/remove the per-user run key entry so it launches at login
pub fn set_autostart(enabled: bool) {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;
    let run = match RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY) {
        Ok((k, _)) => k,
        Err(_) => return,
    };
    for old in RUN_NAMES_LEGACY {
        let _ = run.delete_value(old);
    }
    if enabled {
        if let Ok(exe) = std::env::current_exe() {
            let _ = run.set_value(RUN_NAME, &format!("\"{}\"", exe.display()));
        }
    } else {
        let _ = run.delete_value(RUN_NAME);
    }
}

/// true when our own window is focused, so we never click into our own ui
pub fn foreground_is_self() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid != 0 && pid == GetCurrentProcessId()
    }
}

fn read_w(f: impl Fn(*mut u16, i32) -> i32) -> String {
    let mut buf = [0u16; 512];
    let n = f(buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}

fn window_title(hwnd: HWND) -> String {
    read_w(|p, c| unsafe { GetWindowTextW(hwnd, p, c) })
}

fn window_class(hwnd: HWND) -> String {
    read_w(|p, c| unsafe { GetClassNameW(hwnd, p, c) })
}

fn foreground_process_name(hwnd: HWND) -> String {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return String::new();
        }
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return String::new();
        }
        // queryfullprocessimagenamew, not k32getmodulebasenamew: the latter gives access_denied
        // for sandboxed app-container procs like bedrock (minecraft.windows.exe) and silently
        // breaks detection. this gives a full path; grab the file name.
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 || len == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        let file = full.rsplit(['\\', '/']).next().unwrap_or(&full);
        match file.get(file.len().saturating_sub(4)..) {
            Some(ext) if ext.eq_ignore_ascii_case(".exe") => file[..file.len() - 4].to_string(),
            _ => file.to_string(),
        }
    }
}

fn title_is_launcher(t: &str) -> bool {
    const L: [&str; 13] = [
        "hello minecraft",
        "minecraft launcher",
        "prism launcher",
        "polymc",
        "multimc",
        "curseforge",
        "curse forge",
        "gdlauncher",
        "modrinth",
        "tlauncher",
        "ftb app",
        "atlauncher",
        "pcl2",
    ];
    L.iter().any(|s| t.contains(s))
}

fn title_suggests_minecraft(t: &str) -> bool {
    if title_is_launcher(t) {
        return false;
    }
    const M: [&str; 13] = [
        "minecraft",
        "lunar client",
        "badlion",
        "feather",
        "labymod",
        "salwyrr",
        "cm client",
        "cmclient",
        "cm-pack",
        "forge",
        "fabric",
        "neoforge",
        "fml earlyloading",
    ];
    M.iter().any(|s| t.contains(s))
}

fn has_render_class(cls: &str) -> bool {
    cls.contains("glfw") || cls.contains("lwjgl")
}

/// true if this window is the actual mc game (not a launcher). handles custom clients (cm client
/// etc.); the glfw/lwjgl render class is the strongest signal, checked before any process query.
fn hwnd_is_mc(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let title = window_title(hwnd).to_lowercase();
    if title_is_launcher(&title) {
        return false;
    }
    let cls = window_class(hwnd).to_lowercase();
    if has_render_class(&cls) {
        return true; // glfw/lwjgl game window (mc java 1.13+ / most clients)
    }
    if cls == "bedrock" {
        return true; // bedrock's window class (process query is unreliable for it)
    }
    let pname = foreground_process_name(hwnd).to_lowercase();
    if pname == "minecraft.windows" || pname == "minecraft" {
        return true; // bedrock
    }
    if pname == "java" || pname == "javaw" {
        return title_suggests_minecraft(&title);
    }
    false
}

/// true when mc is the focused window, gates clicking in "only in-game"
pub fn is_minecraft_active() -> bool {
    let hwnd = unsafe { GetForegroundWindow() };
    hwnd_is_mc(hwnd)
}

unsafe extern "system" fn enum_mc(hwnd: HWND, lparam: isize) -> i32 {
    // cheap class/title pre-filter so we only do a process query on real candidates
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }
    let cls = window_class(hwnd).to_lowercase();
    let title = window_title(hwnd).to_lowercase();
    if (has_render_class(&cls) || cls == "bedrock" || title.contains("minecraft")) && hwnd_is_mc(hwnd)
    {
        unsafe { *(lparam as *mut HWND) = hwnd };
        return 0; // found, stop enumerating
    }
    1
}

/// the first mc game window anywhere, focused or not
fn minecraft_window() -> HWND {
    let mut found: HWND = ptr::null_mut();
    unsafe {
        EnumWindows(Some(enum_mc), &mut found as *mut HWND as isize);
    }
    found
}

/// a java minecraft that's running: the folder it keeps options.txt in and the version it was
/// launched as, when the launcher says
#[derive(Clone, Debug, PartialEq)]
pub struct RunningJava {
    pub game_dir: std::path::PathBuf,
    pub version: Option<String>,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(process: windows_sys::Win32::Foundation::HANDLE, class: u32, info: *mut core::ffi::c_void, len: u32, ret_len: *mut u32) -> i32;
}

/// the command line another process was started with (windows 8.1+)
fn process_command_line(pid: u32) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut len = 0u32;
        NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, ptr::null_mut(), 0, &mut len);
        let mut out = None;
        if len >= 16 && len < 1 << 20 {
            // a UNICODE_STRING followed by its text; u64s keep the pointer in it aligned
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            if NtQueryInformationProcess(h, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr().cast(), len, &mut len) >= 0 {
                let bytes = buf.as_ptr() as *const u8;
                let n = *(bytes as *const u16) as usize / 2;
                let text = *(bytes.add(8) as *const *const u16);
                if !text.is_null() {
                    out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(text, n)));
                }
            }
        }
        CloseHandle(h);
        out
    }
}

/// the working directory of another 64-bit process, read out of its process parameters. launchers
/// that hand the game its arguments some other way (prism, multimc) still start it in its folder.
fn process_cwd(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, 0, pid);
        if h.is_null() {
            return None;
        }
        let read = |addr: usize, out: *mut u8, n: usize| -> bool {
            let mut got = 0usize;
            ReadProcessMemory(h, addr as *const _, out.cast(), n, &mut got) != 0 && got == n
        };
        let mut out = None;
        // PROCESS_BASIC_INFORMATION: the peb's address is its second field
        let mut pbi = [0usize; 6];
        if NtQueryInformationProcess(h, 0, pbi.as_mut_ptr().cast(), std::mem::size_of_val(&pbi) as u32, ptr::null_mut()) >= 0 {
            let peb = pbi[1];
            let mut params = 0usize;
            // peb+0x20: ProcessParameters; +0x38 there: CurrentDirectory.DosPath (UNICODE_STRING)
            if peb != 0 && read(peb + 0x20, (&mut params as *mut usize).cast(), 8) && params != 0 {
                let mut us = [0usize; 2];
                if read(params + 0x38, us.as_mut_ptr().cast(), 16) {
                    let n = (us[0] & 0xFFFF) / 2;
                    let mut text = vec![0u16; n];
                    if n > 0 && n < 4096 && read(us[1], text.as_mut_ptr().cast(), n * 2) {
                        out = Some(String::from_utf16_lossy(&text));
                    }
                }
            }
        }
        CloseHandle(h);
        out
    }
}

/// the java game running now, if any. its options.txt is the one that matters, whichever launcher
/// started it. looked up once per game process and kept.
pub fn running_java() -> Option<RunningJava> {
    static CACHE: Mutex<Option<(u32, Option<RunningJava>)>> = Mutex::new(None);
    let hwnd = minecraft_window();
    if hwnd.is_null() {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        return None;
    }
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, found)) = cache.as_ref() {
        if *p == pid {
            return found.clone();
        }
    }
    let pname = foreground_process_name(hwnd).to_lowercase();
    let found = if pname == "java" || pname == "javaw" {
        let cmd = process_command_line(pid).unwrap_or_default();
        let version = crate::macros::arg_after(&cmd, "--version");
        crate::macros::arg_after(&cmd, "--gameDir")
            .or_else(|| process_cwd(pid))
            .map(|d| RunningJava { game_dir: d.trim_end_matches(['\\', '/']).into(), version })
    } else {
        None
    };
    *cache = Some((pid, found.clone()));
    found
}

/// which minecraft the badge is talking about: its window title on one line, the edition and
/// process on the next, then the game's folder for java. none when no game window is up (running
/// or not, focused or not, unlike is_minecraft_active which the clicker uses).
pub fn minecraft_label() -> Option<String> {
    let hwnd = minecraft_window();
    if hwnd.is_null() {
        return None;
    }
    let title = window_title(hwnd);
    let cls = window_class(hwnd).to_lowercase();
    let pname = foreground_process_name(hwnd);
    let edition = if cls == "bedrock" || pname.eq_ignore_ascii_case("minecraft.windows") {
        "Bedrock"
    } else if has_render_class(&cls) || pname.eq_ignore_ascii_case("javaw") || pname.eq_ignore_ascii_case("java") {
        "Java"
    } else {
        ""
    };
    let mut s = title.trim().to_string();
    if s.is_empty() {
        s = "Minecraft".into();
    }
    let mut detail: Vec<String> = Vec::new();
    if !edition.is_empty() {
        detail.push(edition.into());
    }
    if !pname.is_empty() {
        detail.push(format!("{pname}.exe"));
    }
    if !detail.is_empty() {
        s.push('\n');
        s.push_str(&detail.join(", "));
    }
    if edition == "Java" {
        if let Some(j) = running_java() {
            s.push('\n');
            s.push_str(&j.game_dir.display().to_string());
        }
    }
    Some(s)
}
