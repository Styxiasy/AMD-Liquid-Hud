/* Tests for the pure helpers the interface runs. Run with:
     node --test web/tests
   No browser, no DOM: these are the same functions the page calls. */
const test = require("node:test");
const assert = require("node:assert");
const H = require("../hud_logic.js");

test("a missing reading is a gap in the line, not a zero", () => {
  const points = H.sparkPoints([40, null, 60], 3);
  assert.equal(points.length, 2);
  assert.equal(points[0].split(",")[0], "0.0");
  assert.equal(points[1].split(",")[0], "100.0");
});

test("a nearly flat line is not stretched into a mountain range", () => {
  const points = H.sparkPoints([50, 50.4, 50.1], 3);
  const ys = points.map(point => Number(point.split(",")[1]));
  // Five units of span over a 21 px box: a 0.4-unit wobble is ~2 px, not a mountain.
  assert.ok(Math.max.apply(null, ys) - Math.min.apply(null, ys) <= 2.5);
});

test("a full buffer spans the whole width", () => {
  const points = H.sparkPoints([10, 20, 30], 3);
  assert.equal(points[0].split(",")[0], "0.0");
  assert.equal(points[1].split(",")[0], "50.0");
  assert.equal(points[2].split(",")[0], "100.0");
});

test("a half-full buffer keeps its newest sample at the right edge", () => {
  const points = H.sparkPoints([10, 20], 4);
  assert.equal(points[0].split(",")[0], "66.7");
  assert.equal(points[1].split(",")[0], "100.0");
});

test("one sample is not a line", () => {
  assert.deepEqual(H.sparkPoints([42], 10), []);
  assert.deepEqual(H.sparkPoints([null, null], 10), []);
});

test("heat is zero at rest and one at the top of the scale", () => {
  assert.equal(H.heat({ gpuLoad: 0, cpuLoad: 0, gpuTemp: 30, cpuTemp: 30 }), 0);
  assert.equal(H.heat({ gpuLoad: 100, cpuLoad: 100, gpuTemp: 100, cpuTemp: 100 }), 1);
});

test("heat rises as the machine works harder", () => {
  const idle = H.heat({ gpuLoad: 30, gpuTemp: 50 });
  const busy = H.heat({ gpuLoad: 90, gpuTemp: 80 });
  assert.ok(busy > idle);
});

test("a missing reading does not vote on heat", () => {
  assert.equal(H.heat({ gpuLoad: null, gpuTemp: null }), 0);
  assert.ok(H.heat({ cpuLoad: 100 }) > 0.99);
});

test("an idle machine keeps the theme accent exactly as it is", () => {
  assert.equal(H.accentFor("#18dcff", 0), "#18dcff");
  assert.equal(H.accentFor("#f5c542", 0), "#f5c542");
});

test("a busy machine moves the accent toward the hot end", () => {
  const hot = H.accentFor("#18dcff", 1);
  assert.notEqual(hot, "#18dcff");
  const rgb = H.hexToRgb(hot);
  assert.ok(rgb[0] > H.hexToRgb("#18dcff")[0], "red should climb");
});

test("the heat scale is clamped to its ends", () => {
  assert.equal(H.accentFor("#18dcff", -5), "#18dcff");
  assert.equal(H.accentFor("#18dcff", 4), H.accentFor("#18dcff", 1));
});

test("two colours make a complete theme", () => {
  const theme = H.themeFromPair("#ff3347", "#ff7a66");
  assert.equal(theme.accent, "#ff3347");
  assert.equal(theme.second, "#ff7a66");
  assert.equal(theme.accentRgb, "255,51,71");
  assert.equal(theme.secondRgb, "255,122,102");
  assert.match(theme.panel, /^\d{1,3},\d{1,3},\d{1,3}$/);
});

test("the panel tint follows the darker of the two colours", () => {
  const theme = H.themeFromPair("#ffffff", "#000000");
  assert.equal(theme.panel, "6,6,6");
});

test("a bad colour falls back instead of breaking the theme", () => {
  const theme = H.themeFromPair("not-a-colour", "#00ff00");
  assert.equal(theme.accent, H.DEFAULT_ACCENT);
  assert.equal(theme.second, "#00ff00");
});

test("every size preset is a value the slider can show", () => {
  Object.keys(H.SIZE_PRESETS).forEach(name => {
    const scale = H.sizePreset(name);
    assert.ok(scale >= H.SCALE_MIN && scale <= H.SCALE_MAX, `${name} is outside the slider's range`);
    assert.equal(H.clampScale(scale, H.SCALE_DEFAULT), scale);
  });
});

test("an unknown size preset falls back to the normal size", () => {
  assert.equal(H.sizePreset("enormous"), H.SCALE_DEFAULT);
  assert.equal(H.sizePreset(undefined), H.SCALE_DEFAULT);
});

test("a saved scale outside the slider's range is clamped into it", () => {
  assert.equal(H.clampScale(500, H.SCALE_DEFAULT), H.SCALE_MAX);
  assert.equal(H.clampScale(10, H.SCALE_DEFAULT), H.SCALE_MIN);
  assert.equal(H.clampScale("big", H.SCALE_DEFAULT), H.SCALE_DEFAULT);
  assert.equal(H.clampScale(Number.NaN, 120), 120);
});
