# AMD Liquid HUD

A desktop overlay that shows GPU, CPU and memory readings in a glassy HUD panel.
Built with Tauri 2: a Rust backend, the WebView2 webview that ships with Windows,
and a single HTML file for the interface. No Electron, no driver of its own, and
no AMD SDK linked into the build.

<img src="docs/screenshot.png" alt="The AMD Liquid HUD panel: GPU load, CPU load, memory and VRAM, with dashes for the values the machine could not report" width="480">

<sub>Interface preview with sample readings. In the app the badge reads `USER-MODE` and the numbers come from the sensor layer below. Any value the machine cannot report stays at `--`.</sub>

## What it does

- Reads GPU load, VRAM use, CPU load, CPU clock and RAM straight from Windows,
  in Rust, from user-mode sources.
- Reads GPU temperature, hotspot, board power, fan speed and the GPU and VRAM
  clocks from ADLX, AMD's monitoring library, which the graphics driver already
  puts on the machine. The app loads it at runtime and reads it in-process.
- Draws them in the HUD: five layouts (corner, bar, vertical, minimal, game
  overlay), six themes, a frame and background of your choosing, always-on-top,
  and an optional click-through mode for gaming.
- Keeps the interface file exactly as designed. The app supplies the numbers and
  the window; it does not restyle the panel.

## Readings: what is real, and what is not

| Value | Shown | Source |
| --- | --- | --- |
| GPU load | real | PDH `\GPU Engine(*)\Utilization Percentage`, 3D engines summed per adapter, busiest adapter reported |
| VRAM used | real | PDH `\GPU Adapter Memory(*)\Dedicated Usage` |
| VRAM total | real | display adapter registry value `HardwareInformation.qwMemorySize` |
| CPU load | real | `GetSystemTimes` deltas |
| CPU clock | real | PDH `\Processor Information(_Total)\% Processor Performance` x the processor's nominal clock |
| RAM used / total | real | `GlobalMemoryStatusEx` |
| GPU name | real | display adapter registry value `DriverDesc` |
| CPU name | real | `ProcessorNameString` |
| GPU temperature | real, when ADLX is available | ADLX `GPUTemperature`, degrees C, sampled every 500 ms |
| GPU hotspot | real, when ADLX is available | ADLX `GPUHotspotTemperature`, degrees C |
| GPU power | real, when ADLX is available | ADLX `GPUPower`, watts |
| Fan speed | real, when ADLX is available | ADLX `GPUFanSpeed`, RPM |
| GPU clock, VRAM clock | real, when ADLX is available | ADLX `GPUClockSpeed` and `GPUVRAMClockSpeed`, MHz |
| CPU temperature | real on AMD Ryzen, when PawnIO is installed and the app runs as administrator; `--` otherwise | AMD Tctl register (SMN 0x59800) read through the PawnIO driver, see below |
| Game FPS, frame time | real, when the frame counter can start | Event Tracing for Windows: `Microsoft-Windows-DXGI` Present_Start (event 42) and `Microsoft-Windows-D3D9` Present_Start (event 1), counted per process. Without the permission described below it stays `N/A` |

"when ADLX is available" is a real condition, and the section below says what it
means. When it is not, those six values show `--`. The app reports nothing rather
than a made-up number, and the panel draws a dash.

## The GPU sensors: ADLX

Temperature, hotspot, power, fan speed and the two clocks are not something
Windows hands to desktop programs. AMD's graphics driver ships a library that
reports them, `amdadlx64.dll` (ADLX, the AMD Device Library eXtension), and it is
already on the machine in `C:\Windows\System32` whenever a current AMD driver is
installed. The HUD reads it directly:

- **Loaded at runtime.** `LoadLibraryW("amdadlx64.dll")` when the app starts, and
  `ADLXInitialize` resolved with `GetProcAddress`. Nothing is linked at build
  time, so the app still builds and runs on a machine without the library.
- **In-process, user-mode.** The readings come from the library's own interfaces
  called from inside this app. Nothing is installed, nothing is injected into
  another process, there is no kernel component and no service, and the AMD
  driver is used as it is already installed, not modified.
- **Sampled gently.** One reading every 500 ms. On exit the metrics objects are
  released, `ADLXTerminate` is called and the DLL is unloaded.

It is not always available. These are the cases where those six values stay `--`:

- a non-AMD GPU, or an AMD card older than the ADLX support line;
- a driver with no ADLX in it, or an ADLX older than the one this build was
  written against (the app asks the driver for its own version and retries
  through `ADLXInitializeWithIncompatibleDriver` before giving up);
- a GPU that does not expose a sensor, such as the integrated GPU on a Ryzen
  laptop, in which case the app moves on to the next adapter;
- the library refusing to start for any other reason.

