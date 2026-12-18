# Liquid HUD

A fast, quiet performance layer for Windows. Liquid HUD shows what your GPU and CPU are doing in a glass control center and in a slim strip that sits over your game. It uses no framework, no background network calls and no injection.

<p align="center">
  <img src="docs/new-dashboard.png" width="49%" alt="Liquid HUD dashboard with the AMD red theme: live FPS, GPU temperature, GPU power, six telemetry tiles, overlay preview, quick layouts and hardware summary">
  <img src="docs/new-dashboard-nvidia.png" width="49%" alt="Liquid HUD dashboard with the NVIDIA green theme on a GeForce RTX 4070">
</p>

## Highlights

- **Graphics card themes.** The app reads the graphics card name and picks a matching theme. NVIDIA cards get a bright green theme; AMD cards get a bright red theme. The accent, partner colour, glow and backdrop follow the theme in the dashboard, the overlay and the preview.
- **Your colours stay.** Pick a palette or custom colour in Overlay studio to keep your own look. Reset look returns to the graphics card theme.
- **NVIDIA and AMD support.** NVIDIA cards report GPU temperature, power, fan RPM and clocks through NVML. AMD cards use ADLX. No new service or driver is added.
- **Four clear sections.** Dashboard, Overlay studio, Profiles and System.
- **A real overlay strip.** Always on top, click-through, no focus steal and no taskbar button. `F9` toggles it, even inside a game.
- **English and Arabic.** The control center switches layout direction for Arabic.
- **Local only.** No telemetry, no background network calls and no auto-update. The only network request is the update check you press in System.

## Inside the app

### Dashboard

A live bento view of the machine: game FPS, GPU temperature ring, GPU power and six more readings, each with the last minute drawn as a line. A compact overlay preview, quick layouts and a hardware summary sit on the right.

### Overlay studio

A live game canvas shows the strip in place, next to an inspector for layout, anchor, style, colour, scale, opacity, chart mode and per-reading switches. Six strip finishes are included: Liquid, Terminal, Blueprint, Capsule, Brutal and Carbon. Eight accent palettes sit next to custom accent and partner colours.

<p align="center">
  <img src="docs/new-studio.png" width="900" alt="Overlay studio: a live game canvas with a seven-row strip and an inspector for layout, anchor, style, palette, scale and chart mode">
</p>

### Profiles

Save a look per executable and preview it in one click. In the desktop app, a matching game applies its profile automatically. A profile keeps its own colours, so it takes priority over the graphics card theme while it is active.

<p align="center">
  <img src="docs/new-profiles.png" width="900" alt="Six saved game profiles with colour art, executable names, style chips and preview buttons">
</p>

### System

Control the refresh rate, CSV logging, click-through, automatic overlay, the toggle hotkey, start with Windows and reduced motion. The same page holds the first-run guide, update check, diagnostics copy, settings export and import, and the language choice.

<p align="center">
  <img src="docs/new-system.png" width="49%" alt="System page: telemetry, overlay controls, startup options and app information">
  <img src="docs/new-guide.png" width="49%" alt="First-run guide with three cards: show or hide the strip, recover the cursor, and demo data in the browser">
</p>

### The overlay strip

The strip shows up to ten readings in a compact panel. It warms toward the brand hot colour as load and heat rise, so an NVIDIA card stays lime-green and an AMD card stays red at full load.

<p align="center">
  <img src="docs/new-overlay.png" width="220" alt="The Liquid HUD overlay strip with seven readings and line charts">
</p>

- **Tabs:** click Dashboard, Overlay studio, Profiles or System, or focus a tab and use the arrow keys, Home or End.
- **Global toggle:** `F9` shows and hides the strip in a game. Change it in System.
- **Settings window keys:** `F10` toggles click-through, `F11` cycles the anchor corner, `F12` cycles the strip style.
- **Escape:** cancels hotkey capture and closes the first-run guide.
- **Click-through recovery:** while the strip ignores the mouse, `Ctrl + Alt + H` gives the cursor back to the window.
- **Screen readers:** switches use `role="switch"` and `aria-checked`; sliders announce their percentage; colour fields, tabs and buttons have names; the first-run guide is a modal dialog that keeps focus inside.

## Use it in a browser

The interface runs on its own with clearly labelled demo readings. No build step is needed for the preview:

```
npm run preview
```

Then open `http://localhost:3000`. Add `?role=overlay` to see the strip alone, the way the overlay window shows it.

The preview uses the same `hud_logic.js`, `i18n.js` and `app.js` as the desktop app. Demo data is deterministic and realistic; it never replaces real readings inside the Tauri app.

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

## Download

Get the latest installer and portable executable from [GitHub Releases](https://github.com/Styxiasy/AMD-Liquid-HUD/releases). Release notes live in [docs/release-notes](docs/release-notes).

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

## Project layout

```
web/index.html                 semantic shell for all four sections and the overlay root
web/styles.css                 one stylesheet, CSS variables, every strip finish
web/hud_logic.js               pure, deterministic logic shared by the page and tests
web/i18n.js                    English and Arabic interface text
web/app.js                     runtime: one polling loop, cached DOM, Tauri bridge
web/tests/hud_logic.test.js    30 pure logic tests (npm test)
scripts/smoke-test.js          headless browser smoke test (npm run test:smoke)
web/fonts.css, web/fonts/      bundled Inter and Space Grotesk, offline
src-tauri/src/                 Rust desktop backend (PDH, ADLX, NVML, PawnIO, ETW, windows)
src-tauri/capabilities/        window permissions
docs/new-*.png                 screenshots of the 4.4 interface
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

## Security

- **No injection.** The app does not read or write another process, hook APIs, inject a DLL or bundle a driver. See [docs/no-injection.md](docs/no-injection.md).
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
