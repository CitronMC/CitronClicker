//! os input layer: `win` (win32), `linux` (evdev/uinput), `stub` (no-op), selected by cfg.

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(any(windows, target_os = "linux")))]
mod stub;
#[cfg(not(any(windows, target_os = "linux")))]
pub use stub::*;

/// who pressed a key the keyboard hook saw
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyFrom {
    /// the keyboard, or another program typing
    You,
    /// one of citron's own macro presses
    Citron,
}

/// a key going down or coming up, as the keyboard hook saw it. repeats of a held key come through
/// as more downs.
#[derive(Clone, Copy, Debug)]
pub struct KeyEvent {
    pub vk: u16,
    pub down: bool,
    pub from: KeyFrom,
}