Every attempt and its result is written to
`%LOCALAPPDATA%\AMDLiquidHUD\adlx.log`, so a dash can be explained afterwards
instead of guessed at. Whatever happens there, every other reading keeps working
and the app never breaks because a sensor is missing.

## CPU temperature: PawnIO (optional)

Windows gives ordinary programs no CPU die temperature, so this one value needs a
driver. The HUD does not ship or install one. If you want the value:

1. Install PawnIO from https://pawnio.eu (a signed kernel driver, UAC prompt).
2. Run the HUD as administrator (the start-with-Windows task already does).

The HUD then loads the signed `AMDFamily17` module (unmodified, from the
official PawnIO.Modules release, LGPL 2.1, see `src-tauri/modules/`) and reads
one fixed register, the Ryzen's current Tctl temperature, once a second. It
only reads. Without PawnIO, without administrator rights, or on a non-AMD CPU,
the value stays `--` and every other reading is unaffected. The reason is in
`%LOCALAPPDATA%\AMDLiquidHUD\cputemp.log`.

## No driver of its own

This project ships no driver and installs nothing. There is no kernel component,
no driver installation step, no service, and no injection into other processes.
The numbers come from what the machine already publishes: Windows performance
counters and registry values, two Win32 calls, Windows Event Tracing, and AMD's
own monitoring library loaded at runtime for the six values Windows does not
expose.

If a value cannot be read on a machine, it is not shown. That is the whole rule.

## FPS, and the one permission it needs

The frame counter reads the same Event Tracing for Windows (ETW) providers that
Intel's PresentMon reads. Every `Present` a game issues raises one event; the
app counts them per process, reports the foreground window's process, and falls
back to the process presenting the most frames. Frame time is the gap between
consecutive presents.

Nothing is injected into the game, no driver is installed, and the game's memory
is never touched. ETW is a Windows tracing facility the app subscribes to; it
writes nothing.

The catch is permission. Windows only lets administrators and members of the
**Performance Log Users** group control a trace session, so the counter needs
one of these:

- **Start with Windows from the startup task** (below). The task runs the app
  elevated at sign-in, so FPS works with no prompt.
- **Join Performance Log Users once.** Run this from an administrator prompt and
  sign out and back in:

  ```
  net localgroup "Performance Log Users" "%USERNAME%" /add
  ```

- **Run the app as administrator** for that session.

If none of these is true, the app still runs, every other reading still works,
and the FPS card stays at `N/A`. That is deliberate: no invented numbers.

Real-time ETW buffers flush once a second at best, so the FPS figure trails the
game by about a second. Frame times are exact once they arrive.

## Appearance

Everything about how the panel looks is in the settings (the gear button):

- **Frame**: None, Hairline or Glow. None is the default: no border line and no
  shadow, the panel simply floats. Glow puts a soft accent halo around it.
- **Background**: Glass, Solid or Clear. Clear draws only the tiles and the
  text, with nothing behind them.
- **Backdrop blur**: on or off. Off costs the GPU less, which matters while a
  game is running.
- **Corner radius**: 0 to 28 px, so the panel can be a rounded card or a
  rectangle.
- **Glass opacity** and **Scale**: how solid the panel is and how big the whole
  thing is.
- **Layout**: Compact bar, Corner panel, Vertical, Minimal. (The game overlay
  is no longer a layout you pick here: it is the separate strip, and it appears
  on its own when a game starts.)

The window itself is undecorated and Windows draws no shadow around it, so
there is no title bar and no outline of any kind.

Settings: the gear button in the header, or right-click anywhere on the panel.
In the game overlay strip, drag it by its body to move it.

Readings (v2.8.0): GPU load, GPU temperature, GPU power, GPU hotspot, GPU fan
speed, GPU memory in MB, CPU load, CPU temperature, RAM and game FPS. Each one
has a switch under **Readings shown** and its own card, so the in-game strip
shows exactly the ones you leave on.

Two definitions, so the numbers can be compared honestly:

- **CPU load** is the total processor time in use across every logical
  processor, busy over elapsed, where busy is kernel plus user minus idle. That
  is the figure Task Manager shows, measured over a full second.
- **Game FPS** counts presents of the game in front, with the second event a
  single frame can produce ignored (a Direct3D 9 game on Windows 10 presents
  through the 9-on-12 layer and appears on both the D3D9 and DXGI providers).
  What it cannot do is tell a frame the game queued from a frame the screen
  showed, so a game that renders ahead of the display can read higher here than
  in a driver-level overlay.

Readings and looks (v2.5.0): switch each reading on or off, pick a font and a custom accent colour, show a last-minute graph on each reading, set the temperature and power levels where a reading turns amber and red, and use the Mini layout for just two numbers in a corner. The Size slider scales text and panel together.

