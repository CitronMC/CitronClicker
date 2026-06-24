//! os input layer. win32 in `win` (cfg windows), evdev/uinput in `linux` (cfg linux), and a
//! no-op `stub` for everything else, so the rest of the app compiles everywhere.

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
