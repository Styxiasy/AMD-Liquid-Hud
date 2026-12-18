# Liquid HUD

A fast, quiet performance layer for Windows. It shows what your GPU and CPU are doing in a glass control center and in a slim strip that sits over your game.

Version 4.4 adds graphics card themes: NVIDIA cards get a bright green theme and AMD cards get a bright red theme. Version 4.3 gave the app its new name, Liquid HUD. Version 4.2 added NVIDIA support: the app reads GPU temperature, power, fan RPM and clocks from NVIDIA cards through NVML, the library that comes with the NVIDIA driver, while AMD cards keep using ADLX. The Windows sensor backend (PDH performance counters, ADLX, NVML, PawnIO CPU temperature and an ETW frame counter) adds no services or drivers.

<p align="center">
  <img src="docs/new-dashboard.png" width="900" alt="The Liquid HUD dashboard: live FPS, GPU temperature, GPU power, six telemetry tiles, overlay preview, quick layouts and hardware summary">
</p>

## What is new in 4.4

- **Brand themes.** The app reads the graphics card name and picks a matching theme. NVIDIA cards get a bright green theme; AMD cards get a bright red theme.
- **Whole look follows.** The accent, partner colour, glow and backdrop use the same theme in the dashboard, the overlay and the preview.
- **Your choice stays.** Pick a palette or custom colour in Overlay studio to keep your own colours. Reset look returns to the graphics card theme.

## What was new in 4.3

- **New name.** The app is now called Liquid HUD. The window title, installer, shortcuts and interface use the new name.
- **Existing data stays.** Settings, profiles and logs are kept. The data folder, the bundle identifier and the GitHub address stay on the old internal names so an update keeps your data.
- **Earlier copy.** A new install uses the `Liquid HUD` folder and Start menu entry. Remove the old AMD Liquid HUD app once from Apps and Features if you had it.

## What was new in 4.2

- **NVIDIA support.** NVIDIA cards now report GPU temperature, board power, fan RPM and GPU/VRAM clocks through NVML. The app loads `nvml.dll` at run time from the driver folder. No new service, driver or injection is added.
- **Hybrid laptops.** The app chooses the graphics card with the most dedicated memory, so an NVIDIA card is reported instead of AMD integrated graphics.
- **Fallback readings.** On NVIDIA cards, GPU load, memory use and total VRAM fall back to NVML when the Windows counters are silent.
- **Diagnostics.** Copy diagnostics now lists NVML status next to ADLX, and `nvml.log` joins the log sizes.
- **Known limit.** NVML has no hotspot sensor, so Hotspot shows `--` on NVIDIA cards. Hotspot still comes from ADLX on AMD cards.

## What was new in 4.1

- **Keyboard and screen reader support.** Tabs move with the arrow keys, Home and End. Every control shows a clear focus ring. Metric toggles are switches with proper roles and labels; sliders announce their value and colour fields have names.
- **First-run guide.** A short welcome card explains `F9`, `Ctrl + Alt + H` and the demo readings. You can reopen it from System.
- **Update check.** Press "Check for updates" in System to ask GitHub for the latest release. A small badge on the System tab marks a newer version. Nothing runs in the background. "Open releases" opens the release page.
- **Copy diagnostics.** One button copies the app version, platform, GPU and CPU names, sensor status and log file sizes. No personal data is included and nothing is uploaded.
- **Settings export and import.** Save your looks and profiles to one JSON file and load them on another PC. Imported files go through the same `sanitizeSettings` repair as saved settings.
- **Language choice.** The control center is available in English and Arabic. Arabic switches the layout to right to left.
- **Readable strip finishes.** Muted text on Terminal, Brutal and Carbon is brighter so small labels keep a contrast of at least 4.5:1.

## What was new in 4.0

