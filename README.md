# Dynamic Island for Windows 11 (Rust)

A black, liquid-glass pill pinned to the top-center of the primary monitor. It shows the clock, the current song (Spotify first, any SMTC player as fallback) and an animated pet. Hover or click to expand with a spring animation; it collapses when idle.

## Why this approach
Raw Win32 (`windows-rs`) + a **layered window** (`UpdateLayeredWindow`, per-pixel alpha) rendered on the CPU with **tiny-skia** (vector shapes) and **ab_glyph** (text, Segoe UI). `egui`/`iced` fight you on per-pixel transparency, no-focus-steal and tray integration; this stack gives exact control with a tiny binary. The frame timer only runs fast while something animates and drops to 4 ticks/second when idle. Media updates are SMTC **events**, never polling.

## Prerequisites
- Windows 11, Rust via [rustup](https://rustup.rs) (MSVC toolchain `x86_64-pc-windows-msvc`)
- Visual Studio Build Tools with the "Desktop development with C++" workload and the Windows 11 SDK

## Build, run, test
```
cargo build --release     # target\release\dynamic-island.exe
cargo run                 # debug build with a console
cargo test                # unit tests (pure logic, no Windows APIs touched)
```
GitHub: push this folder; `.github/workflows/build.yml` runs `cargo test` + `cargo build --release` on a Windows runner and uploads the `.exe` as an artifact.

## Using it
- Hover (or click) the pill to expand. Click the pet for a happy bounce and hearts. Leave it alone and it falls asleep.
- Expanded controls: previous / play-pause / next. A new song while playing makes the island peek open for ~2.6 s.
- Tray icon: left click = show/hide. Right click = pet, pet color, accent color, start with Windows, edit settings, exit.
- Settings: `%APPDATA%\DynamicIsland\config.json` (created on first run, **reloaded live every 2 s**). Log: `island.log` next to it.

### config.json keys
`accent`, `pet` (cat|blob|ghost), `pet_color`, `width_collapsed`, `height_collapsed`, `width_expanded`, `height_expanded`, `corner_radius`, `glass` (0-1), `shadow` (0-1), `top_offset` (0 = flush with the screen top), `spring_stiffness`, `spring_damping`, `hover_delay_ms`, `collapse_delay_ms`, `show_pet`, `show_date`, `show_equalizer`, `show_art`, `use_24h`, `show_seconds`, `sleep_after_secs`, `accent_from_art`, `notif_sound` ("" = system beep, "mute", or a full path to a .wav), `notif_secs`, `notif_grow`, `battery_alerts`, `scroll_volume`. Missing keys use defaults; bad values are clamped.

## Features added in 0.2
- **Pet follows the music.** The system output level (Windows audio peak meter) feeds a beat detector; the pet hops on beats, squashes on landing and sways left/right. The equalizer bars use the same real level. Pet stays awake while music plays.
- **Album-art accent.** The accent (progress bar, play button, equalizer, rim glow) fades to the dominant vivid color of the cover. Purple hues are remapped to cyan-blue or pink. Turn off with `accent_from_art: false`.
- **Click the progress bar to seek.** **Mouse wheel over the island** changes system volume (shows "Volume 45%").
- **Notifications.** The pill widens a little, the pet hops and shows a "!" bubble, a sound plays. Sources: timer / Pomodoro finishing, charger plug/unplug, battery <= 20%, volume change (silent), the tray "Test notification", and the command line:
  `dynamic-island.exe --notify "Build finished"` (works from scripts, bots, Task Scheduler). Click a notification to dismiss it.
- **Notification sound.** Tray -> Notification sound: Mute, System beep, or any `Windows *.wav` from `C:\Windows\Media`. For your own file set `notif_sound` to its full path in config.json.
- **Timer.** Tray -> Timer: 5 / 10 / 45 minutes or Pomodoro (25 focus, auto 5 break). Countdown shows in the collapsed pill.

## Project structure
```
Cargo.toml
.github/workflows/build.yml   CI: test + build + upload exe
src/
  lib.rs          crate `island_core` (platform-independent, unit-tested)
  select.rs       SMTC session choice: Spotify -> current -> playing -> first
  clock.rs        time/date formatting
  pet.rs          pet kinds + state machine (idle/hover/happy/sleep)
  spring.rs       damped spring for expand/collapse
  track.rs        TrackInfo snapshot + progress
  beat.rs         beat detector from audio peak level
  timer.rs        countdown / Pomodoro logic
  battery.rs      charger / low-battery alert logic
  color.rs        dominant accent color from album art
  autostart.rs    start-with-Windows logic behind the RunKey trait
  config.rs       config.json, palettes, logging
  main.rs         entry point (binary)
  app.rs          window, DIB surface, timers, input, tray commands, DPI/monitor changes
  audio.rs        output peak meter + master volume (Core Audio)
  media.rs        SMTC thread: event subscriptions, art decode, transport commands
  render.rs       all drawing: glass pill, text, pets, equalizer, controls
  tray.rs         tray icon + menu
  winreg_key.rs   real HKCU\...\Run implementation
```

## Architecture
1. `app.rs` owns one `App` (stored in the window's user data). Timers: frame (adaptive 16/33/66/250 ms), hover delay, collapse delay, config check (2 s, also re-asserts topmost).
2. `media.rs` runs on its own MTA thread. SMTC events call `Core::refresh`, which stores a `TrackInfo` in `MediaShared` and posts `WM_MEDIA`; the UI thread copies it and builds the art pixmap only when the song changes.
3. `render.rs::draw` paints shadow, glass body, bloom, gloss, content (cross-faded collapsed/expanded layers clipped to the pill), specular sweep and rim light into a pixmap. `app.rs` converts it to premultiplied BGRA and calls `UpdateLayeredWindow`.
4. Errors are `Result`-propagated and logged; a missing session, art, font, registry write failure or monitor change never panics.

## Customizing
- Look: constants in `render::draw`, `collapsed`, `expanded`.
- Pets: `render::draw_pet` (unit-space vector shapes) + `PetKind` in `pet.rs`.
- Palettes: `ACCENTS` / `PET_COLORS` in `config.rs`.

## Known limits
- Windows' own notification toasts are **not mirrored**: reading other apps' toasts requires a packaged (MSIX) app identity. Use `--notify` instead.
- While music plays with the pet or equalizer visible, the island renders ~30 fps (a few % of one core). Idle it drops to 4 ticks/second.
- Wheel-to-volume relies on Windows' "scroll inactive windows when hovering" setting (on by default).
- Glass is simulated (gloss, rim light, bloom); it does not refract or blur the desktop behind it.
- Always at top-center of the primary monitor, independent of taskbar position. Exclusive-fullscreen apps can cover it.
- Needs `segoeui.ttf` in `C:\Windows\Fonts` (standard on Windows 11); without it text is skipped.
