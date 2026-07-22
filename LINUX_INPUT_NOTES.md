# Linux/Wayland input: status & fix plan

> UPDATE 2026-07-22: Fix A (grab + forward) is now IMPLEMENTED in `src/os/linux.rs`. While a
> hold-mode clicker is enabled, the physical mouse is EVIOCGRAB'd and its motion/wheel/other
> buttons are forwarded through the virtual mouse, with the held target button swallowed, so
> libinput no longer masks the injected clicks. AFK mode is unaffected (it holds nothing, no grab).
> Driven by `os::set_capture(left, right)` from the engine's key_poll_loop. Compiles on CI; still
> needs behavioural testing in the Wayland VM: confirm hold-to-click now registers, that motion /
> scroll / right-click still work while the clicker is on, and that toggling the clicker off (or the
> panic key) releases the mouse.

## Status (verified 2026-06-25, VirtualBox Ubuntu 24.04, Wayland)

Working:
- GUI runs natively (egui; software-rendered in the VM — the libEGL/MESA "ZINK" warnings are harmless).
- evdev reading works: keybinds + physical-button detection are fine once the user is in the `input` group.
- The uinput virtual device is created correctly (`Citron v2 Virtual Mouse` shows in `/proc/bus/input/devices` with BTN + REL caps).
- **Pure synthetic clicks work** — a standalone uinput click test (no physical button held) registers clicks fine, with or without a motion nudge.

Broken:
- **Hold-to-click does not register.** Holding the physical button to activate masks the injected clicks.

## Root cause

libinput aggregates pointer-button state across devices by **count**. When the user holds the physical left button, the logical button stays "down" the entire time, so Citron's injected left up/down edges never actually change the logical state → the focused window sees one long press, not clicks. Windows merges physical + `SendInput` into one input stream, so the same design works there; Wayland/libinput does not.

(Motion is NOT required — tested both with and without a pre-click REL nudge; no difference.)

## Fix options

### A. Grab + forward (keeps Windows-identical hold-to-click) — preferred for parity
While the clicker is active for a given button:
- `EVIOCGRAB` the physical mouse device (evdev crate: `Device::grab()`), so its events stop reaching the compositor — this removes the held-button from libinput's count.
- In the reader loop, **forward** everything from the grabbed device EXCEPT the target button through the uinput device: `REL_X/REL_Y/REL_WHEEL` (so the cursor still moves) and other buttons (right/middle). Swallow the target (left) button — Citron generates its own clicks for it.
- `ungrab()` when the clicker goes inactive, and on every exit path (don't leave the mouse grabbed if we crash).

Notes/risks:
- On real hardware, buttons + motion come from the *same* device, so motion forwarding is mandatory (in the VM, motion came from the VBox absolute tablet on a separate node, which masked how necessary this is).
- Grab/ungrab must be coordinated with clicker state (per-side). Simplest: a shared atomic "want_grab" that the reader thread checks and grabs/ungrabs accordingly.
- Test carefully — a stuck grab makes the mouse unusable.

### B. Toggle mode on Linux (simplest, proven) — fallback
Drop the `phys` (physical-hold) requirement on Linux; the hotkey toggles clicking on/off. No held button → no masking. Smaller change in `clicker_loop` (gate on `enabled` only, not `phys`, under `#[cfg(target_os="linux")]`). Downside: UX differs from Windows (toggle vs hold) and it clicks continuously while on.

## Setup the user needs regardless (document for end users)
- Add user to `input` group: `sudo usermod -aG input $USER` (then re-login).
- udev rule so `/dev/uinput` is group-accessible (the `input` group alone does NOT cover it on Ubuntu):
  `/etc/udev/rules.d/99-uinput.rules`:
  `KERNEL=="uinput", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"`
- Autoload the module: `echo uinput | sudo tee /etc/modules-load.d/uinput.conf`

## Test assets (host: D:\CodingProjects)
- `setup-citron-vm.ps1` — recreates the VirtualBox Ubuntu test VM (disk on D:).
- `uinput_test.py` — two-phase uinput injection test (no hold); run with `sudo python3 /media/sf_CodingProjects/uinput_test.py`.
- Binary used: `citron-v2-linux-x86_64` (from the linux-dev CI prerelease).