- **Control center, not a drawer.** Four clear sections: Dashboard, Overlay studio, Profiles and System.
- **Bento dashboard.** Game FPS, GPU temperature ring, GPU power and six more readings, all with the last minute drawn as a line.
- **Visual overlay studio.** A live game canvas with the strip in place, next to a focused inspector for layout, anchor, style, colour, scale, opacity, chart mode and per-reading switches.
- **Six strip finishes.** Liquid, Terminal, Blueprint, Capsule, Brutal and Carbon. Eight accent palettes plus custom accent and partner colours.
- **Game profiles.** Save a look per executable and preview it in one click. In the desktop app, a matching game applies its profile automatically.
- **A real transparent overlay window.** Always on top, click-through, no focus steal and no taskbar button. `F9` toggles it, even inside a game.

<p align="center">
  <img src="docs/new-studio.png" width="900" alt="The Overlay studio: a live game canvas with a seven-row strip and an inspector for layout, anchor, style, palette, scale and chart mode">
</p>

<p align="center">
  <img src="docs/new-profiles.png" width="900" alt="Six saved game profiles with colour art, executable names, style chips and preview buttons">
</p>

## Use it in a browser

The interface runs on its own with clearly labelled demo readings. No build step is needed for the preview:

```
npm run preview
```

Then open `http://localhost:3000`. Add `?role=overlay` to see the strip alone, the way the overlay window shows it.

The preview uses the same `hud_logic.js`, `i18n.js` and `app.js` as the desktop app. Demo data is deterministic and realistic; it never replaces real readings inside the Tauri app.

### Controls

- **Tabs:** click Dashboard, Overlay studio, Profiles or System, or focus a tab and use the arrow keys, Home or End.
- **Global toggle:** `F9` shows and hides the strip in a game. It can be changed in System.
- **Settings window keys:** `F10` toggles click-through, `F11` cycles the anchor corner, `F12` cycles the strip style.
- **Escape:** cancels hotkey capture and closes the first-run guide.
- **Click-through recovery:** while the strip ignores the mouse, `Ctrl + Alt + H` gives the cursor back to the window.
- **Screen readers:** metric toggles and other switches have `role="switch"` and `aria-checked`; sliders announce their percentage; colour fields, tabs and buttons have names; the first-run guide is a modal dialog that keeps focus inside.

## Project layout

```
web/index.html                 semantic shell for all four sections and the overlay root
web/styles.css                 one stylesheet, CSS variables, every strip finish
web/hud_logic.js               pure, deterministic logic shared by the page and tests
web/i18n.js                    English and Arabic interface text
web/app.js                     runtime: one polling loop, cached DOM, Tauri bridge
web/tests/hud_logic.test.js    26 pure logic tests (npm test)
scripts/smoke-test.js          headless browser smoke test (npm run test:smoke)
web/fonts.css, web/fonts/      bundled Inter and Space Grotesk, offline
src-tauri/src/                 Rust desktop backend (PDH, ADLX, NVML, PawnIO, ETW, windows)
src-tauri/capabilities/        window permissions
docs/new-*.png                 screenshots of the 4.0 interface
docs/overlay-hardware-qa.md    real-hardware overlay checklist (mixed DPI and multi-monitor)
```

## Performance choices

- **No framework and no runtime dependencies.** The preview is plain HTML, CSS and JavaScript.
- **One poll loop.** The next sample is scheduled only after the previous one finishes, so slow device calls never pile up.
- **Pause when hidden.** The settings window skips polling while minimized unless CSV logging is on. The strip skips polling while the backend says it is hidden.
- **Cached DOM writes.** Text, SVG paths, CSS variables and widths are compared before writing, so unchanged values cause no layout work.
- **One animation frame.** Preview scaling and overlay fitting are coalesced into a single `requestAnimationFrame`.
- **Transform-only preview scaling.** Browser previews scale the fixed design in one transform; nothing reflows.
- **Reduced motion.** The System switch and `prefers-reduced-motion` stop ambient and view animation.
- **Bounded history.** Each chart keeps only the last minute at the current sampling rate, capped at 240 samples.
- **Safe storage.** Saved settings are validated field by field. Bad values fall back to defaults, and a saved state with every reading off reopens with readings on.

## How readings work

