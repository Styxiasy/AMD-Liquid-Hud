/* Pure logic tests. Run with: npm test */
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const H = require("../hud_logic.js");
const I18N = require("../i18n.js");

test("a missing sample breaks the line instead of drawing through it", () => {
  const geometry = H.sparkGeometry([40, 42, null, 60, 62], 5);
  assert.equal((geometry.line.match(/M/g) || []).length, 2);
  assert.equal((geometry.area.match(/M/g) || []).length, 2);
  assert.ok(!geometry.line.includes("NaN"));
});

test("a full buffer spans the whole chart width", () => {
  const points = H.sparkPoints([10, 20, 30], 3);
  assert.deepEqual(points.map(point => point.split(",")[0]), ["0.0", "50.0", "100.0"]);
});

test("a half-full buffer keeps the newest sample at the right edge", () => {
  const points = H.sparkPoints([10, 20], 4);
  assert.deepEqual(points.map(point => point.split(",")[0]), ["66.7", "100.0"]);
});

test("a nearly flat line is not stretched into mountain range", () => {
  const points = H.sparkPoints([50, 50.4, 50.1], 3);
  const ys = points.map(point => Number(point.split(",")[1]));
  assert.ok(Math.max(...ys) - Math.min(...ys) <= 4.1);
});

test("one sample, no samples or all gaps draw nothing", () => {
  assert.deepEqual(H.sparkGeometry([42], 10), { line: "", area: "", points: [] });
  assert.deepEqual(H.sparkGeometry([null, null], 10), { line: "", area: "", points: [] });
  assert.deepEqual(H.sparkGeometry(null, 60), { line: "", area: "", points: [] });
});

test("long histories keep only the newest samples", () => {
  const series = Array.from({ length: 100 }, (_, index) => index);
  const geometry = H.sparkGeometry(series, 10);
  assert.equal(geometry.points.length, 10);
  assert.equal(geometry.points[0].split(",")[0], "0.0");
  assert.equal(geometry.points[9].split(",")[0], "100.0");
});

test("heat is zero at rest, one at the top, and ignores missing readings", () => {
  assert.equal(H.heat({ gpuLoad: 0, cpuLoad: 0, gpuTemp: 30, cpuTemp: 30 }), 0);
  assert.equal(H.heat({ gpuLoad: 100, cpuLoad: 100, gpuTemp: 100, cpuTemp: 100 }), 1);
  assert.equal(H.heat({ gpuLoad: null, gpuTemp: null }), 0);
  assert.ok(H.heat({ cpuLoad: 100 }) > 0.99);
  assert.ok(H.heat({ gpuLoad: 90, gpuTemp: 80 }) > H.heat({ gpuLoad: 30, gpuTemp: 50 }));
});

test("the accent stays exact at rest, moves toward hot at load, and is clamped", () => {
  assert.equal(H.accentFor("#18dcff", 0), "#18dcff");
  assert.equal(H.accentFor("#18dcff", -5), "#18dcff");
  assert.equal(H.accentFor("#18dcff", 4), H.accentFor("#18dcff", 1));
  assert.notEqual(H.accentFor("#18dcff", 1), "#18dcff");
  assert.ok(H.hexToRgb(H.accentFor("#18dcff", 1))[0] > H.hexToRgb("#18dcff")[0]);
});

test("the look follows the graphics card maker: green for NVIDIA, red for AMD", () => {
  const nvidia = H.gpuThemeFor("NVIDIA GeForce RTX 4070");
  assert.equal(nvidia.id, "nvidia");
  const green = H.hexToRgb(nvidia.accent);
  assert.ok(green[1] > green[0] && green[1] > green[2], "NVIDIA accent is not green");
  const amd = H.gpuThemeFor("AMD Radeon RX 7900 XTX");
  assert.equal(amd.id, "amd");
  const red = H.hexToRgb(amd.accent);
  assert.ok(red[0] > red[1] && red[0] > red[2], "AMD accent is not red");
  assert.ok(H.gpuThemeFor("NVIDIA GeForce GTX 1660"));
  assert.ok(H.gpuThemeFor("Radeon RX 7800 XT"));
  assert.equal(H.gpuThemeFor("Intel(R) Iris(R) Xe Graphics"), null);
  assert.equal(H.gpuThemeFor("Unknown GPU"), null);
  assert.equal(H.gpuThemeFor(null), null);
});

