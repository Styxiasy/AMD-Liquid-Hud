/* Pure logic tests. Run with: npm test */
const test = require("node:test");
const assert = require("node:assert/strict");
const H = require("../hud_logic.js");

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
  assert.deepEqual(Object.keys(look).sort(), ["accent", "blur", "chart", "corner", "opacity", "reactive", "scale", "second", "show", "skin", "version"]);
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
