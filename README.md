# AMD Liquid HUD

A Tauri 2 desktop overlay for the AMD Liquid HUD interface, with real hardware
readings taken in Rust from user-mode Windows sources.

## What is in here

```
web/index.html        the interface file, byte-identical to the one supplied
web/fonts.css         Inter and Space Grotesk, bundled so the look is the same offline
src-tauri/src/lib.rs  window commands, click-through, window sizing
src-tauri/src/hardware.rs  the user-mode sensor layer
.github/workflows/build-windows.yml  builds the Windows exe on GitHub Actions
```

## Build

Locally on Windows:

```
npm install
npm run tauri build
```

Output: `src-tauri/target/release/amd-liquid-hud.exe` and the installer at
`src-tauri/target/release/bundle/nsis/`.

CI: push to `main` (or run the workflow manually). The workflow builds on
`windows-latest`, uploads the exe and installer as build artifacts, publishes
them to a GitHub Release (`v2.0.0`), and opens one issue per run with the
outcome and the tail of the build log.

## Readings

Real, read in Rust:

| Value | Source |
| --- | --- |
| GPU load | PDH `\GPU Engine(*)\Utilization Percentage`, 3D engines summed per adapter, busiest adapter reported |
| VRAM used | PDH `\GPU Adapter Memory(*)\Dedicated Usage` |
| VRAM total | adapter registry `HardwareInformation.qwMemorySize` |
| CPU load | `GetSystemTimes` deltas |
| CPU clock | PDH `\Processor Information(_Total)\% Processor Performance` x nominal clock from the registry |
| RAM used / total | `GlobalMemoryStatusEx` |
| GPU / CPU name | adapter `DriverDesc`, `CentralProcessor\0\ProcessorNameString` |

Deliberately not reported, so the interface shows `--`:

- GPU temperature, hotspot, board power, fan speed: no user-mode source exists.
  These need a driver or the vendor SDK (ADLX/ADL).
- GPU and VRAM clocks: not exposed to user-mode programs.
- CPU temperature: Windows gives ordinary programs no CPU die temperature; only
  ACPI thermal zones, which are often missing or not the CPU.
- FPS and frame time: needs a hook inside the game process.

## No driver

No kernel driver, no driver install, no ADLX or vendor SDK, no injection, no
DLL patching. The app only asks Windows for numbers Windows already publishes to
ordinary desktop programs.

## Click-through

The interface's click-through toggle is wired to the real window. While it is on
the window ignores the mouse, so `Ctrl+Alt+H` gives input back. The taskbar's
"Close window" also works.

## Window behaviour

Frameless, transparent, always on top. The interface's header drag region moves
it, and the window resizes itself to the panel the interface is showing (corner,
bar or vertical layout).