test("reactive heat keeps the brand hue when a hot colour is given", () => {
  const hot = H.accentFor(H.GPU_THEMES.nvidia.accent, 1, H.GPU_THEMES.nvidia.hot);
  const rgb = H.hexToRgb(hot);
  assert.ok(rgb[1] > rgb[0] && rgb[1] > rgb[2], "NVIDIA reactive accent left the green range");
  assert.equal(H.accentFor("#18dcff", 1), H.accentFor("#18dcff", 1, "#ff2d1f"));
});

test("auto theme is on by default and a saved off choice is kept", () => {
  assert.equal(H.defaultSettings().autoTheme, true);
  assert.equal(H.sanitizeSettings({}).autoTheme, true);
  assert.equal(H.sanitizeSettings({ autoTheme: false }).autoTheme, false);
});

test("a bad colour falls back instead of breaking a theme", () => {
  const theme = H.themeFromPair("not-a-colour", "#00ff00");
  assert.equal(theme.accent, "#ff4d5a");
  assert.equal(theme.second, "#00ff00");
  assert.match(theme.panel, /^\d{1,3},\d{1,3},\d{1,3}$/);
});

test("metric formatting uses honest dashes for missing values", () => {
  assert.equal(H.formatMetric("gpuTemp", null), "--");
  assert.equal(H.formatMetric("fps", null), "N/A");
  assert.equal(H.formatMetric("fan", 1480, true), "1,480");
  assert.equal(H.formatMetric("fan", 1480, false), "1480");
  assert.equal(H.formatMetric("vram", 8.24, false), "8.2");
  assert.equal(H.formatMetric("gpuLoad", 68.7, false), "69");
});

test("each preset selects the promised readings", () => {
  assert.equal(Object.values(H.showForPreset("minimal")).filter(Boolean).length, 3);
  assert.equal(Object.values(H.showForPreset("essential")).filter(Boolean).length, 7);
  assert.equal(Object.values(H.showForPreset("full")).filter(Boolean).length, 10);
  assert.equal(H.matchedPreset(H.showForPreset("minimal")), "minimal");
  assert.equal(H.matchedPreset(H.showForPreset("essential")), "essential");
  assert.equal(H.matchedPreset(H.showForPreset("full")), "full");
  const custom = H.showForPreset("minimal");
  custom.fan = true;
  assert.equal(H.matchedPreset(custom), "custom");
});

test("settings from storage are repaired, not trusted", () => {
  const s = H.sanitizeSettings({
    scale: 999,
    opacity: 5,
    pollInterval: 123,
    corner: "somewhere",
    skin: "exploded",
    accent: "red",
    second: "#12abEF",
    show: { gpuLoad: false, memory: false },
    hotkey: { vk: 2, ctrl: "yes" },
    profiles: [{ exe: "../bad.exe" }, { exe: "Game.EXE", name: " Game ", accent: "#abcdef" }]
  });
  assert.equal(s.scale, H.SCALE_MAX);
  assert.equal(s.opacity, H.OPACITY_MIN);
  assert.equal(s.pollInterval, 500);
  assert.equal(s.corner, "top-right");
  assert.equal(s.skin, "liquid");
  assert.equal(s.accent, "#ff4d5a");
  assert.equal(s.second, "#12abEF");
  assert.equal(s.show.ram, false);
  assert.equal(s.hotkey.vk, 120);
  assert.equal(s.hotkey.ctrl, false);
  assert.equal(s.profiles.length, 1);
  assert.equal(s.profiles[0].exe, "game.exe");
  assert.equal(s.profiles[0].name, "Game");
});

