# Citron v3

An autoclicker and macro tool for Minecraft, written in **Rust + [egui](https://github.com/emilk/egui)**. One small native exe: no .NET runtime, no bundled browser, and the window only repaints when you use it, so it never takes frames from the game.

![Citron v3](screenshot.png)

## Download

Get `citron_v2.exe` from the [latest release](https://github.com/CitronMC/CitronClicker/releases/latest) and run it. There's nothing to install. With **Update automatically** on, Citron downloads new versions in the background and switches to them the next time it starts. Settings from Citron v2 carry over.

## What it does

**Clicker.** Left and right click, each set up on its own:
- a CPS range with humanized timing, or a fixed rate
- a hotkey to toggle it, and a trigger button to hold instead of the mouse button, so you can still break blocks by hand
- a key that pauses it while held
- AFK (clicks without holding anything), double click and jitter
- only in Minecraft, and paused in inventories and menus
- priming for the right clicker: hold right click and double-click left to turn it on or off

**Macros.** Each macro is bound to a key and switches hotbar slots, attacks and uses items for you.
- Combat: Blockhit, Stun Slam, Shield Breaker, Shield Drain, Breach Swap, Spear Lunge
- Movement: Elytra Swap, Rocket Boost, Pearl, Wind Charge
- The presets are examples: change any step, and Reset puts one back the way it shipped.
- Build your own from steps (switch slot, attack, use, press a key, wait for a random time in a range, a burst of attacks) or write it as a short script. Both views edit the same macro.
- Your hotbar keys can be imported from your Java or Bedrock controls.

![Macros](screenshot-macros.png)

**Sounds.** Click sounds (the default or your own .wav) with pitch variance and a lighter release sound, plus keyboard sounds: seven mechanical keyboards that play while you type in Minecraft.

**Settings.** Accent colour and a background (grid, dots or your own image), start with Windows, close to tray, hide from screen capture and recordings, a panic key that stops everything and quits, and a key that hides Citron from the taskbar.

## Platforms

Windows is the main platform. Linux builds are experimental: see [LINUX_INPUT_NOTES.md](LINUX_INPUT_NOTES.md) for what works on X11 and Wayland.

## Building

Requires a recent Rust toolchain.

```bash
cargo run            # debug
cargo build --release
```

## Credits

- UI framework: [egui / eframe](https://github.com/emilk/egui)
- Fonts: [Hanken Grotesk](https://fonts.google.com/specimen/Hanken+Grotesk), [Schibsted Grotesk](https://fonts.google.com/specimen/Schibsted+Grotesk) and [JetBrains Mono](https://www.jetbrains.com/lp/mono/) (SIL Open Font License)
- Icons: [Lucide](https://lucide.dev) (ISC License)
- Default click sound: [Arsenic Client](https://github.com/ArsenicClient/Arsenic) (MIT License)
- Keyboard sounds: recordings from [Freesound](https://freesound.org) released under CC0, listed in [assets/sounds/keyboard_sounds_credits.txt](assets/sounds/keyboard_sounds_credits.txt)