Styles (Settings > Style): Liquid glass (the original), Terminal, Blueprint, Capsule, Brutal and Carbon. Each changes shapes, type and how the accent is used; the accent colour picker applies to all of them.

Keys: `F9` game overlay on and off (changeable under **System**, and it works
while a game is in front), `F10` click-through, `F11` next layout, `F12` next
theme.

## Two windows (v2.7.0)

The app is now two windows, the way the tools it competes with work:

- **The settings window** is the panel with the gear and the drawer. This is the
  one you configure.
- **The in-game strip** is a separate window that lives over the game, anchored
  at the top of the chosen screen edge. It is fixed in place, it cannot be clicked, dragged, focused or resized, and the
  mouse passes straight through it to the game. It has no buttons at all.

When a fullscreen game takes the foreground the settings window minimizes and
the strip appears on its own. The overlay hotkey brings a minimized settings
window back when no game is running, so the app can never end up minimized with
no way to reach it. When the game ends the strip disappears and the
settings window comes back without stealing the focus. The overlay hotkey shows
and hides the strip at any time, including inside a game.

The strip draws no animated background and no backdrop blur: over a running
game those cost frames and can make the card whine. The frame-timing session
behind the FPS reading also runs only while a game is in front and the FPS
reading is switched on, instead of for as long as the app is open.

System (v2.6.0): **Start with Windows** creates or removes the logon task - it
asks Windows for administrator approval, because the task runs elevated.
**Overlay hotkey** records any key combination; a bare key must be a function
key, so a letter never fires while typing or gaming. **Log every reading to a
CSV file** appends one row per refresh to
`%LOCALAPPDATA%\AMDLiquidHUD\logs\readings-<date>.csv`, empty cell for a
missing value, stops at 200 MB.

Per-game profiles (v2.6.0): type the game's program name (`game.exe`, the
window title is not enough), press **Save look**, and the current layout,
style, colours and readings are stored for that game. It switches on when that
program is the fullscreen window in front and back to the usual look when it
closes. Edits made while a profile is active belong to the profile.

## Game overlay

`F9` switches the HUD into a narrow strip: one row per metric, pinned against
the left or right screen edge, anchored at the top, at its own opacity (62% by
default, adjustable separately from the panel). Pick the edge and the opacity
under **Game overlay** in the settings.

It also switches itself. While a game is in the foreground the strip comes up,
and when the game closes the HUD goes back to the layout you were using. Turn
that off with **Auto overlay when a game starts** if you would rather drive it
with F9.

What it can and cannot cover:

- **Borderless windowed games**: the strip shows, because it is an ordinary
  always-on-top window and the game is too.
- **Exclusive fullscreen games**: it does not show. That mode hands the display
  to the game and Windows hides every other window, this one included. Set the
  game to borderless windowed or fullscreen windowed and the strip appears.

Nothing here injects into the game, hooks its rendering or reads its memory.
The switch is decided from three facts about the window that has focus: its
size, its position, and whether it is a tool window. A maximised desktop window
does not pass, because it is slightly larger than its monitor and does not start
at the monitor origin.

## Run it

Windows 10 or 11, 64-bit, with an AMD graphics driver if you want the GPU
temperature, hotspot, power, fan and clock values.