test("a saved state with every reading off reopens with readings on", () => {
  const allOff = {};
  H.METRIC_KEYS.forEach(key => { allOff[key] = false; });
  const s = H.sanitizeSettings({ show: allOff });
  assert.ok(H.METRIC_KEYS.every(key => s.show[key] === true));
});

test("legacy per-game profile objects are adopted safely", () => {
  const list = H.sanitizeProfiles({ "cs2.exe": { skin: "carbon", chart: "bar", customAccent: "#abc123" } });
  assert.equal(list.length, 1);
  assert.equal(list[0].exe, "cs2.exe");
  assert.equal(list[0].skin, "carbon");
  assert.equal(list[0].chart, "bar");
  assert.equal(list[0].accent, "#abc123");
});

test("the overlay look contains only fields the strip needs", () => {
  const look = H.lookForOverlay(H.defaultSettings());
  assert.deepEqual(Object.keys(look).sort(), ["accent", "blur", "chart", "corner", "hot", "opacity", "reactive", "scale", "second", "show", "skin", "version"]);
});

test("the overlay uses the same NVIDIA hot colour as the dashboard at high load", () => {
  const settings = H.defaultSettings();
  const theme = H.gpuThemeFor("NVIDIA GeForce RTX 4070");
  settings.accent = theme.accent;
  settings.second = theme.second;
  const look = H.lookForOverlay(settings, theme.hot);
  assert.equal(look.hot, theme.hot);
  const dashboard = H.accentFor(theme.accent, 1, theme.hot);
  const overlay = H.accentFor(look.accent, 1, look.hot || "#ff2d1f");
  assert.equal(overlay, dashboard);
  const rgb = H.hexToRgb(overlay);
  assert.ok(rgb[1] > rgb[0] && rgb[1] > rgb[2], "overlay high-load accent left the green range");
  assert.equal(H.lookForOverlay(settings, "bad").hot, "");
});

test("demo readings are deterministic, finite and realistic", () => {
  const a = H.makeDemoStats(10);
  const b = H.makeDemoStats(10);
  assert.deepEqual(a, b);
  assert.equal(a.source, "DEMO");
  assert.ok(a.gpu_usage >= 0 && a.gpu_usage <= 100);
  assert.ok(a.cpu_usage >= 0 && a.cpu_usage <= 100);
  assert.ok(a.game_fps > 50 && a.frame_time > 0);
  H.METRIC_KEYS.forEach(key => assert.equal(typeof H.metricValue(key, a), "number"));
});

test("missing hardware fields normalize to null, not zero", () => {
  const stats = H.normalizeStats({ gpu_usage: "hot", cpu_temperature: 61, gpu_name: "  " });
  assert.equal(stats.gpu_usage, null);
  assert.equal(stats.cpu_temperature, 61);
  assert.equal(stats.gpu_name, "AMD GPU");
  assert.equal(stats.ram_used, null);
  assert.equal(H.metricTone("gpuTemp", null, stats), "off");
});

test("version comparison orders releases and handles v prefixes", () => {
  assert.equal(H.compareVersions("4.1.0", "4.0.1"), 1);
  assert.equal(H.compareVersions("v4.1.0", "4.1.0"), 0);
  assert.equal(H.compareVersions("4.0.10", "4.0.9"), 1);
  assert.equal(H.compareVersions("4.0.1", "4.1.0"), -1);
  assert.equal(H.compareVersions("4.1", "4.1.0"), 0);
});

test("the update check trusts only GitHub release links and flags newer tags", () => {
  const newer = H.updateFromRelease("4.1.0", { tag_name: "v4.2.0", html_url: "https://github.com/Styxiasy/AMD-Liquid-HUD/releases/tag/v4.2.0" });
  assert.equal(newer.newer, true);
  assert.equal(newer.latest, "4.2.0");
  assert.match(newer.url, /releases\/tag\/v4\.2\.0$/);
  const current = H.updateFromRelease("4.1.0", { tag_name: "v4.1.0", html_url: "https://evil.example/x" });
  assert.equal(current.newer, false);
  assert.equal(current.url, "https://github.com/Styxiasy/AMD-Liquid-HUD/releases");
  const broken = H.updateFromRelease("4.1.0", null);
  assert.equal(broken.newer, false);
  assert.equal(broken.checked, true);
});

