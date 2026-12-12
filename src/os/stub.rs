//! non-windows no-op surface: physical_button_held is always false, so the app degrades to ui-only.

pub fn begin_timer_period() {}
pub fn small_icon_px() -> u32 {
    16
}
pub fn acquire_single_instance() -> bool {
    true
}
pub fn focus_existing_window() {}
pub fn start_input_hook() -> u32 {
    0
}
pub fn stop_input_hook(_thread_id: u32) {}
pub fn physical_button_held(_is_left: bool) -> bool {
    false
}
pub fn click_down(_is_left: bool) {}
pub fn click_up(_is_left: bool) {}
pub fn jitter_move(_dx: i32, _dy: i32) {}
pub fn press_many(_vks: &[i32]) {}
pub fn release_many(_vks: &[i32]) {}
pub fn button_down(_is_left: bool) -> bool {
    false
}
pub fn set_wheel_block(_block: bool) {}
pub fn take_wheel() -> i32 {
    0
}
pub fn minecraft_label() -> Option<String> {
    None
}
#[derive(Clone, Debug, PartialEq)]
pub struct RunningJava {
    pub game_dir: std::path::PathBuf,
    pub version: Option<String>,
}
pub fn running_java() -> Option<RunningJava> {
    None
}
pub fn cursor_visible() -> bool {
    false
}
pub fn key_held(_vk: i32) -> bool {
    false
}
pub fn is_minecraft_active() -> bool {
    false
}
pub fn any_window_focused() -> bool {
    false
}
pub fn set_autostart(_enabled: bool) {}
pub fn foreground_is_self() -> bool {
    false
}
pub fn set_screen_capture_excluded(_excluded: bool) {}
pub fn set_taskbar_hidden(_hidden: bool) {}
pub fn set_capture(_left: bool, _right: bool) {}
pub fn set_snaptap(_pairs: u8, _keys: [u16; 4]) {}
pub fn key_events() -> Option<std::sync::mpsc::Receiver<super::KeyEvent>> {
    None
}

pub fn mark_own_window() {}

pub fn show_requested() -> bool {
    false
}

pub fn set_test_input(_on: bool) {}

pub fn test_input() -> bool {
    false
}