1. Download the latest build from the
   [Releases page](https://github.com/Styxiasy/amd-liquid-hud/releases/latest):
   - `amd-liquid-hud.exe`, portable, no installation
   - `AMD.Liquid.HUD_2.8.0_x64-setup.exe`, the installer
2. Run it. If Windows reports a missing WebView2 runtime, install the free
   Microsoft Edge WebView2 runtime and start the app again.
3. The gear button opens the settings: layout, theme, frame, background, blur,
   radius, opacity, scale, the game overlay, always-on-top and click-through.

Click-through makes the window ignore the mouse. While it is on, press
`Ctrl + Alt + H` to give input back to the window.

## Build from source

Windows with Rust (stable), Node 20+ and the WebView2 runtime:

```
npm install
npm run tauri build
```

Output:

- `src-tauri/target/release/amd-liquid-hud.exe`
- `src-tauri/target/release/bundle/nsis/AMD Liquid HUD_2.5.0_x64-setup.exe`

The same two files are produced by the GitHub Actions workflow on
`windows-latest` (`.github/workflows/build-windows.yml`) on every push to
`main`. No AMD SDK is needed to build: the ADLX entry points are resolved at
runtime, not at compile time.

## Starting with Windows

The app can register a Scheduled Task named **AMD Liquid HUD** that starts it at
sign-in with the highest available privileges, which is what makes the frame
counter work without a prompt at every boot.

- On first run it offers this once. Choosing Yes asks Windows for administrator
  approval a single time; after that, Windows starts the app silently.
- From a command prompt, without the offer:

  ```
  "C:\path\to\amd-liquid-hud.exe" --install-autostart
  ```

- To remove it again:

  ```
  "C:\path\to\amd-liquid-hud.exe" --remove-autostart
  ```

  or delete the task in Task Scheduler, or from an administrator prompt:
  `schtasks /Delete /TN "AMD Liquid HUD" /F`

Only one copy runs at a time: if the task starts the app while it is already
open, the second copy exits immediately. If you never enable the task, nothing
else changes; the app simply runs with the permissions you gave it.

## Project layout

```
web/index.html              the interface (both windows; v2.7.0 splits the strip out)
src-tauri/src/shell.rs       the two windows and the passive in-game strip
web/fonts.css, web/fonts/   the two fonts, bundled so the look holds offline
src-tauri/src/lib.rs        window commands, click-through, window sizing and edge pinning
src-tauri/src/cputemp.rs     CPU temperature through PawnIO (optional)
src-tauri/src/csvlog.rs      the optional CSV log
src-tauri/src/game.rs        fullscreen game detection and the program name
src-tauri/src/game.rs       fullscreen-game detection for the automatic overlay
src-tauri/src/hardware.rs   the user-mode sensor layer
src-tauri/src/adlx.rs       GPU temperature, hotspot, power, fan and clocks via ADLX
src-tauri/src/fps.rs        ETW frame counter (FPS and frame time)
src-tauri/src/autostart.rs  the logon task and the single-instance guard
src-tauri/tauri.conf.json   window and bundle configuration
.github/workflows/          the Windows build
```

## البدء السريع

1. من صفحة **Releases** في هذا المستودع نزّل `amd-liquid-hud.exe` (يعمل بدون تثبيت)
   أو ملف `-setup.exe` للتثبيت.
2. شغّل الملف. إذا طلب ويندوز حزمة WebView2 ثبّتها مرة واحدة، ثم افتح البرنامج.
3. زر الترس يفتح الإعدادات: شكل اللوحة، الثيم، الإطار (بدون إطار افتراضياً)،
   الخلفية، التمويه، استدارة الأطراف، الشفافية، الحجم، وضع الأوفرلاي، التثبيت فوق
   النوافذ، والنقر من خلال النافذة. للخروج من وضع النقر من خلال اضغط `Ctrl + Alt + H`.
4. وضع الأوفرلاي: زر `F9` يحوّل اللوحة إلى شريط صغير على يمين أو يسار الشاشة بشفافية
   62% تقريباً، ويظهر تلقائياً لما تشغّل لعبة وتختفي لما تقفلها. يشتغل فوق الألعاب
   اللي على وضع Borderless windowed أو Fullscreen windowed. أما Fullscreen exclusive
   فويندوز يخفي كل النوافذ التانية فوقه، فحوّل اللعبة لـ Borderless windowed.
5. حرارة كرت الشاشة والهوت سبوت والطاقة وسرعة المروحة وترددات الكرت تأتي من مكتبة AMD
   الخاصة (`amdadlx64.dll`) التي تكون موجودة على الجهاز مع تعريف AMD. البرنامج يحمّلها
   أثناء التشغيل فقط، بدون تثبيت وبدون تعديل التعريف. إذا لم تكن المكتبة موجودة أو لم
   يدعمها الكرت تظهر هذه القيم `--`، والسبب مكتوب في
   `%LOCALAPPDATA%\AMDLiquidHUD\adlx.log`.
6. حرارة المعالج تظهر دائماً `--` لأن ويندوز لا يعطي البرامج العادية قراءة حرارة
   المعالج. البرنامج لا يخترع أرقاماً أبداً.
7. عدّاد الـ FPS يحتاج صلاحية تتبع إطارات من ويندوز. عند أول تشغيل يعرض البرنامج سؤالاً
   لتشغيله مع بدء ويندوز كمهمة مجدولة بصلاحيات المدير: وافق مرة واحدة، وبعدها يبدأ مع
   ويندوز بدون أي نافذة موافقة. لإلغاء ذلك استخدم `--remove-autostart` أو احذف المهمة
   من Task Scheduler.
8. رقم الـ FPS يتأخر حوالي ثانية عن اللعبة، لأن ويندوز يسلّم أحداث التتبع مرة كل ثانية.

## Status

The app compiles in CI on `windows-latest` and produces the portable exe and the
NSIS installer. What CI proves is that it builds; running it on a particular
machine, and what that machine's counters report, is outside what CI can check.

That matters most for the two parts that depend on the machine: the ETW frame
counter needs the session permission described above, and the ADLX readings need
an AMD driver with a supported GPU. Neither has been exercised on real hardware
by this repository's CI. If the six ADLX values stay at `--` on your machine,
`%LOCALAPPDATA%\AMDLiquidHUD\adlx.log` says why.