test("the poll schedule gives more history at slower rates and a bounded capacity", () => {
  assert.equal(H.historyCapacityFor(250), 240);
  assert.equal(H.historyCapacityFor(500), 120);
  assert.equal(H.historyCapacityFor(1000), 60);
  assert.equal(H.historyCapacityFor(2000), 30);
  assert.equal(H.historyCapacityFor("bad"), 120);
  assert.equal(H.historyCapacityFor(10), 240);
});

test("profile matching uses the executable name only and ignores case", () => {
  const profiles = H.defaultProfiles();
  assert.equal(H.findProfileByExe(profiles, "CS2.EXE").id, "cs2");
  assert.equal(H.findProfileByExe(profiles, "  valorant-win64-shipping.exe ").id, "valorant");
  assert.equal(H.findProfileByExe(profiles, "unknown.exe"), null);
  assert.equal(H.findProfileByExe(profiles, ""), null);
  assert.equal(H.findProfileByExe(null, "cs2.exe"), null);
});

test("settings export and import round-trip through the repair step", () => {
  const source = H.defaultSettings();
  source.scale = 130;
  source.lang = "ar";
  source.profiles = [{ id: "p1", name: "Test", exe: "test.exe", accent: "#112233", second: "#445566", skin: "carbon", preset: "minimal", corner: "bottom-left", chart: "bar" }];
  const text = H.exportSettings(source, "2026-12-18T00:00:00.000Z");
  const payload = JSON.parse(text);
  assert.equal(payload.app, "Liquid HUD");
  assert.equal(payload.exportedAt, "2026-12-18T00:00:00.000Z");
  assert.equal(payload.settings.scale, 130);
  const imported = H.importSettings(text);
  assert.equal(imported.ok, true);
  assert.equal(imported.settings.scale, 130);
  assert.equal(imported.settings.lang, "ar");
  assert.equal(imported.settings.profiles[0].exe, "test.exe");
  const repaired = H.importSettings(JSON.stringify({ scale: 9999, lang: "xx", profiles: [{ exe: "Bad/Path.exe" }] }));
  assert.equal(repaired.ok, true);
  assert.equal(repaired.settings.scale, H.SCALE_MAX);
  assert.equal(repaired.settings.lang, "en");
  assert.equal(repaired.settings.profiles.length, 0);
  assert.equal(H.importSettings("not json").ok, false);
  assert.equal(H.importSettings("[]").ok, false);
});

test("diagnostics text lists the useful facts and claims no personal data", () => {
  const text = H.buildDiagnostics({
    appVersion: "4.1.0",
    platform: "Windows 11",
    language: "en",
    source: "LIVE",
    gpu: "Radeon RX 7900 XTX",
    cpu: "Ryzen 7 7800X3D",
    sensors: [{ name: "ADLX", status: "reading" }, { name: "PawnIO", status: "no reading" }],
    logs: [{ name: "adlx.log", size: "1.2 KB" }],
    settings: { scale: 100, opacity: 84, pollInterval: 500, profileCount: 6 }
  });
  assert.match(text, /App version: 4\.1\.0/);
  assert.match(text, /GPU: Radeon RX 7900 XTX/);
  assert.match(text, /ADLX: reading/);
  assert.match(text, /adlx\.log: 1\.2 KB/);
  assert.match(text, /profiles 6/);
  assert.match(text, /No personal data/);
  assert.match(H.buildDiagnostics(null), /Log files: none yet/);
});

test("muted text on every strip finish keeps a readable contrast", () => {
  const finishes = [
    ["liquid", "#9ba3b3", "#0a0c12"],
    ["terminal", "#9ab5a0", "#040705"],
    ["blueprint", "#86b4d8", "#051627"],
    ["capsule", "#9ba3b3", "#0f1118"],
    ["brutal", "#3e3e3d", "#efebe1"],
    ["carbon", "#a7afbf", "#0b0d11"]
  ];
  finishes.forEach(([name, fg, bg]) => {
    assert.ok(H.contrastRatio(fg, bg) >= 4.5, name + " muted text contrast is " + H.contrastRatio(fg, bg).toFixed(2));
  });
  assert.ok(H.contrastRatio("#ffffff", "#000000") > 20);
});

