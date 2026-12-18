/* Pure logic shared by the interface and the unit tests.
   No DOM, no timers, no Tauri calls. Everything here is deterministic. */
(function (root) {
  "use strict";

  const HEX = /^#[0-9a-fA-F]{6}$/;
  const HISTORY_CAPACITY = 60;
  const SCALE_MIN = 70;
  const SCALE_MAX = 160;
  const SCALE_DEFAULT = 100;
  const OPACITY_MIN = 35;
  const OPACITY_MAX = 100;
  const OPACITY_DEFAULT = 84;
  const STORAGE_KEY = "amd-liquid-hud-settings";

  const METRIC_KEYS = [
    "fps", "gpuLoad", "gpuTemp", "gpuPower", "hotspot",
    "fan", "vram", "cpuLoad", "cpuTemp", "ram"
  ];

  const METRICS = {
    fps: {
      label: "Game FPS", short: "GAME FPS", stat: "game_fps", unit: "", decimals: 0,
      tone: function (v) { return v >= 60 ? "good" : v >= 30 ? "warn" : "hot"; }
    },
    gpuLoad: {
      label: "GPU load", short: "GPU LOAD", stat: "gpu_usage", unit: "%", decimals: 0,
      tone: function (v) { return v >= 90 ? "hot" : v >= 72 ? "warn" : "good"; }
    },
    gpuTemp: {
      label: "GPU temp", short: "GPU TEMP", stat: "gpu_temperature", unit: "°C", decimals: 0,
      tone: function (v) { return v >= 85 ? "hot" : v >= 76 ? "warn" : "good"; }
    },
    gpuPower: {
      label: "GPU power", short: "GPU POWER", stat: "gpu_power", unit: "W", decimals: 0,
      tone: function (v) { return v >= 300 ? "hot" : v >= 240 ? "warn" : "good"; }
    },
    hotspot: {
      label: "Hotspot", short: "HOTSPOT", stat: "gpu_hotspot", unit: "°C", decimals: 0,
      tone: function (v) { return v >= 98 ? "hot" : v >= 88 ? "warn" : "good"; }
    },
    fan: {
      label: "Fan speed", short: "FAN", stat: "gpu_fan_rpm", unit: "RPM", decimals: 0,
      tone: function (v) { return v >= 2600 ? "warn" : "good"; }
    },
    vram: {
      label: "VRAM used", short: "GPU MEM", stat: "vram_used", unit: "GB", decimals: 1,
      tone: function (v, total) { return total && v / total >= 0.92 ? "warn" : "good"; }
    },
    cpuLoad: {
      label: "CPU load", short: "CPU LOAD", stat: "cpu_usage", unit: "%", decimals: 0,
      tone: function (v) { return v >= 90 ? "hot" : v >= 72 ? "warn" : "good"; }
    },
    cpuTemp: {
      label: "CPU temp", short: "CPU TEMP", stat: "cpu_temperature", unit: "°C", decimals: 0,
      tone: function (v) { return v >= 88 ? "hot" : v >= 78 ? "warn" : "good"; }
    },
    ram: {
      label: "System RAM", short: "RAM", stat: "ram_used", unit: "GB", decimals: 1,
      tone: function (v, total) { return total && v / total >= 0.9 ? "warn" : "good"; }
    }
  };

  const DEFAULT_SHOW = {
    fps: true, gpuLoad: true, gpuTemp: true, gpuPower: true, hotspot: false,
    fan: false, vram: false, cpuLoad: true, cpuTemp: true, ram: true
  };

  const PRESETS = {
    minimal: { name: "Minimal", hint: "3 readings", show: ["fps", "gpuLoad", "gpuTemp"] },
    essential: {
      name: "Essential", hint: "7 readings",
      show: ["fps", "gpuLoad", "gpuTemp", "gpuPower", "cpuLoad", "cpuTemp", "ram"]
    },
    full: { name: "Full", hint: "10 readings", show: METRIC_KEYS.slice() }
  };

  const SKINS = [
    { id: "liquid", name: "Liquid", hint: "Glass" },
    { id: "terminal", name: "Terminal", hint: "Mono" },
    { id: "blueprint", name: "Blueprint", hint: "Grid" },
    { id: "capsule", name: "Capsule", hint: "Pill" },
    { id: "brutal", name: "Brutal", hint: "Paper" },
    { id: "carbon", name: "Carbon", hint: "Matte" }
  ];

  const PALETTES = [
    { id: "ember", name: "Ember", accent: "#ff4d5a", second: "#ff8a5c" },
    { id: "ice", name: "Ice", accent: "#49b8ff", second: "#6f7bff" },
    { id: "mint", name: "Mint", accent: "#3dffb5", second: "#8a7dff" },
    { id: "amber", name: "Amber", accent: "#ffb02e", second: "#ff6645" },
    { id: "violet", name: "Violet", accent: "#b07cff", second: "#ff67cf" },
    { id: "lime", name: "Lime", accent: "#a4ff4f", second: "#31e6a1" },
    { id: "rose", name: "Rose", accent: "#ff8fb8", second: "#ffd1dc" },
    { id: "mono", name: "Mono", accent: "#f4f6fb", second: "#8b93a7" }
  ];

  /* Themes that follow the graphics card maker. accentFor moves the accent
     toward "hot" as load and heat rise, so each brand keeps its own hue. */
  const GPU_THEMES = {
    nvidia: { id: "nvidia", name: "NVIDIA Green", accent: "#76b900", second: "#b6ff3c", hot: "#d4ff00" },
    amd: { id: "amd", name: "AMD Red", accent: "#ff3b30", second: "#ff8a5c", hot: "#ff2d1f" }
  };

  const CORNERS = [
    { id: "top-left", name: "Top left" },
    { id: "top-right", name: "Top right" },
    { id: "bottom-left", name: "Bottom left" },
    { id: "bottom-right", name: "Bottom right" }
  ];

  const CHART_MODES = [
    { id: "line", name: "Line" },
    { id: "bar", name: "Bar" },
    { id: "off", name: "Off" }
  ];

  const POLL_RATES = [
    { value: 250, label: "250 ms" },
    { value: 500, label: "500 ms" },
    { value: 1000, label: "1 s" },
    { value: 2000, label: "2 s" }
  ];

  const TABS = ["dashboard", "overlay", "profiles", "system"];
  const LANGUAGES = ["en", "ar"];
  const EXE_PATTERN = /^[a-z0-9][a-z0-9._ -]{0,63}\.exe$/i;
  const DEFAULT_HOTKEY = { code: "F9", label: "F9", vk: 0x78, ctrl: false, alt: false, shift: false };

  function defaultProfiles() {
    return [
      { id: "cs2", name: "Counter-Strike 2", exe: "cs2.exe", tag: "Tactical", accent: "#ffb02e", second: "#ff6a3d", skin: "carbon", preset: "minimal", corner: "top-left", chart: "line" },
      { id: "valorant", name: "VALORANT", exe: "valorant-win64-shipping.exe", tag: "Competitive", accent: "#ff4d5a", second: "#ff8a5c", skin: "liquid", preset: "essential", corner: "top-right", chart: "line" },
      { id: "cyberpunk", name: "Cyberpunk 2077", exe: "cyberpunk2077.exe", tag: "Cinematic", accent: "#fcee0a", second: "#26e6ff", skin: "terminal", preset: "full", corner: "bottom-left", chart: "bar" },
      { id: "apex", name: "Apex Legends", exe: "r5apex.exe", tag: "Battle royale", accent: "#ff5a4f", second: "#ffc24a", skin: "capsule", preset: "minimal", corner: "top-right", chart: "line" },
      { id: "fortnite", name: "Fortnite", exe: "fortniteclient-win64-shipping.exe", tag: "Builder", accent: "#b07cff", second: "#49b8ff", skin: "blueprint", preset: "essential", corner: "bottom-right", chart: "line" },
      { id: "eldenring", name: "Elden Ring", exe: "eldenring.exe", tag: "Adventure", accent: "#d9c07a", second: "#8d6b3f", skin: "brutal", preset: "minimal", corner: "bottom-right", chart: "off" }
    ];
  }

  function defaultSettings() {
    return {
      version: 4,
      tab: "dashboard",
      show: { fps: true, gpuLoad: true, gpuTemp: true, gpuPower: true, hotspot: false, fan: false, vram: false, cpuLoad: true, cpuTemp: true, ram: true },
      preset: "essential",
      corner: "top-right",
      skin: "liquid",
      accent: "#ff4d5a",
      second: "#ff8a5c",
      autoTheme: true,
      chart: "line",
      opacity: OPACITY_DEFAULT,
      scale: SCALE_DEFAULT,
      blur: true,
      reactive: true,
      pollInterval: 500,
      clickThrough: true,
      autoOverlay: true,
      csvLog: false,
      startWithWindows: false,
      reduceMotion: false,
      autoProfiles: true,
      onboarded: false,
      clickThroughHint: false,
      lang: "en",
      hotkey: { code: "F9", label: "F9", vk: 0x78, ctrl: false, alt: false, shift: false },
      profiles: defaultProfiles()
    };
  }

  function clamp(value, min, max) {
    return Math.max(min, Math.min(max, value));
  }

  function finiteOrNull(value) {
    if (typeof value === "number" && Number.isFinite(value)) return value;
    return null;
  }

  function isHex(value) {
    return typeof value === "string" && HEX.test(value);
  }

  function hexToRgb(hex) {
    const value = isHex(hex) ? hex : "#ff4d5a";
    return [1, 3, 5].map(function (index) { return parseInt(value.slice(index, index + 2), 16); });
  }

  function rgbToHex(rgb) {
    return "#" + rgb.map(function (channel) {
      return Math.max(0, Math.min(255, Math.round(channel))).toString(16).padStart(2, "0");
    }).join("");
  }

  function rgbString(hex) {
    return hexToRgb(hex).join(",");
  }

  function mix(from, to, amount) {
    const a = hexToRgb(from);
    const b = hexToRgb(to);
    const t = clamp(amount, 0, 1);
    return rgbToHex([
      a[0] + (b[0] - a[0]) * t,
      a[1] + (b[1] - a[1]) * t,
      a[2] + (b[2] - a[2]) * t
    ]);
  }

  function heat(values) {
    const v = values || {};
    const parts = [
      { value: finiteOrNull(v.gpuLoad), low: 25, high: 95, weight: 1.0 },
      { value: finiteOrNull(v.cpuLoad), low: 25, high: 95, weight: 0.8 },
      { value: finiteOrNull(v.gpuTemp), low: 45, high: 88, weight: 1.0 },
      { value: finiteOrNull(v.cpuTemp), low: 50, high: 92, weight: 0.8 }
    ];
    let total = 0;
    let weight = 0;
    parts.forEach(function (part) {
      if (part.value === null) return;
      total += clamp((part.value - part.low) / (part.high - part.low), 0, 1) * part.weight;
      weight += part.weight;
    });
    return weight === 0 ? 0 : clamp(total / weight, 0, 1);
  }

  function accentFor(accent, amount, hot) {
    const cool = isHex(accent) ? accent : "#ff4d5a";
    const warm = isHex(hot) ? hot : "#ff2d1f";
    return mix(cool, warm, clamp(amount, 0, 1) * 0.72);
  }

  /* Reads the graphics card maker from the adapter name, with the same rules
     as the Windows sensor backend. Returns "" when the maker is unknown. */
  function gpuVendorFor(name) {
    const lower = String(name == null ? "" : name).toLowerCase();
    if (lower.indexOf("nvidia") !== -1 || lower.indexOf("geforce") !== -1 ||
        lower.indexOf("quadro") !== -1 || lower.indexOf("rtx") !== -1 ||
        lower.indexOf("gtx") !== -1 || lower.indexOf("titan") !== -1) return "nvidia";
    if (lower.indexOf("amd") !== -1 || lower.indexOf("radeon") !== -1 ||
        lower.indexOf("ati ") !== -1) return "amd";
    if (lower.indexOf("intel") !== -1 || lower.indexOf("iris") !== -1 ||
        lower.indexOf("uhd") !== -1) return "intel";
    return "";
  }

  /* Returns the matching brand theme, or null for cards without one. */
  function gpuThemeFor(name) {
    const theme = GPU_THEMES[gpuVendorFor(name)];
    if (!theme) return null;
    return { id: theme.id, name: theme.name, accent: theme.accent, second: theme.second, hot: theme.hot };
  }

  function themeFromPair(first, second) {
    const accent = isHex(first) ? first : "#ff4d5a";
    const partner = isHex(second) ? second : "#ff8a5c";
    const darker = [accent, partner].map(hexToRgb).sort(function (a, b) {
      return (a[0] + a[1] + a[2]) - (b[0] + b[1] + b[2]);
    })[0];
    return {
      accent: accent,
      accentRgb: rgbString(accent),
      second: partner,
      secondRgb: rgbString(partner),
      panel: darker.map(function (c) { return Math.round(c * 0.22 + 6); }).join(",")
    };
  }

  function clampScale(value, fallback) {
    const base = typeof fallback === "number" && Number.isFinite(fallback) ? fallback : SCALE_DEFAULT;
    const wanted = typeof value === "number" && Number.isFinite(value) ? value : base;
    return clamp(Math.round(wanted), SCALE_MIN, SCALE_MAX);
  }

  function sizePreset(name) {
    const presets = { small: 85, normal: 100, large: 130 };
    return Object.prototype.hasOwnProperty.call(presets, name) ? presets[name] : SCALE_DEFAULT;
  }

  /* Kept for the old callers: every finite point in order, no gaps. */
  function sparkPoints(series, capacity, options) {
    const geometry = sparkGeometry(series, capacity, options);
    return geometry.points;
  }

  /* Builds SVG paths for one reading's history. Missing samples break the line,
     and a nearly flat reading keeps a minimum span so noise is not magnified. */
  function sparkGeometry(series, capacity, options) {
    const opts = options || {};
    const width = opts.width === undefined ? 100 : opts.width;
    const top = opts.top === undefined ? 2 : opts.top;
    const bottom = opts.bottom === undefined ? 28 : opts.bottom;
    const minSpan = opts.minSpan === undefined ? 4 : opts.minSpan;
    const cap = Math.max(2, Math.floor(capacity || HISTORY_CAPACITY));
    const input = Array.isArray(series) ? series : [];
    const data = input.length > cap ? input.slice(-cap) : input;
    const offset = Math.max(0, cap - data.length);
    const span = cap - 1;

    const numbers = data.filter(function (value) { return finiteOrNull(value) !== null; });
    if (numbers.length < 2) return { line: "", area: "", points: [] };

    let low = Math.min.apply(null, numbers);
    let high = Math.max.apply(null, numbers);
    if (high - low < minSpan) {
      const middle = (high + low) / 2;
      low = middle - minSpan / 2;
      high = middle + minSpan / 2;
    }

    const allPoints = [];
    const lineParts = [];
    const areaParts = [];
    let segment = [];

    function flush() {
      if (segment.length >= 2) {
        const first = segment[0];
        const last = segment[segment.length - 1];
        let line = "M" + first.x + " " + first.y;
        let area = "M" + first.x + " " + bottom + " L" + first.x + " " + first.y;
        for (let i = 1; i < segment.length; i++) {
          line += " L" + segment[i].x + " " + segment[i].y;
          area += " L" + segment[i].x + " " + segment[i].y;
        }
        area += " L" + last.x + " " + bottom + " Z";
        lineParts.push(line);
        areaParts.push(area);
      }
      segment = [];
    }

    data.forEach(function (value, index) {
      const number = finiteOrNull(value);
      if (number === null) {
        flush();
        return;
      }
      const x = clamp(((offset + index) / span) * width, 0, width);
      const y = bottom - ((number - low) / (high - low)) * (bottom - top);
      const point = { x: x.toFixed(1), y: y.toFixed(1) };
      allPoints.push(point);
      segment.push(point);
    });
    flush();

    return {
      line: lineParts.join(" "),
      area: areaParts.join(" "),
      points: allPoints.map(function (point) { return point.x + "," + point.y; })
    };
  }

  function normalizeStats(raw) {
    const r = raw && typeof raw === "object" ? raw : {};
    const text = function (value, fallback) {
      return typeof value === "string" && value.trim() ? value.trim() : fallback;
    };
    return {
      source: text(r.source, "LIVE"),
      gpu_name: text(r.gpu_name, "AMD GPU"),
      cpu_name: text(r.cpu_name, "AMD CPU"),
      gpu_usage: finiteOrNull(r.gpu_usage),
      gpu_temperature: finiteOrNull(r.gpu_temperature),
      gpu_hotspot: finiteOrNull(r.gpu_hotspot),
      gpu_power: finiteOrNull(r.gpu_power),
      gpu_fan_rpm: finiteOrNull(r.gpu_fan_rpm),
      gpu_clock: finiteOrNull(r.gpu_clock),
      vram_clock: finiteOrNull(r.vram_clock),
      vram_used: finiteOrNull(r.vram_used),
      vram_total: finiteOrNull(r.vram_total),
      cpu_usage: finiteOrNull(r.cpu_usage),
      cpu_temperature: finiteOrNull(r.cpu_temperature),
      cpu_clock: finiteOrNull(r.cpu_clock),
      ram_used: finiteOrNull(r.ram_used),
      ram_total: finiteOrNull(r.ram_total),
      game_fps: finiteOrNull(r.game_fps),
      frame_time: finiteOrNull(r.frame_time)
    };
  }

  function emptyStats() {
    return normalizeStats({ source: "UNAVAILABLE" });
  }

  /* Clearly labelled demonstration readings. Deterministic so charts stay
     smooth and every preview session sees the same attractive curves. */
  function makeDemoStats(tick) {
    const t = Number.isFinite(tick) ? tick : 0;
    const wave = function (phase, amplitude) { return Math.sin(t * 0.16 + phase) * amplitude; };
    const gpuUsage = clamp(68 + wave(0, 13) + wave(2.3, 4), 12, 99);
    const gpuTemp = clamp(66 + wave(0.4, 3) + wave(2.1, 1), 45, 90);
    const gpuPower = clamp(224 + wave(0.7, 26) + wave(3.1, 9), 70, 340);
    const cpuUsage = clamp(34 + wave(1.1, 11) + wave(4.4, 3), 6, 95);
    const fps = clamp(144 + wave(1.7, 5) + wave(5.2, 2), 80, 200);
    const round1 = function (value) { return Math.round(value * 10) / 10; };

    return normalizeStats({
      source: "DEMO",
      gpu_name: "Radeon RX 7900 XTX",
      cpu_name: "Ryzen 7 7800X3D",
      gpu_usage: round1(gpuUsage),
      gpu_temperature: round1(gpuTemp),
      gpu_hotspot: round1(clamp(gpuTemp + 13 + wave(1.4, 1.5), 55, 105)),
      gpu_power: round1(gpuPower),
      gpu_fan_rpm: Math.round(clamp(1460 + wave(0.2, 240) + wave(2.8, 60), 600, 3000)),
      gpu_clock: Math.round(clamp(2420 + (gpuUsage - 68) * 6, 900, 2900)),
      vram_clock: 2500,
      vram_used: round1(clamp(8.2 + wave(0.5, 0.7), 2, 15.4)),
      vram_total: 24,
      cpu_usage: round1(cpuUsage),
      cpu_temperature: round1(clamp(57 + wave(0.8, 4) + wave(3.4, 1), 38, 92)),
      cpu_clock: Math.round(clamp(4650 + (cpuUsage - 34) * 22, 3000, 5050)),
      ram_used: round1(clamp(15.4 + wave(0.2, 0.4), 8, 30)),
      ram_total: 32,
      game_fps: round1(fps),
      frame_time: round1(1000 / fps)
    });
  }

  function metricValue(key, stats) {
    const def = METRICS[key];
    if (!def || !stats) return null;
    return finiteOrNull(stats[def.stat]);
  }

  function formatNumber(value, decimals) {
    return Number(value).toFixed(decimals);
  }

  function formatMetric(key, value, grouped) {
    const def = METRICS[key];
    if (!def) return "--";
    const number = finiteOrNull(value);
    if (number === null) return key === "fps" ? "N/A" : "--";
    if (def.decimals === 0) {
      const rounded = Math.round(number);
      if (grouped && Math.abs(rounded) >= 1000) return String(rounded).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
      return String(rounded);
    }
    return formatNumber(number, def.decimals);
  }

  function metricPercent(key, value, stats) {
    const number = finiteOrNull(value);
    if (number === null) return 0;
    if (key === "vram" && stats && finiteOrNull(stats.vram_total)) return clamp(number / stats.vram_total * 100, 0, 100);
    if (key === "ram" && stats && finiteOrNull(stats.ram_total)) return clamp(number / stats.ram_total * 100, 0, 100);
    if (key === "fps") return clamp(number / 240 * 100, 0, 100);
    if (key === "gpuPower") return clamp(number / 350 * 100, 0, 100);
    if (key === "fan") return clamp(number / 3000 * 100, 0, 100);
    if (key === "hotspot") return clamp(number / 110 * 100, 0, 100);
    return clamp(number, 0, 100);
  }

  function metricTone(key, value, stats) {
    const def = METRICS[key];
    const number = finiteOrNull(value);
    if (!def || number === null) return "off";
    const total = key === "vram" ? stats && stats.vram_total : key === "ram" ? stats && stats.ram_total : null;
    return def.tone(number, finiteOrNull(total));
  }

  function showForPreset(id) {
    const preset = PRESETS[id] || PRESETS.essential;
    const show = {};
    METRIC_KEYS.forEach(function (key) { show[key] = preset.show.indexOf(key) !== -1; });
    return show;
  }

  function matchedPreset(show) {
    const s = show || {};
    const ids = Object.keys(PRESETS);
    for (let i = 0; i < ids.length; i++) {
      const wanted = PRESETS[ids[i]].show;
      let same = wanted.length === METRIC_KEYS.filter(function (key) { return s[key] === true; }).length;
      if (same) {
        for (let j = 0; j < wanted.length; j++) {
          if (s[wanted[j]] !== true) { same = false; break; }
        }
      }
      if (same) return ids[i];
    }
    return "custom";
  }

  function sanitizeShow(value) {
    const source = value && typeof value === "object" ? value : {};
    const show = {};
    METRIC_KEYS.forEach(function (key) {
      let raw = source[key];
      if (key === "ram" && raw === undefined && source.memory !== undefined) raw = source.memory;
      if (raw === undefined) raw = DEFAULT_SHOW[key];
      show[key] = raw !== false;
    });
    if (!METRIC_KEYS.some(function (key) { return show[key]; })) {
      METRIC_KEYS.forEach(function (key) { show[key] = true; });
    }
    return show;
  }

  function sanitizeHotkey(value) {
    const hk = value && typeof value === "object" ? value : {};
    const vk = Number.isInteger(hk.vk) && hk.vk >= 8 && hk.vk <= 254 ? hk.vk : DEFAULT_HOTKEY.vk;
    return {
      code: typeof hk.code === "string" && hk.code ? hk.code.slice(0, 24) : DEFAULT_HOTKEY.code,
      label: typeof hk.label === "string" && hk.label ? hk.label.slice(0, 32) : DEFAULT_HOTKEY.label,
      vk: vk,
      ctrl: hk.ctrl === true,
      alt: hk.alt === true,
      shift: hk.shift === true
    };
  }

  function sanitizeProfiles(value) {
    let list = [];
    if (Array.isArray(value)) {
      list = value;
    } else if (value && typeof value === "object") {
      // Adopt profiles written by the older single-drawer interface.
      list = Object.keys(value).slice(0, 30).map(function (exe) {
        const old = value[exe] && typeof value[exe] === "object" ? value[exe] : {};
        return {
          id: exe.replace(/[^a-z0-9]/gi, "").slice(0, 16) || "game",
          name: exe.replace(/\.exe$/i, ""),
          exe: exe,
          accent: isHex(old.customAccent) ? old.customAccent : (isHex(old.accent) ? old.accent : "#ff4d5a"),
          skin: old.skin,
          preset: "essential",
          corner: "top-right",
          chart: old.chart
        };
      });
    }
    const seen = {};
    const clean = [];
    for (let i = 0; i < list.length && clean.length < 30; i++) {
      const p = list[i];
      if (!p || typeof p !== "object" || typeof p.exe !== "string") continue;
      const exe = p.exe.trim().toLowerCase();
      if (!EXE_PATTERN.test(exe) || seen[exe]) continue;
      seen[exe] = true;
      const skin = SKINS.some(function (s) { return s.id === p.skin; }) ? p.skin : "liquid";
      const preset = PRESETS[p.preset] ? p.preset : "essential";
      const corner = CORNERS.some(function (c) { return c.id === p.corner; }) ? p.corner : "top-right";
      const chart = CHART_MODES.some(function (c) { return c.id === p.chart; }) ? p.chart : "line";
      clean.push({
        id: typeof p.id === "string" && p.id ? p.id.slice(0, 24) : "p" + i,
        name: typeof p.name === "string" && p.name.trim() ? p.name.trim().slice(0, 40) : exe.replace(/\.exe$/i, ""),
        exe: exe,
        tag: typeof p.tag === "string" && p.tag.trim() ? p.tag.trim().slice(0, 20) : "Custom",
        accent: isHex(p.accent) ? p.accent : "#ff4d5a",
        second: isHex(p.second) ? p.second : "#ff8a5c",
        skin: skin,
        preset: preset,
        corner: corner,
        chart: chart
      });
    }
    return clean;
  }

  function sanitizeSettings(raw) {
    const base = defaultSettings();
    const saved = raw && typeof raw === "object" ? raw : {};
    const pick = function (value, allowed, fallback) {
      return allowed.indexOf(value) !== -1 ? value : fallback;
    };
    const number = function (value, min, max, fallback) {
      const parsed = typeof value === "number" ? value : Number(value);
      return Number.isFinite(parsed) ? clamp(parsed, min, max) : fallback;
    };
    const out = {};

    out.version = 4;
    out.tab = pick(saved.tab, TABS, base.tab);
    out.show = sanitizeShow(saved.show);
    out.preset = matchedPreset(out.show);
    out.corner = pick(saved.corner, CORNERS.map(function (c) { return c.id; }), base.corner);
    out.skin = pick(saved.skin, SKINS.map(function (s) { return s.id; }), base.skin);
    out.accent = isHex(saved.accent) ? saved.accent : (isHex(saved.customAccent) ? saved.customAccent : base.accent);
    out.second = isHex(saved.second) ? saved.second : (isHex(saved.customSecond) ? saved.customSecond : base.second);
    out.autoTheme = saved.autoTheme !== false;
    out.chart = pick(saved.chart, CHART_MODES.map(function (c) { return c.id; }), base.chart);
    out.opacity = Math.round(number(saved.opacity, OPACITY_MIN, OPACITY_MAX, base.opacity));
    out.scale = clampScale(typeof saved.scale === "number" ? saved.scale : undefined, base.scale);
    out.blur = saved.blur !== false;
    out.reactive = saved.reactive !== false;
    out.pollInterval = pick(Number(saved.pollInterval), POLL_RATES.map(function (p) { return p.value; }), base.pollInterval);
    out.clickThrough = saved.clickThrough !== false;
    out.autoOverlay = saved.autoOverlay !== false;
    out.csvLog = saved.csvLog === true;
    out.startWithWindows = saved.startWithWindows === true;
    out.reduceMotion = saved.reduceMotion === true;
    out.autoProfiles = saved.autoProfiles !== false;
    out.onboarded = saved.onboarded === true;
    out.clickThroughHint = saved.clickThroughHint === true;
    out.lang = pick(saved.lang, LANGUAGES, base.lang);
    out.hotkey = sanitizeHotkey(saved.hotkey);
    if (saved.profiles !== undefined) out.profiles = sanitizeProfiles(saved.profiles);
    else out.profiles = base.profiles;

    return out;
  }

  /* ------------------------- updates, data, checks ------------------------ */

  function compareVersions(a, b) {
    const parse = function (value) {
      return String(value == null ? "" : value).replace(/^v/i, "").split(/[.\-+]/).map(function (part) {
        const number = parseInt(part, 10);
        return Number.isFinite(number) ? number : 0;
      });
    };
    const left = parse(a);
    const right = parse(b);
    const length = Math.max(left.length, right.length, 3);
    for (let i = 0; i < length; i++) {
      const x = left[i] || 0;
      const y = right[i] || 0;
      if (x > y) return 1;
      if (x < y) return -1;
    }
    return 0;
  }

  /* Reads the GitHub release reply without trusting it. Anything unexpected
     becomes a plain "no update found" answer, never a crash. */
  function updateFromRelease(currentVersion, release) {
    const current = String(currentVersion || "0.0.0");
    const tag = release && typeof release.tag_name === "string" ? release.tag_name.trim() : "";
    const url = release && typeof release.html_url === "string" ? release.html_url.trim() : "";
    if (!tag) return { latest: "", url: "", newer: false, checked: true };
    const latest = tag.replace(/^v/i, "");
    const newer = compareVersions(latest, current) > 0;
    const safeUrl = /^https:\/\/github\.com\/Styxiasy\/AMD-Liquid-HUD\/releases\//i.test(url) ? url : "https://github.com/Styxiasy/AMD-Liquid-HUD/releases";
    return { latest: latest, url: safeUrl, newer: newer, checked: true };
  }

  function historyCapacityFor(ms) {
    const rate = typeof ms === "number" && Number.isFinite(ms) && ms > 0 ? ms : 500;
    return clamp(Math.round(60000 / rate), 24, 240);
  }

  function findProfileByExe(profiles, exe) {
    if (!Array.isArray(profiles) || typeof exe !== "string") return null;
    const wanted = exe.trim().toLowerCase();
    if (!wanted) return null;
    for (let i = 0; i < profiles.length; i++) {
      if (profiles[i] && profiles[i].exe === wanted) return profiles[i];
    }
    return null;
  }

  function exportSettings(settings, now) {
    const stamp = typeof now === "string" && now ? now : new Date().toISOString();
    return JSON.stringify({
      app: "Liquid HUD",
      format: 1,
      exportedAt: stamp,
      settings: sanitizeSettings(settings)
    }, null, 2);
  }

  function importSettings(text) {
    let raw;
    try {
      raw = JSON.parse(String(text == null ? "" : text));
    } catch (error) {
      return { ok: false, error: "invalid-json" };
    }
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return { ok: false, error: "invalid-shape" };
    const source = raw.settings && typeof raw.settings === "object" && !Array.isArray(raw.settings) ? raw.settings : raw;
    if (typeof source !== "object" || Array.isArray(source)) return { ok: false, error: "invalid-shape" };
    return { ok: true, settings: sanitizeSettings(source) };
  }

  function buildDiagnostics(info) {
    const data = info && typeof info === "object" ? info : {};
    const lines = [];
    lines.push("Liquid HUD diagnostics");
    lines.push("App version: " + (data.appVersion || "unknown"));
    lines.push("Platform: " + (data.platform || "unknown"));
    lines.push("Language: " + (data.language || "en"));
    lines.push("Reading source: " + (data.source || "unknown"));
    lines.push("GPU: " + (data.gpu || "unknown"));
    lines.push("CPU: " + (data.cpu || "unknown"));
    if (Array.isArray(data.sensors) && data.sensors.length) {
      lines.push("Sensors:");
      data.sensors.forEach(function (sensor) {
        lines.push("  " + (sensor.name || "sensor") + ": " + (sensor.status || "unknown"));
      });
    }
    if (Array.isArray(data.logs) && data.logs.length) {
      lines.push("Log files:");
      data.logs.forEach(function (log) {
        lines.push("  " + (log.name || "log") + ": " + (log.size || "0 B"));
      });
    } else {
      lines.push("Log files: none yet");
    }
    if (data.settings && typeof data.settings === "object") {
      const s = data.settings;
      lines.push("Settings: scale " + s.scale + "%, opacity " + s.opacity + "%, poll " + s.pollInterval + " ms, profiles " + (s.profileCount || 0));
    }
    lines.push("No personal data is included.");
    return lines.join("\n");
  }

  function channelLuminance(value) {
    const c = clamp(value, 0, 255) / 255;
    return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  }

  function relativeLuminance(hex) {
    const rgb = hexToRgb(hex);
    return 0.2126 * channelLuminance(rgb[0]) + 0.7152 * channelLuminance(rgb[1]) + 0.0722 * channelLuminance(rgb[2]);
  }

  function contrastRatio(first, second) {
    const a = relativeLuminance(first);
    const b = relativeLuminance(second);
    const light = Math.max(a, b);
    const dark = Math.min(a, b);
    return (light + 0.05) / (dark + 0.05);
  }

  function lookForOverlay(settings, hot) {
    return {
      version: 4,
      show: Object.assign({}, settings.show),
      corner: settings.corner,
      skin: settings.skin,
      accent: settings.accent,
      second: settings.second,
      hot: isHex(hot) ? hot : "",
      chart: settings.chart,
      opacity: settings.opacity,
      scale: settings.scale,
      blur: settings.blur,
      reactive: settings.reactive
    };
  }

  const api = {
    HEX: HEX,
    HISTORY_CAPACITY: HISTORY_CAPACITY,
    SCALE_MIN: SCALE_MIN,
    SCALE_MAX: SCALE_MAX,
    SCALE_DEFAULT: SCALE_DEFAULT,
    OPACITY_MIN: OPACITY_MIN,
    OPACITY_MAX: OPACITY_MAX,
    OPACITY_DEFAULT: OPACITY_DEFAULT,
    STORAGE_KEY: STORAGE_KEY,
    METRIC_KEYS: METRIC_KEYS,
    METRICS: METRICS,
    DEFAULT_SHOW: DEFAULT_SHOW,
    PRESETS: PRESETS,
    SKINS: SKINS,
    PALETTES: PALETTES,
    CORNERS: CORNERS,
    CHART_MODES: CHART_MODES,
    POLL_RATES: POLL_RATES,
    TABS: TABS,
    LANGUAGES: LANGUAGES,
    DEFAULT_HOTKEY: DEFAULT_HOTKEY,
    defaultSettings: defaultSettings,
    defaultProfiles: defaultProfiles,
    clamp: clamp,
    finiteOrNull: finiteOrNull,
    isHex: isHex,
    hexToRgb: hexToRgb,
    rgbToHex: rgbToHex,
    rgbString: rgbString,
    mix: mix,
    heat: heat,
    accentFor: accentFor,
    gpuVendorFor: gpuVendorFor,
    gpuThemeFor: gpuThemeFor,
    GPU_THEMES: GPU_THEMES,
    themeFromPair: themeFromPair,
    clampScale: clampScale,
    sizePreset: sizePreset,
    sparkPoints: sparkPoints,
    sparkGeometry: sparkGeometry,
    normalizeStats: normalizeStats,
    emptyStats: emptyStats,
    makeDemoStats: makeDemoStats,
    metricValue: metricValue,
    formatMetric: formatMetric,
    metricPercent: metricPercent,
    metricTone: metricTone,
    showForPreset: showForPreset,
    matchedPreset: matchedPreset,
    sanitizeSettings: sanitizeSettings,
    sanitizeProfiles: sanitizeProfiles,
    compareVersions: compareVersions,
    updateFromRelease: updateFromRelease,
    historyCapacityFor: historyCapacityFor,
    findProfileByExe: findProfileByExe,
    exportSettings: exportSettings,
    importSettings: importSettings,
    buildDiagnostics: buildDiagnostics,
    relativeLuminance: relativeLuminance,
    contrastRatio: contrastRatio,
    lookForOverlay: lookForOverlay
  };

  if (typeof module !== "undefined" && module.exports) module.exports = api;
  root.HudLogic = api;
})(typeof window !== "undefined" ? window : globalThis);
