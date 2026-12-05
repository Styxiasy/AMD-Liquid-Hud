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
| Game FPS, frame time | `N/A` | needs a separate frame-time source; the app never infers FPS from its own refresh rate |

The `--` rows are deliberate. The app reports nothing rather than a made-up
number, and the panel draws a dash.

## Run it

Windows 10 or 11, 64-bit.

1. Open the **Releases** page of this repository and download either
   `amd-liquid-hud.exe` (portable, no installation) or the `-setup.exe`
   installer.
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

## Project layout

```
web/index.html              the interface, unchanged
web/fonts.css, web/fonts/   the two fonts, bundled so the look holds offline
src-tauri/src/lib.rs        window commands, click-through, window sizing
src-tauri/src/hardware.rs   the user-mode sensor layer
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

## Status

The app compiles in CI on `windows-latest` and produces the portable exe and the
NSIS installer. What CI proves is that it builds; running it on a particular
machine, and what that machine's counters report, is outside what CI can check.
