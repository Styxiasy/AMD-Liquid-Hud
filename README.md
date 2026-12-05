# AMD Liquid HUD

A desktop overlay that shows GPU, CPU and memory readings in a glassy HUD panel.
Built with Tauri 2: a Rust backend, the WebView2 webview that ships with Windows,
and a single HTML file for the interface. No Electron, no driver, no vendor SDK.

<img src="docs/screenshot.png" alt="The AMD Liquid HUD panel: GPU load, CPU load, memory and VRAM, with dashes for the values that need a driver" width="480">

<sub>Interface preview with sample readings. In the app the badge reads `USER-MODE` and the numbers come from the sensor layer below. Values that cannot be read without a driver stay at `--`.</sub>

## What it does

- Reads GPU load, VRAM use, CPU load, CPU clock and RAM straight from Windows,
  in Rust, from user-mode sources only.
- Draws them in the HUD: three layouts (corner, bar, vertical), light and dark
  themes, always-on-top, and an optional click-through mode for gaming.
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
| GPU temperature | `--` | not exposed to user-mode programs; needs a driver or the vendor SDK |
| GPU hotspot | `--` | same |
| GPU power | `--` | same |
| Fan speed | `--` | same |
| GPU clock, VRAM clock | `--` | same |
| CPU temperature | `--` | Windows gives ordinary programs no CPU die temperature |
| Game FPS, frame time | real, when the frame counter can start | Event Tracing for Windows: `Microsoft-Windows-DXGI` Present_Start (event 42) and `Microsoft-Windows-D3D9` Present_Start (event 1), counted per process. Without the permission described below it stays `N/A` |

The `--` rows are deliberate. The app reports nothing rather than a made-up
number, and the panel draws a dash.

## Run it

Windows 10 or 11, 64-bit.

1. Download the latest build from the
   [Releases page](https://github.com/Styxiasy/amd-liquid-hud/releases/latest):
   - `amd-liquid-hud.exe`, portable, no installation (6.5 MB)
   - `AMD.Liquid.HUD_2.0.0_x64-setup.exe`, the installer (1.9 MB)
2. Run it. If Windows reports a missing WebView2 runtime, install the free
   Microsoft Edge WebView2 runtime and start the app again.
3. The gear button opens the settings: layout, theme, always-on-top, and
   click-through.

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
- `src-tauri/target/release/bundle/nsis/AMD Liquid HUD_2.0.0_x64-setup.exe`

The same two files are produced by the GitHub Actions workflow on
`windows-latest` (`.github/workflows/build-windows.yml`) on every push to
`main`.

## No driver access

This project does not install or talk to a driver. There is no kernel component,
no driver installation step, no ADLX or AMD driver SDK, no injection into other
processes, and nothing that touches GPU or chipset drivers. Everything comes from
what Windows already publishes to ordinary desktop programs: performance
counters, the registry, and two Win32 calls.

If a value needs a driver, it is not shown. That is the whole rule.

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
web/index.html              the interface, unchanged
web/fonts.css, web/fonts/   the two fonts, bundled so the look holds offline
src-tauri/src/lib.rs        window commands, click-through, window sizing
src-tauri/src/hardware.rs   the user-mode sensor layer
src-tauri/src/fps.rs        ETW frame counter (FPS and frame time)
src-tauri/src/autostart.rs  the logon task and the single-instance guard
src-tauri/tauri.conf.json   window and bundle configuration
.github/workflows/          the Windows build
```

## البدء السريع

1. من صفحة **Releases** في هذا المستودع نزّل `amd-liquid-hud.exe` (يعمل بدون تثبيت)
   أو ملف `-setup.exe` للتثبيت.
2. شغّل الملف. إذا طلب ويندوز حزمة WebView2 ثبّتها مرة واحدة، ثم افتح البرنامج.
3. زر الترس يفتح الإعدادات: شكل اللوحة، الثيم، التثبيت فوق النوافذ، والنقر من خلال
   النافذة (لعبة بدون إزعاج). للخروج من وضع النقر من خلال اضغط `Ctrl + Alt + H`.
4. الأرقام التي تظهر `--` لا يمكن قراءتها بدون درايفر، وهذا مقصود: البرنامج لا يلمس
   الدرايفرات ولا يعرض أرقاماً غير حقيقية.
5. عدّاد الـ FPS يحتاج صلاحية تتبع إطارات من ويندوز. عند أول تشغيل يعرض البرنامج سؤالاً
   لتشغيله مع بدء ويندوز كمهمة مجدولة بصلاحيات المدير: وافق مرة واحدة، وبعدها يبدأ مع
   ويندوز بدون أي نافذة موافقة. لإلغاء ذلك استخدم `--remove-autostart` أو احذف المهمة
   من Task Scheduler.
6. رقم الـ FPS يتأخر حوالي ثانية عن اللعبة، لأن ويندوز يسلّم أحداث التتبع مرة كل ثانية.

## Status

The app compiles in CI on `windows-latest` and produces the portable exe and the
NSIS installer. What CI proves is that it builds; running it on a particular
machine, and what that machine's counters report, is outside what CI can check.
The ETW frame counter in particular needs the session permission described
above, and has not been exercised on real hardware by this repository's CI.