| Reading | Source |
| --- | --- |
| Game FPS, frame time | ETW frame events from the DXGI and D3D9 providers |
| GPU load, GPU memory in use | Windows performance counters: `GPU Engine`, `GPU Adapter Memory`; NVML fallback on NVIDIA cards |
| GPU memory total, GPU and CPU names | Display adapter and processor registry values; NVML fallback on NVIDIA cards |
| GPU temperature, power, fan RPM, GPU and VRAM clocks | ADLX on AMD cards, NVML on NVIDIA cards, loaded at run time from the driver folders |
| Hotspot | ADLX on AMD cards; not offered by NVML, so `--` on NVIDIA cards |
| CPU load, CPU clock | `GetSystemTimes` and the processor performance counter |
| System memory | `GlobalMemoryStatusEx` |
| CPU temperature | Ryzen Tctl through PawnIO, if you install it |

A value that cannot be read shows a dash. The line chart leaves a gap where a sample is missing instead of drawing a zero. Unavailable values never turn into invented numbers.

Two definitions:

- **CPU load** is total busy processor time over elapsed time across all logical processors, with idle excluded.
- **Game FPS** counts presents from the game in front. A game that queues frames ahead of the display can read slightly higher here than a driver-level overlay.

## Requirements

- **Windows 10 or 11, 64-bit**, with the WebView2 runtime (included with Windows 11 and current Windows 10).
- **AMD GPU with a current Adrenalin driver** for the ADLX readings, or **NVIDIA GPU with a current NVIDIA driver** for the NVML readings. Other cards show dashes for vendor-only readings and everything else works. On a hybrid laptop, the graphics card with the most dedicated memory is used.
- **Optional:** PawnIO and administrator rights for CPU temperature.
- **Optional:** Performance Log Users group or elevation for the FPS counter.

## Build and test

On Windows with Rust (stable), Node 20+ and WebView2:

```
npm install
npm test
npm run test:smoke
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

On Linux or macOS, `npm test` and the smoke test after `npx playwright install chromium` work; the Windows sensor backend cannot be compiled or exercised there.

Outputs:

- `src-tauri/target/release/liquid-hud.exe`
- `src-tauri/target/release/bundle/nsis/Liquid HUD_<version>_x64-setup.exe`

The GitHub Actions workflow in `.github/workflows/` builds and tests on `windows-latest`, checks that the versions agree and runs the headless browser smoke test, proves the installer and uninstaller, and publishes the release. A push that changes `web/` without a version bump gets a warning in the run log.

## Security

- **No injection.** The app does not read or write another process, hook APIs, inject a DLL or bundle a driver.
- **Driver folder only.** ADLX is loaded from the Windows system folder. NVML is loaded from the Windows system folder or the NVIDIA driver's NVSMI folder. Neither is ever loaded from the app folder.
- **Installed copy for startup.** The logon task is only offered for the per-machine install under Program Files. Portable copies are refused.
- **Task from memory.** The logon task definition is handed to the Task Scheduler as text; it is never written to a temp file.
- **No background network, no telemetry, no auto-update.** The only network request is the update check you press in System, to `api.github.com`. Fonts are bundled and the release is installed by hand.
- **User data is kept.** The uninstaller removes the program, shortcuts, task and app entry, and asks before deleting settings and logs.

Logs, when needed, live in `%LOCALAPPDATA%\AMDLiquidHUD\` (the folder keeps its old name so earlier logs stay with the app): `adlx.log`, `nvml.log`, `cputemp.log`, and `logs\readings-<date>.csv` when CSV logging is on. The "Copy diagnostics" button reports their sizes without including their contents.

## Known limits

- NVML does not expose a hotspot sensor, so Hotspot stays at `--` on NVIDIA cards. Fan RPM also depends on the driver exposing the NVML fan RPM call.
- Overlay placement at mixed DPI and across monitors has not been checked on real Windows hardware in this repository. Use [docs/overlay-hardware-qa.md](docs/overlay-hardware-qa.md) before a release that changes placement.
- The installer and uninstaller text is English only, and the uninstaller has not been checked at 125% or 150% scaling.
