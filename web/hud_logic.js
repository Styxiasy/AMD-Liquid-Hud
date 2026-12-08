/* Pure helpers behind the last-minute chart, the reactive accent and the
   two-colour theme. Kept out of the page so the same code the app runs is the
   code the tests run: no DOM, no state, no globals beyond the export. */
(function (root) {
  "use strict";

  const HEX = /^#[0-9a-fA-F]{6}$/;
  const DEFAULT_ACCENT = "#ff3347";
  const DEFAULT_SECOND = "#ff7a66";

  /* The hot end every theme moves toward when the machine is working. */
  const HOT = "#ff2d1f";

  function hexToRgb(hex) {
    const value = HEX.test(hex) ? hex : DEFAULT_ACCENT;
    return [1, 3, 5].map(index => parseInt(value.slice(index, index + 2), 16));
  }

  function rgbToHex(rgb) {
    return "#" + rgb
      .map(channel => Math.max(0, Math.min(255, Math.round(channel))).toString(16).padStart(2, "0"))
      .join("");
  }

  function rgbString(hex) {
    return hexToRgb(hex).join(",");
  }

  /* Turns one reading's history into SVG polyline points.
     A reading that is missing is a gap, never a zero: dropping the point is
     what makes a sensor that fell out visible as a break in the line.
     `capacity` is the whole buffer, so a half-full buffer draws in the right
     half of the box instead of stretching to fill it. */
  function sparkPoints(series, capacity, options) {
    const opts = options || {};
    const width = opts.width === undefined ? 100 : opts.width;
    const top = opts.top === undefined ? 1 : opts.top;
    const bottom = opts.bottom === undefined ? 22 : opts.bottom;
    const minSpan = opts.minSpan === undefined ? 5 : opts.minSpan;

    const numbers = (series || []).filter(value => typeof value === "number" && Number.isFinite(value));
    if (numbers.length < 2) return [];

    let low = Math.min.apply(null, numbers);
    let high = Math.max.apply(null, numbers);
    // A nearly flat line must not be stretched into a mountain range.
    if (high - low < minSpan) {
      const middle = (high + low) / 2;
      low = middle - minSpan / 2;
      high = middle + minSpan / 2;
    }

    const span = Math.max(2, capacity - 1);
    const offset = Math.max(0, capacity - series.length);
    const points = [];

    series.forEach(function (value, index) {
      if (typeof value !== "number" || !Number.isFinite(value)) return;
      const x = ((offset + index) / span) * width;
      const y = bottom - ((value - low) / (high - low)) * (bottom - top);
      points.push(x.toFixed(1) + "," + y.toFixed(1));
    });

    return points;
  }

  /* How hard the machine is working, from 0 at rest to 1 at the top of the
     scale. Load is weighted a little above temperature because a card pinned
     at 99% is the state worth seeing even while it is still cool, and a
     reading that is missing simply does not vote. */
  function heat(values) {
    const v = values || {};
    const number = value => (typeof value === "number" && Number.isFinite(value)) ? value : null;

    const parts = [
      { value: number(v.gpuLoad), low: 25, high: 95, weight: 1.0 },
      { value: number(v.cpuLoad), low: 25, high: 95, weight: 0.8 },
      { value: number(v.gpuTemp), low: 45, high: 88, weight: 1.0 },
      { value: number(v.cpuTemp), low: 50, high: 92, weight: 0.8 }
    ];

    let total = 0;
    let weight = 0;
    parts.forEach(function (part) {
      if (part.value === null) return;
      const t = Math.max(0, Math.min(1, (part.value - part.low) / (part.high - part.low)));
      total += t * part.weight;
      weight += part.weight;
    });

    if (weight === 0) return 0;
    return Math.max(0, Math.min(1, total / weight));
  }

  function mix(from, to, amount) {
    const a = hexToRgb(from);
    const b = hexToRgb(to);
    const t = Math.max(0, Math.min(1, amount));
    return rgbToHex([
      a[0] + (b[0] - a[0]) * t,
      a[1] + (b[1] - a[1]) * t,
      a[2] + (b[2] - a[2]) * t
    ]);
  }

  /* The accent at a given heat. At rest this returns the theme's own accent
     unchanged, so an idle machine looks exactly like the theme that was
     picked; only a working one moves, and even at full heat it keeps a
     quarter of the theme so the theme is still recognisable. */
  function accentFor(accent, amount) {
    const cool = HEX.test(accent) ? accent : DEFAULT_ACCENT;
    const t = Math.max(0, Math.min(1, amount));
    return mix(cool, HOT, t * 0.75);
  }

  /* Two colours in, a whole theme out: the accent, its partner, and a panel
     tint taken from the darker of the two so the card stays in the same
     family instead of fighting the colours. */
  function themeFromPair(first, second) {
    const accent = HEX.test(first) ? first : DEFAULT_ACCENT;
    const partner = HEX.test(second) ? second : DEFAULT_SECOND;

    const darker = [accent, partner]
      .map(hexToRgb)
      .sort(function (a, b) { return (a[0] + a[1] + a[2]) - (b[0] + b[1] + b[2]); })[0];
    const panel = darker.map(channel => Math.round(channel * 0.22 + 6));

    return {
      name: "Custom",
      accent: accent,
      accentRgb: rgbString(accent),
      second: partner,
      secondRgb: rgbString(partner),
      panel: panel.join(",")
    };
  }

  /* The size control. The slider's ends and the three named steps live here so
     the page, the saved profile and the tests all read one set of numbers: a
     preset the buttons offer is always a value the slider can show, and a
     profile edited by hand cannot leave the panel at a size no control can
     reach. */
  const SCALE_MIN = 70;
  const SCALE_MAX = 160;
  const SCALE_DEFAULT = 100;
  const SIZE_PRESETS = { small: 85, normal: SCALE_DEFAULT, large: 130 };

  function clampScale(value, fallback) {
    const base = typeof fallback === "number" && Number.isFinite(fallback) ? fallback : SCALE_DEFAULT;
    const wanted = typeof value === "number" && Number.isFinite(value) ? value : base;
    return Math.max(SCALE_MIN, Math.min(SCALE_MAX, Math.round(wanted)));
  }

  function sizePreset(name) {
    return Object.prototype.hasOwnProperty.call(SIZE_PRESETS, name) ? SIZE_PRESETS[name] : SCALE_DEFAULT;
  }

  const api = {
    HEX: HEX,
    HOT: HOT,
    SCALE_MIN: SCALE_MIN,
    SCALE_MAX: SCALE_MAX,
    SCALE_DEFAULT: SCALE_DEFAULT,
    SIZE_PRESETS: SIZE_PRESETS,
    clampScale: clampScale,
    sizePreset: sizePreset,
    DEFAULT_ACCENT: DEFAULT_ACCENT,
    hexToRgb: hexToRgb,
    rgbToHex: rgbToHex,
    rgbString: rgbString,
    sparkPoints: sparkPoints,
    heat: heat,
    mix: mix,
    accentFor: accentFor,
    themeFromPair: themeFromPair
  };

  if (typeof module !== "undefined" && module.exports) module.exports = api;
  root.HudLogic = api;
})(typeof window !== "undefined" ? window : globalThis);