test("both languages define the same keys and the Arabic text is filled in", () => {
  const en = Object.keys(I18N.STRINGS.en).sort();
  const ar = Object.keys(I18N.STRINGS.ar).sort();
  assert.deepEqual(ar, en);
  en.forEach(key => {
    assert.ok(String(I18N.STRINGS.en[key]).trim().length > 0, "empty English string: " + key);
    assert.ok(String(I18N.STRINGS.ar[key]).trim().length > 0, "empty Arabic string: " + key);
  });
  assert.equal(I18N.t("en", "studio.rows", { n: 7, scale: 100 }), "7 rows · 100%");
  assert.equal(I18N.t("ar", "update.available", { version: "4.2.0" }), "الإصدار 4.2.0 متاح.");
  assert.equal(I18N.t("en", "missing.key"), "missing.key");
  assert.equal(I18N.languageInfo("ar").dir, "rtl");
  assert.equal(I18N.languageInfo("unknown").id, "en");

  const root = path.resolve(__dirname, "..", "..");
  const html = fs.readFileSync(path.join(root, "web", "index.html"), "utf8");
  const app = fs.readFileSync(path.join(root, "web", "app.js"), "utf8");
  const keys = new Set();
  const attrPattern = /data-i18n(?:-aria-label|-title|-placeholder)?="([^"]+)"/g;
  let match;
  while ((match = attrPattern.exec(html))) keys.add(match[1]);
  const literalPattern = /\bt\("([a-z][A-Za-z0-9_.-]+)"/g;
  while ((match = literalPattern.exec(app))) { if (!match[1].endsWith(".")) keys.add(match[1]); }
  ["corner.", "preset.", "chart.", "metric."].forEach(prefix => {
    if (app.indexOf('"' + prefix + '"') !== -1) {
      const ids = prefix === "preset." ? ["minimal", "essential", "full", "custom"]
        : prefix === "chart." ? H.CHART_MODES.map(c => c.id)
        : prefix === "corner." ? H.CORNERS.map(c => c.id)
        : H.METRIC_KEYS;
      ids.forEach(id => keys.add(prefix + id));
    }
  });
  keys.forEach(key => {
    assert.ok(Object.prototype.hasOwnProperty.call(I18N.STRINGS.en, key), "missing English string for " + key);
    assert.ok(Object.prototype.hasOwnProperty.call(I18N.STRINGS.ar, key), "missing Arabic string for " + key);
  });
  assert.ok(keys.size > 80, "expected many translated keys, found " + keys.size);
});

test("the app version is the same in the page, the manifest and the installer config", () => {
  const root = path.resolve(__dirname, "..", "..");
  const conf = JSON.parse(fs.readFileSync(path.join(root, "src-tauri", "tauri.conf.json"), "utf8"));
  const pkg = JSON.parse(fs.readFileSync(path.join(root, "package.json"), "utf8"));
  const cargo = fs.readFileSync(path.join(root, "src-tauri", "Cargo.toml"), "utf8");
  const app = fs.readFileSync(path.join(root, "web", "app.js"), "utf8");
  const appVersion = (app.match(/const APP_VERSION = "([^"]+)"/) || [])[1];
  const cargoVersion = (cargo.match(/^version = "([^"]+)"/m) || [])[1];
  assert.equal(conf.version, pkg.version);
  assert.equal(conf.version, cargoVersion);
  assert.equal(conf.version, appVersion);
  const notes = path.join(root, "docs", "release-notes", "v" + conf.version + ".md");
  assert.ok(fs.existsSync(notes), "release notes missing: " + notes);
  fs.readFileSync(notes, "utf8").split("\n").forEach((line, index) => {
    assert.ok(line.length <= 400, "release note line " + (index + 1) + " is longer than 400 chars");
  });
});
