# AMD Liquid HUD

A HUD for Windows that shows what your GPU and CPU are doing: a glass panel for
the desktop, and a slim strip that stays on screen over a running game. Every
reading draws its own last minute as a line, and the panel's colour follows how
hard the machine is working.

Built with Tauri 2: a Rust backend, the WebView2 runtime Windows already has, and
one HTML file for the interface. No Electron, no driver of its own, and nothing
injected into any game.

<p align="center">
  <img src="docs/strip.png" width="250" alt="The in-game strip: game FPS, GPU load, GPU temperature, GPU power, hotspot, fan speed, GPU memory, CPU load, CPU temperature and system memory, each with a line chart of its last minute beside the number">
</p>

<p align="center"><sub>The in-game strip, shown with the app's built-in sample readings.</sub></p>

## Install

Download from the [latest release](https://github.com/Styxiasy/amd-liquid-hud/releases/latest):

- `AMD.Liquid.HUD_<version>_x64-setup.exe`: the installer. It installs for every
  user into `C:\Program Files\AMD Liquid HUD`, so Windows asks for permission
  once, at install.
- `amd-liquid-hud.exe`: portable, no installation. Start with Windows is only
  offered by the installed copy, because a task that runs a program at sign-in
  with administrator rights must not point at a folder you can write to.

Installing a newer build over an older one replaces it in place and keeps your
settings. Installing over a build from before 3.1.1, which installed for your
account only, first removes that build: its folder, its shortcuts, its entry in
Apps and Features and its logon task. The old build's own uninstaller is not run
to do it, because it sits in a folder you can write to and the installer runs as
administrator; the installer does that work itself.

Uninstalling from Apps and Features removes the program, the shortcuts, the
logon task and the app's own entry, and asks whether to delete your settings,
your per-game profiles and the logs.

The settings gear in the header opens the panel; right-clicking the panel does
the same.

## Requirements

- **Windows 10 or 11, 64-bit.** The WebView2 runtime is needed; it ships with
  Windows 11 and current Windows 10, and the app tells you if it is missing.
- **An AMD GPU with a current Adrenalin driver** for the six ADLX readings:
  GPU temperature, hotspot, power, fan speed, GPU clock and VRAM clock. On any
  other card those six show a dash and everything else keeps working.
- **Optional:** [PawnIO](https://pawnio.eu) plus running as administrator for
  CPU temperature. Windows gives ordinary programs no CPU die temperature, so
  this one value needs a signed driver the app does not ship.
- **Optional:** membership of the **Performance Log Users** group, or running
  elevated, for the FPS reading. Windows only lets those accounts control an
  ETW trace session. Without it the FPS card stays at `N/A`.

## Readings

Ten readings, each with its own card, its own switch, and a place in the strip:

<p align="center">
  <img src="docs/readings-modes.png" width="500" alt="One reading, GPU temperature, shown three ways: with its last minute drawn as a line beside the number, with the plain fill bar under it, and with the number alone">
</p>

<p align="center"><sub>The same card with its last minute as a line, as a fill bar, and as the number alone, from top to bottom.</sub></p>

| Reading | Where it comes from |
| --- | --- |
| GPU load, GPU memory in use | Windows performance counters: `GPU Engine`, `GPU Adapter Memory` |
| GPU memory total, GPU name, CPU name | display adapter registry values |
| GPU temperature, hotspot, power, fan speed, GPU and VRAM clocks | ADLX, AMD's monitoring library, loaded at run time |
| CPU load, CPU clock | `GetSystemTimes`, and the processor performance counter |
| Memory in use and total | `GlobalMemoryStatusEx` |
| CPU temperature | the Ryzen Tctl register through PawnIO (optional) |
| Game FPS and frame time | ETW frame events from the DXGI and D3D9 providers |

A value that cannot be read on your machine shows a dash. The app never fills a
gap with a made-up number.

Two definitions, so the numbers can be compared honestly:

- **CPU load** is the total processor time in use across every logical
  processor, busy over elapsed, with idle excluded. That is the figure Task
  Manager shows, measured over about a second.
- **Game FPS** counts the presents the game in front issues, ignoring the second
  event a single frame can raise. A game that renders ahead of the display can
  read a little higher here than in a driver-level overlay, because a queued
  frame cannot be told from a displayed one.

## The in-game strip

- **Its own window.** Always on top, click-through, and it never takes the
  focus. The mouse goes straight through it to the game, so it cannot be clicked
  or dragged by accident.
- **Placed in the game's window**, in any of the four corners, so it moves with
  the game instead of sitting at a fixed spot on the desktop.
- **Shows and hides itself.** It appears when a game takes the foreground and
  goes away when the game does. `F9` toggles it at any time, including inside a
  game, and the hotkey is changeable.
- **A minute of history in every row.** Each reading draws its own last minute
  as a line next to the number, so a spike shows as it happens. A reading that
  stops reporting leaves a gap in its line instead of dropping to zero, and a
  reading that barely moves is not stretched to fill the box.
- **Only what you asked for.** Each reading has a switch, and there are
  one-click presets for a competitive three-row strip, a balanced seven, or all
  ten.

What it can and cannot cover:

- **Borderless or windowed games:** the strip shows, because it is an ordinary
  always-on-top window and so is the game.
- **Exclusive fullscreen:** it does not show. That mode hands the display to the
  game and Windows hides every other window. Set the game to borderless
  fullscreen and the strip appears. The settings window says so when it detects
  that a game has taken the display this way.

<p align="center">
  <img src="docs/fullscreen.png" width="700" alt="Diagram: in a borderless game window the strip draws over the game, while in exclusive fullscreen the game owns the display and the strip cannot show">
</p>

<p align="center"><sub>Diagram, not a screenshot: why the strip draws over a borderless game and cannot show in exclusive fullscreen.</sub></p>

Nothing here hooks the game, injects into it, or reads its memory. Whether a
game is in front is decided from the focused window's size, position and style.

## Settings

<p align="center">
  <img src="docs/settings.png" width="420" alt="The settings drawer on the Themes tab, showing the chart choice - line chart, bar or off - and the switch that lets the accent colour follow the load">
</p>

<p align="center">
  <img src="docs/game-tab.png" width="420" alt="The Game tab of the settings drawer: the three tabs, the Competitive, Balanced and Everything presets, the corner and opacity controls, and a switch for each reading">
</p>

<p align="center"><sub>The Game tab: the presets that choose how many readings the strip shows, and a switch for each one.</sub></p>

- **Its own title bar:** the settings window draws minimise, maximise and close
  itself, drags by the bar, resizes from any edge, and still snaps, restores from
  the taskbar, and closes with `Alt + F4`.
- **Three tabs:** Game, Themes, System.
- **The strip:** four corners, its own opacity, one-click presets for how many
  readings it shows.
- **The look:** six styles (Liquid glass, Terminal, Blueprint, Capsule, Brutal,
  Carbon), eighteen accent colours, frame (none, hairline, glow), background
  (glass, solid, clear), backdrop blur, corner radius, opacity and scale.
- **Chart in each card:** the last minute as a line, the plain fill bar, or the
  number on its own. A strip saved with the old graph switch off opens on bars,
  the way it looked before.
- **Colour that follows the load:** at rest the accent is the theme's own
  colour; as GPU load, CPU load and the two temperatures climb it moves toward
  red, and it settles back as they fall. It never overrides a game's colour, it
  only moves away from it. Turn it off and the theme's accent is used exactly as
  it was.
- **Per-game profiles:** save a look against a game's executable name and it
  switches on while that game is in front. Twenty-two popular games also have a
  strip colour picked for them, which you can turn off.
- **System:** start with Windows, a custom overlay hotkey, and an optional CSV
  log of every reading, one row per refresh.

Keys: `F9` shows and hides the strip (global, works inside a game). `F10`
click-through, `F11` next layout, `F12` next theme, `Esc` closes the drawer.
While click-through is on, `Ctrl + Alt + H` gives the mouse back to the window.

<p align="center">
  <img src="docs/styles.png" width="700" alt="The same reading card drawn in each of the six styles: Liquid glass, Terminal, Blueprint, Capsule, Brutal and Carbon">
</p>

<p align="center"><sub>The six styles, left to right and top to bottom: Liquid glass, Terminal, Blueprint, Capsule, Brutal, Carbon.</sub></p>

## How it reads the hardware without a driver

The app ships no driver, installs no service, and injects nothing into other
processes. Every number comes from something the machine already publishes:

- **Windows performance counters and registry values** for GPU load, memory and
  the adapter names.
- **Two Win32 calls** for CPU load and system memory.
- **ADLX**, the library AMD's driver already puts in `System32`, loaded with
  `LoadLibraryW` and resolved with `GetProcAddress`. Nothing is linked at build
  time, so a machine without it still runs the app.
- **Event Tracing for Windows** for frames. The app subscribes to the same
  providers Intel's PresentMon uses and counts presents per process.

When a reading is unavailable, the reason is written to a log so a dash can be
explained instead of guessed at:

- `%LOCALAPPDATA%\AMDLiquidHUD\adlx.log`
- `%LOCALAPPDATA%\AMDLiquidHUD\cputemp.log`
- `%LOCALAPPDATA%\AMDLiquidHUD\logs\readings-<date>.csv` when the CSV log is on

## Security

- **The overlay is an ordinary always-on-top window.** The application never
  injects into, reads from, or writes to another process: no memory reads or
  writes, no remote threads, no DLL injection, no global or API hooks, no
  anti-cheat evasion, and no driver of its own. It asks Windows for one thing
  about another process, the name of the game in front, with the read-only
  query right, and it reads CPU temperature through the PawnIO driver only if
  you installed it yourself. That driver is your install, not this app's: it is
  never bundled, downloaded or updated by the app, and without it everything
  else works with a dash for the temperature. A kernel driver loaded by another
  program can be visible to anti-cheat software, so whether to install PawnIO is
  your call and the app never works around a protection. `docs/no-injection.md`
  states the rule and lists the calls that are out, so a later change that
  needs one is a design change rather than a detail.
- **Nothing runs from a folder an ordinary program can write.** The logon task
  runs with the privileges the frame counter needs, so the program it starts
  must live where only an administrator can put a file. That is why the app
  installs per machine into Program Files rather than into your own folder, why
  the portable copy is refused the task, and why installing over an old per-user
  build leaves it alone instead of running the uninstaller inside it or
  deleting its folder. No code from a
  folder you can write to is executed with administrator rights anywhere in the
  install, the upgrade or the uninstall.
- **The logon task is registered from memory.** Its definition goes to the Task
  Scheduler directly, so it never sits in a file that another program could
  replace before an administrator registers it, and the system tool used for
  the task is located by Windows rather than through an environment variable.
- **The graphics library is loaded from the system folder only**, by name with
  the search restricted to it, so a copy left next to the app is never picked up.
- **The CPU temperature module is compiled into the app** and handed to the
  signed PawnIO driver in memory. There is no file on disk for anything to
  replace.
- **No network access.** The build contains no HTTP client, no telemetry and no
  update check, and the fonts are bundled rather than fetched.
- **No auto-update.** A fix reaches you when you install a newer build, which is
  the trade for having no updater that could itself be attacked. Watch the
  releases page for one.

## Build from source

Windows with Rust (stable), Node 20+ and the WebView2 runtime:

```
npm install
npm run tauri build
cargo test --manifest-path src-tauri/Cargo.toml
```

Output:

- `src-tauri/target/release/amd-liquid-hud.exe`
- `src-tauri/target/release/bundle/nsis/AMD Liquid HUD_<version>_x64-setup.exe`

No AMD SDK is needed to compile: the ADLX entry points are resolved at run time,
so the app builds on a machine that has never seen an AMD driver. The GitHub
Actions workflow in `.github/workflows/` does the same on `windows-latest` for
every push to `main`, and publishes both files.

## Project layout

```
web/index.html                     the interface for both windows
web/fonts.css, web/fonts/          the two fonts, bundled so the look holds offline
src-tauri/src/lib.rs               commands, window sizing, click-through, hotkey
src-tauri/src/shell.rs             the two windows, strip placement, foreground watcher
src-tauri/src/game.rs              fullscreen game detection, exclusive-mode check
src-tauri/src/hardware.rs          the user-mode sensor layer
src-tauri/src/adlx.rs              GPU temperature, hotspot, power, fan and clocks
src-tauri/src/cputemp.rs           CPU temperature through PawnIO
src-tauri/src/fps.rs               ETW frame counter: FPS and frame time
src-tauri/src/csvlog.rs            the optional CSV log
src-tauri/src/autostart.rs         the logon task and the single-instance guard
src-tauri/capabilities/            which window may do what
src-tauri/modules/                 the PawnIO module (LGPL 2.1, unmodified)
.github/workflows/                 the Windows build and release
```

## Status

CI builds and tests it on `windows-latest` on every push, and proves the installer and the uninstaller work by installing the build and removing it silently, checking that the program, its entry, the settings, the logs and the logon task are all gone.

The ADLX readings and the frame counter are the two parts that depend on the machine; if either stays at a dash, the log named above says why.
