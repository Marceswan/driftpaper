---
name: driftpaper-debugging-playbook
description: Use when DriftPaper crashes, freezes, quits, uses high CPU, or shows no desktop right-click menu, and before you change flux-desktop window, display, sleep, GPU error or menu code. Covers crash reports, the object_setClass trap, wgpu device loss, occlusion, and native tests.
---

# DriftPaper debugging playbook

When not to use: shader or simulation changes in `flux/`. See `docs/validation.md`.

## Find the evidence
1. List crash reports. macOS moves old ones to `Retired`:
   `find ~/Library/Logs/DiagnosticReports -iname '*drift*'`
2. Read `lastExceptionBacktrace` first. The triggered thread shows only the abort.
3. Compare the time with `pmset -g log` (sleep, lid, display events).
4. If there is no report, look for a freeze: `sample <pid> 1`. macOS can swallow an
   Objective-C exception. winit then never leaves its callback, and the main thread spins.

## Run the tests
- Desktop: `cargo test --locked -p flux-desktop`
- Native windows (needs a logged-in desktop):
  `DRIFTPAPER_NATIVE_TESTS=1 cargo test --locked -p flux-desktop --test native_wallpaper`
- Windows compile check: `cargo check --locked --target x86_64-pc-windows-gnu -p flux-desktop --all-targets`

## Traps
- **Never call `object_setClass` on a live NSWindow.** AppKit then cannot remove its
  `_windowLayerContext` observer in `dealloc` and throws. This caused the crashes on sleep
  and display disconnect in 1.3.7. Override methods on the `WinitWindow` class instead.
- **wgpu 27 panics on uncaptured errors**, and the release profile aborts on panic. Each
  device needs `on_uncaptured_error` and `set_device_lost_callback`. wgpu reports device
  loss only through the second one.
- **A surface that failed to configure panics at the next `get_current_texture`.** Poll the
  device and check that it is alive before you recreate a surface.
- **AppKit sends occlusion events only on a change.** Read `occlusionState` for the initial value.
- **winit sends `Destroyed` also for windows that the app drops.** Do not treat it as an OS event.
- **Right-click belongs to Finder or Explorer.** The wallpaper only passes clicks through. On
  macOS, no menu appears if `defaults read com.apple.finder CreateDesktop` is `0` or `FALSE`.

## Provenance and maintenance
Verify against `flux-desktop/src/wallpaper.rs` and `flux-desktop/src/renderer.rs`.
Run log:
- 2026-12-31 (session): created after the display-removal crash fix.
