/* Liquid HUD · runtime
   Vanilla JS, no framework. One polling loop, one animation frame per visual
   change, cached DOM references, and writes only when a value actually moves. */
(function () {
  "use strict";

  const H = window.HudLogic;
  if (!H) {
    console.error("Liquid HUD: hud_logic.js did not load.");
    return;
  }
  const I18N = window.HudI18n || null;
  const APP_VERSION = "4.4.0";
  const RELEASES_URL = "https://github.com/Styxiasy/AMD-Liquid-HUD/releases";

  const $ = function (id) { return document.getElementById(id); };
  const params = new URLSearchParams(location.search);
  const ROLE = window.__HUD_ROLE
    ? (window.__HUD_ROLE === "overlay" ? "overlay" : "settings")
    : (params.get("role") === "overlay" ? "overlay" : "settings");
  const IS_OVERLAY = ROLE === "overlay";
  const TAURI = !!(window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === "function");
  const INVOKE = TAURI ? window.__TAURI__.core.invoke.bind(window.__TAURI__.core) : null;
  const LISTEN = TAURI && window.__TAURI__.event && typeof window.__TAURI__.event.listen === "function"
    ? window.__TAURI__.event.listen.bind(window.__TAURI__.event)
    : null;

  if (TAURI) document.body.classList.add("is-tauri");
  if (IS_OVERLAY) document.body.classList.add("overlay-mode", TAURI ? "overlay-live" : "overlay-demo");

  /* ----------------------------- bridge --------------------------------- */

  async function call(command, payload) {
    if (!INVOKE) return { ok: false, offline: true };
    try {
      return { ok: true, value: await INVOKE(command, payload || {}) };
    } catch (error) {
      return { ok: false, error: typeof error === "string" ? error : String((error && error.message) || error) };
    }
  }

  async function invokeValue(command, payload) {
    const result = await call(command, payload);
    if (!result.ok && !result.offline) console.warn("HUD command failed: " + command, result.error);
    return result.ok ? result.value : null;
  }

  /* ------------------------------ state ---------------------------------- */

  function loadState() {
    if (IS_OVERLAY && TAURI) return H.sanitizeSettings({ tab: "dashboard" });
    let raw = {};
    try {
      raw = JSON.parse(localStorage.getItem(H.STORAGE_KEY) || "{}");
    } catch (error) { raw = {}; }
    return H.sanitizeSettings(raw);
  }

  const state = loadState();
  let activeTab = IS_OVERLAY ? "overlay" : state.tab;
  let appliedLang = null;
  let updateInfo = null;
  let updateBusy = false;
  let guideOpen = false;
  let lastFocusedBeforeGuide = null;

  function t(key, vars) {
    return I18N ? I18N.t(state.lang, key, vars) : key;
  }

  function applyLanguage(force) {
    if (IS_OVERLAY) return;
    if (!force && appliedLang === state.lang) return;
    appliedLang = state.lang;
    const info = I18N ? I18N.languageInfo(state.lang) : { id: state.lang, dir: "ltr" };
    document.documentElement.lang = info.id;
    document.documentElement.dir = info.dir;
    if (I18N) I18N.applyStatic(document, state.lang);
  }

  function cornerName(id) {
    return t("corner." + id);
  }

  function presetName(id) {
    return t(id === "custom" ? "preset.custom" : "preset." + id);
  }

  function chartName(id) {
    return t("chart." + id);
  }

  function metricLabel(key) {
    return t("metric." + key);
  }

  const history = {};
  H.METRIC_KEYS.forEach(function (key) { history[key] = []; });

  function capacityFor(ms) {
    return H.historyCapacityFor(ms);
  }
  let historyCapacity = capacityFor(state.pollInterval);
  let stats = H.emptyStats();
  let heatNow = 0;
  let lastSampleAt = 0;
  let demoStep = 0;
  let polling = false;
  let stopped = false;
  let pollTimer = null;
  let backendFailures = 0;
  let previewRaf = 0;
  let fitRaf = 0;
  let overlayPushTimer = null;
  let toastTimer = null;
  let viewLeaveTimer = null;
  let seenProfiles = {};
  let lastRenderedActive = null;
  let resetArmed = false;
  let resetTimer = null;
  let hotkeyCapture = false;
  let csvPath = "";
  let activeProfileId = null;
  let activeGame = null;
  let autoBaseLook = null;

  let miniMount = null;
  let canvasMount = null;
  let overlayMount = null;

  const tileRefs = {};
  const ui = {
    presetButtons: [], quickButtons: [], cornerButtons: [], skinButtons: [],
    paletteDots: [], chartButtons: [], metricInputs: [], pollButtons: []
  };

  const TILES = ["gpuLoad", "vram", "cpuLoad", "cpuTemp", "ram", "fan"];
  const LOOK_KEYS = ["show", "corner", "skin", "accent", "second", "chart", "opacity", "scale", "blur", "reactive"];

  /* --------------------------- tiny DOM helpers -------------------------- */

  const rootStyle = document.documentElement.style;
  const rootVars = {};

  function setVar(node, name, value) {
    if (!node) return;
    if (!node.__vars) node.__vars = {};
    if (node.__vars[name] !== value) {
      node.style.setProperty(name, value);
      node.__vars[name] = value;
    }
  }
  function setRootVar(name, value) {
    if (rootVars[name] === value) return;
    rootStyle.setProperty(name, value);
    rootVars[name] = value;
  }
  function setText(node, text) {
    if (node && node.__text !== text) {
      node.textContent = text;
      node.__text = text;
    }
  }
  function setPath(node, d) {
    if (node && node.__d !== d) {
      node.setAttribute("d", d);
      node.__d = d;
    }
  }
  function setData(node, name, value) {
    if (node && node.dataset[name] !== value) node.dataset[name] = value;
  }
  function setWidth(node, value) {
    if (node && node.__width !== value) {
      node.style.width = value;
      node.__width = value;
    }
  }
  function syncCheck(input, checked) {
    if (!input) return;
    if (input.checked !== checked) input.checked = checked;
    if (input.getAttribute("role") === "switch") input.setAttribute("aria-checked", checked ? "true" : "false");
  }
  function syncValue(input, value) {
    if (input && input.value !== String(value)) input.value = String(value);
  }
  function esc(value) {
    return String(value == null ? "" : value)
      .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;").replace(/'/g, "&#39;");
  }

  function showToast(message, tone) {
    if (IS_OVERLAY) return;
    const node = $("toast");
    if (!node) return;
    node.textContent = message;
    node.dataset.tone = tone || "";
    node.classList.add("is-visible");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { node.classList.remove("is-visible"); }, 3100);
  }

  /* ------------------------------ motion --------------------------------- */

  const reduceQuery = typeof window.matchMedia === "function"
    ? window.matchMedia("(prefers-reduced-motion: reduce)")
    : null;

  function motionEnabled() {
    return !(state.reduceMotion === true || (reduceQuery && reduceQuery.matches));
  }

  function motionMs(name, fallback) {
    if (!motionEnabled()) return 0;
    const raw = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    const value = parseFloat(raw);
    if (!Number.isFinite(value)) return fallback;
    return raw.indexOf("ms") !== -1 ? value : value * 1000;
  }

  function motionEase(fallback) {
    const raw = getComputedStyle(document.documentElement).getPropertyValue("--ease").trim();
    return raw || fallback;
  }

  /* --------------------------- accent and theme -------------------------- */

  function applyRootSecond() {
    setRootVar("--second", state.second);
    setRootVar("--second-rgb", H.rgbString(state.second));
  }

  function computeHeatNow() {
    return H.heat({
      gpuLoad: stats.gpu_usage,
      cpuLoad: stats.cpu_usage,
      gpuTemp: stats.gpu_temperature,
      cpuTemp: stats.cpu_temperature
    });
  }

  /* Follows the graphics card maker while autoTheme is on and no game profile
     is active. A manual palette or custom colour turns autoTheme off. */
  function activeGpuTheme() {
    if ((IS_OVERLAY && TAURI) || !state.autoTheme || activeProfileId) return null;
    if (!stats || stats.source === "UNAVAILABLE") return null;
    return H.gpuThemeFor(stats.gpu_name);
  }

  function applyGpuTheme() {
    const theme = activeGpuTheme();
    if (!theme) return;
    if (state.accent === theme.accent && state.second === theme.second) return;
    state.accent = theme.accent;
    state.second = theme.second;
    persist();
  }

  function activeHot() {
    const theme = activeGpuTheme();
    return theme ? theme.hot : (H.isHex(state.hot) ? state.hot : "#ff2d1f");
  }

  function displayAccent() {
    if (!state.reactive) return state.accent;
    return H.accentFor(state.accent, heatNow, activeHot());
  }

  function applyRootAccent(accent) {
    setRootVar("--accent", accent);
    setRootVar("--accent-rgb", H.rgbString(accent));
  }

  /* ------------------------------ history -------------------------------- */

  function pushHistory(sample) {
    H.METRIC_KEYS.forEach(function (key) {
      const list = history[key];
      list.push(H.metricValue(key, sample));
      if (list.length > historyCapacity) list.splice(0, list.length - historyCapacity);
    });
  }

  function trimHistory() {
    H.METRIC_KEYS.forEach(function (key) {
      const list = history[key];
      if (list.length > historyCapacity) list.splice(0, list.length - historyCapacity);
    });
  }

  function prefillDemoHistory() {
    for (let i = historyCapacity - 1; i >= 1; i--) pushHistory(H.makeDemoStats(-i));
  }

  /* ----------------------------- strip views ----------------------------- */

  const STRIP_ROWS = H.METRIC_KEYS.map(function (key) {
    const def = H.METRICS[key];
    return '<div class="srow" data-key="' + key + '" data-tone="good" hidden>' +
      '<div class="srow-copy"><span class="srow-label">' + def.short + '</span>' +
      '<span class="srow-val"><b>--</b><small>' + def.unit + '</small></span></div>' +
      '<svg class="srow-chart" viewBox="0 0 100 30" preserveAspectRatio="none" aria-hidden="true">' +
      '<path class="area"></path><path class="line"></path></svg>' +
      '<div class="srow-bar"><i></i></div></div>';
  }).join("");

  const STRIP_TEMPLATE =
    '<div class="strip" data-skin="liquid" data-chart="line">' +
      '<div class="strip-head">' +
        '<div class="strip-brand"><span class="strip-glyph"><svg viewBox="0 0 24 24"><path d="M12 2.6c3.9 3.5 6.6 6.6 6.6 10.5A6.6 6.6 0 0 1 12 19.7a6.6 6.6 0 0 1-6.6-6.6c0-3.9 2.7-7 6.6-10.5Z"/></svg></span>LIQUID</div>' +
        '<div class="strip-state"><i></i>LIVE</div>' +
      '</div>' +
      '<div class="strip-rows">' + STRIP_ROWS + '</div>' +
    '</div>';

  function mountStrip(slot, maxRows) {
    if (!slot) return null;
    slot.innerHTML = STRIP_TEMPLATE;
    const strip = slot.querySelector(".strip");
    const rows = {};
    H.METRIC_KEYS.forEach(function (key) {
      const row = strip.querySelector('.srow[data-key="' + key + '"]');
      rows[key] = {
        el: row,
        value: row.querySelector(".srow-val b"),
        line: row.querySelector(".line"),
        area: row.querySelector(".area"),
        bar: row.querySelector(".srow-bar i")
      };
    });
    return { slot: slot, strip: strip, rows: rows, maxRows: maxRows || 0, corner: null };
  }

  function visibleKeys(show, maxRows) {
    const keys = [];
    for (let i = 0; i < H.METRIC_KEYS.length; i++) {
      const key = H.METRIC_KEYS[i];
      if (show[key]) {
        keys.push(key);
        if (maxRows && keys.length >= maxRows) break;
      }
    }
    return keys;
  }

  function allMounts() {
    return [miniMount, canvasMount, overlayMount];
  }

  function animateSlotCorner(mount, fromX, fromY) {
    const slot = mount.slot;
    if (!slot.classList.contains("strip-slot") || typeof slot.animate !== "function") return;
    const ms = motionMs("--dur-med", 280);
    const dx = fromX - slot.offsetLeft;
    const dy = fromY - slot.offsetTop;
    if (ms <= 0 || (!dx && !dy)) return;
    slot.getAnimations().forEach(function (animation) { animation.cancel(); });
    slot.animate(
      [
        { transform: "translate3d(" + dx + "px, " + dy + "px, 0)" },
        { transform: "translate3d(0, 0, 0)" }
      ],
      { duration: ms, easing: motionEase("cubic-bezier(0.22, 1, 0.36, 1)") }
    );
  }

  function applyStripLook(mount, accent) {
    if (!mount) return;
    const strip = mount.strip;
    const slot = mount.slot;
    const prevCorner = mount.corner;
    const cornerMoved = prevCorner !== null && prevCorner !== state.corner;
    const fromX = cornerMoved ? slot.offsetLeft : 0;
    const fromY = cornerMoved ? slot.offsetTop : 0;
    setData(strip, "skin", state.skin);
    setData(strip, "chart", state.chart);
    const noBlur = state.blur === false;
    if (strip.classList.contains("no-blur") !== noBlur) strip.classList.toggle("no-blur", noBlur);
    setVar(strip, "--strip-alpha", (state.opacity / 100).toFixed(2));
    setVar(strip, "--accent", accent);
    setVar(strip, "--accent-rgb", H.rgbString(accent));
    setVar(strip, "--second", state.second);
    setVar(strip, "--second-rgb", H.rgbString(state.second));
    setData(slot, "corner", state.corner);

    const zoom = String(state.scale / 100);
    if (strip.__zoom !== zoom) {
      strip.style.zoom = zoom;
      strip.__zoom = zoom;
    }

    const shown = visibleKeys(state.show, mount.maxRows);
    H.METRIC_KEYS.forEach(function (key) {
      const hidden = shown.indexOf(key) === -1;
      if (mount.rows[key].el.hidden !== hidden) mount.rows[key].el.hidden = hidden;
    });
    if (cornerMoved) animateSlotCorner(mount, fromX, fromY);
    mount.corner = state.corner;
  }

  function updateStripValues() {
    const list = allMounts();
    for (let m = 0; m < list.length; m++) {
      const mount = list[m];
      if (!mount) continue;
      const shown = visibleKeys(state.show, mount.maxRows);
      for (let i = 0; i < shown.length; i++) {
        const key = shown[i];
        const row = mount.rows[key];
        const value = H.metricValue(key, stats);
        setText(row.value, H.formatMetric(key, value, false));
        setData(row.el, "tone", H.metricTone(key, value, stats));
        if (state.chart === "line") {
          const geometry = H.sparkGeometry(history[key], historyCapacity);
          setPath(row.line, geometry.line);
          setPath(row.area, geometry.area);
        } else if (state.chart === "bar") {
          setWidth(row.bar, H.metricPercent(key, value, stats).toFixed(1) + "%");
        }
      }
    }
  }

  function updatePreviewScales() {
    if (IS_OVERLAY) return;
    const previews = [miniMount, canvasMount];
    for (let i = 0; i < previews.length; i++) {
      const mount = previews[i];
      if (!mount) continue;
      const stage = mount.slot.closest(".mini-canvas, .game-canvas");
      if (!stage) continue;
      const stripH = mount.strip.offsetHeight;
      const stripW = mount.strip.offsetWidth;
      if (!stripH || !stripW || !stage.clientHeight) continue;

      const isMini = stage.classList.contains("mini-canvas");
      const gutter = isMini ? 18 : 26;
      const availH = Math.max(40, stage.clientHeight - gutter);
      const availW = Math.max(100, stage.clientWidth - gutter);
      const natural = Math.min(1, availH / stripH, availW / stripW);
      let scale = natural;
      if (!isMini) {
        const limit = Math.min(availH / stripH, availW / stripW, 1.12);
        scale = Math.min(limit, natural * (state.scale / 100));
      }
      mount.slot.style.setProperty("--preview-scale", scale.toFixed(3));
    }
  }

  function schedulePreviewScale() {
    if (IS_OVERLAY || previewRaf) return;
    previewRaf = requestAnimationFrame(function () {
      previewRaf = 0;
      updatePreviewScales();
    });
  }

  function requestOverlayFit() {
    if (!IS_OVERLAY || fitRaf) return;
    fitRaf = requestAnimationFrame(function () {
      fitRaf = 0;
      const root = $("stripRoot");
      if (!root) return;
      const rect = root.getBoundingClientRect();
      if (rect.width < 1 || rect.height < 1) return;
      invokeValue("fit_overlay", {
        width: Math.ceil(rect.width),
        height: Math.ceil(rect.height),
        side: state.corner
      });
    });
  }

  /* ------------------------------ dashboard ------------------------------ */

  function buildTiles() {
    const grid = $("tilesGrid");
    if (!grid) return;
    grid.innerHTML = TILES.map(function (key) {
      const def = H.METRICS[key];
      return '<article class="card stat-tile" data-key="' + key + '" aria-label="' + esc(metricLabel(key)) + '">' +
        '<div class="tile-head"><span class="eyebrow">' + esc(metricLabel(key)) + '</span><span class="tile-dot" data-tone="good"></span></div>' +
        '<div class="tile-value"><b>--</b><small>' + def.unit + '</small></div>' +
        '<svg class="tile-spark" viewBox="0 0 100 30" preserveAspectRatio="none" aria-hidden="true"><path class="spark-area"></path><path class="spark-line"></path></svg>' +
        '<div class="tile-bar"><i></i></div>' +
        '<div class="tile-foot"><span class="tile-note">--</span><span class="tile-side">--</span></div>' +
      '</article>';
    }).join("");
    TILES.forEach(function (key) {
      const root = grid.querySelector('.stat-tile[data-key="' + key + '"]');
      tileRefs[key] = {
        dot: root.querySelector(".tile-dot"),
        value: root.querySelector(".tile-value b"),
        line: root.querySelector(".spark-line"),
        area: root.querySelector(".spark-area"),
        bar: root.querySelector(".tile-bar i"),
        note: root.querySelector(".tile-note"),
        side: root.querySelector(".tile-side")
      };
    });
  }

  function clockText(value) {
    return value == null ? "--" : Math.round(value) + " MHz";
  }

  function tileFoot(key) {
    if (key === "gpuLoad") return [t("tile.coreClock"), clockText(stats.gpu_clock)];
    if (key === "cpuLoad") return [t("tile.cpuClock"), clockText(stats.cpu_clock)];
    if (key === "vram") {
      return [t("tile.ofTotal"), stats.vram_used != null && stats.vram_total != null
        ? Number(stats.vram_used).toFixed(1) + " / " + Number(stats.vram_total).toFixed(1) + " GB"
        : "--"];
    }
    if (key === "ram") {
      return [t("tile.ofTotal"), stats.ram_used != null && stats.ram_total != null
        ? Number(stats.ram_used).toFixed(1) + " / " + Number(stats.ram_total).toFixed(1) + " GB"
        : "--"];
    }
    if (key === "cpuTemp") return [t("tile.tctl"), clockText(stats.cpu_clock)];
    const fan = stats.gpu_fan_rpm;
    return [t("tile.gpuCooling"), fan == null ? "--" : fan >= 2000 ? t("tile.fanHigh") : fan >= 1000 ? t("tile.fanBalanced") : t("tile.fanQuiet")];
  }

  function pollLabel(ms) {
    return ms === 1000 ? "1 s" : ms === 2000 ? "2 s" : ms + " ms";
  }

  function setFpsChip(tone, label) {
    const chip = $("fpsChip");
    if (!chip) return;
    setData(chip, "tone", tone);
    if (chip.__label !== label) {
      const textNode = chip.lastChild;
      if (textNode && textNode.nodeType === 3) textNode.nodeValue = " " + label;
      chip.__label = label;
    }
  }

  function renderDashboard() {
    if (IS_OVERLAY) return;

    const fps = stats.game_fps;
    const frame = stats.frame_time;
    const fpsTone = fps == null ? "off" : fps >= 60 ? "good" : fps >= 30 ? "warn" : "hot";
    setText($("heroFps"), H.formatMetric("fps", fps, false));
    setText($("heroFrameTime"), frame != null ? frame.toFixed(1) + " ms" : "-- ms");
    setText($("heroFeel"), fps == null ? t("dash.noGame") : fps >= 120 ? t("dash.feelUltra") : fps >= 60 ? t("dash.feelSmooth") : fps >= 30 ? t("dash.feelPlayable") : t("dash.feelChoppy"));
    setFpsChip(fpsTone, fps == null ? t("dash.noGame") : t("dash.inGame"));

    const fpsGeo = H.sparkGeometry(history.fps, historyCapacity);
    setPath($("sparkFpsLine"), fpsGeo.line);
    setPath($("sparkFpsArea"), fpsGeo.area);

    const temp = stats.gpu_temperature;
    const tempPct = H.metricPercent("gpuTemp", temp, stats);
    const tempTone = H.metricTone("gpuTemp", temp, stats);
    setText($("gpuTempValue"), H.formatMetric("gpuTemp", temp, false));
    setVar($("gpuTempGauge"), "--p", tempPct.toFixed(1));
    setWidth($("gpuTempBar"), tempPct.toFixed(1) + "%");
    setData($("tempTag"), "tone", tempTone);
    setText($("tempTag"), temp == null ? t("dash.noData") : tempTone === "hot" ? t("dash.hot") : tempTone === "warn" ? t("dash.warm") : t("dash.cool"));
    setText($("gpuHotspotNote"), stats.gpu_hotspot != null ? Math.round(stats.gpu_hotspot) + " °C" : "--");
    setText($("tempPowerNote"), stats.gpu_power != null ? Math.round(stats.gpu_power) + " W" : "--");

    const powerTone = H.metricTone("gpuPower", stats.gpu_power, stats);
    setText($("gpuPowerValue"), H.formatMetric("gpuPower", stats.gpu_power, false));
    setData($("powerTag"), "tone", powerTone);
    setText($("powerTag"), stats.gpu_power == null ? t("dash.noData") : powerTone === "hot" ? t("dash.peak") : powerTone === "warn" ? t("dash.loaded") : t("dash.stable"));
    const powerGeo = H.sparkGeometry(history.gpuPower, historyCapacity);
    setPath($("sparkPowerLine"), powerGeo.line);
    setPath($("sparkPowerArea"), powerGeo.area);
    setText($("powerNote"), stats.gpu_fan_rpm != null ? t("dash.fanAbout", { n: Math.round(stats.gpu_fan_rpm) }) : t("dash.fanNone"));
    setText($("powerClock"), clockText(stats.gpu_clock));

    for (let t = 0; t < TILES.length; t++) {
      const key = TILES[t];
      const ref = tileRefs[key];
      if (!ref) continue;
      const value = H.metricValue(key, stats);
      setText(ref.value, H.formatMetric(key, value, true));
      setData(ref.dot, "tone", H.metricTone(key, value, stats));
      const geometry = H.sparkGeometry(history[key], historyCapacity);
      setPath(ref.line, geometry.line);
      setPath(ref.area, geometry.area);
      setWidth(ref.bar, H.metricPercent(key, value, stats).toFixed(1) + "%");
      const foot = tileFoot(key);
      setText(ref.note, foot[0]);
      setText(ref.side, foot[1]);
    }

    setText($("gpuName"), stats.gpu_name);
    setText($("cpuName"), stats.cpu_name);
    setText($("hwSource"), stats.source);
    setText($("hwPoll"), pollLabel(state.pollInterval));

    const source = stats.source;
    const isDemo = source === "DEMO";
    const isDown = source === "UNAVAILABLE" || source === "LIVE";
    const pill = $("sourcePill");
    if (pill) {
      pill.classList.toggle("is-demo", isDemo);
      pill.classList.toggle("is-error", isDown);
      pill.classList.toggle("is-live", !isDemo && !isDown);
      pill.title = stats.gpu_name + " · " + stats.cpu_name;
    }
    setText($("sourceText"), isDemo ? t("source.demo") : isDown ? t("source.none") : t("source.live"));
    setText($("updatedAgo"), updateAgoText());
    setText($("railProfileName"), t("dash.layoutSuffix", { name: presetName(state.preset) }));
  }

  function updateAgoText() {
    if (!lastSampleAt) return t("dash.waiting");
    const seconds = Math.max(0, Math.floor((Date.now() - lastSampleAt) / 1000));
    return seconds <= 1 ? t("dash.updatedNow") : t("dash.updatedAgo", { n: seconds });
  }

  function renderAgo() {
    const node = $("updatedAgo");
    if (!node || IS_OVERLAY) return;
    setText(node, updateAgoText());
  }

  /* ------------------------------ controls ------------------------------- */

  function buildControls() {
    const quick = $("quickPresets");
    if (quick) {
      quick.innerHTML = H.PRESETS && Object.keys(H.PRESETS).map(function (id) {
        const preset = H.PRESETS[id];
        return '<button type="button" class="quick-preset" data-preset="' + id + '" aria-pressed="false"><b>' + esc(presetName(id)) + '</b><span>' + esc(t("dash.readingsCount", { n: preset.show.length })) + '</span></button>';
      }).join("");
    }

    const corners = $("cornerControl");
    if (corners) {
      corners.innerHTML = H.CORNERS.map(function (corner) {
        return '<button type="button" class="corner-button" data-corner="' + corner.id + '" aria-pressed="false"><span class="corner-glyph" data-corner="' + corner.id + '" aria-hidden="true"></span>' + esc(cornerName(corner.id)) + '</button>';
      }).join("");
    }

    const skins = $("skinControl");
    if (skins) {
      skins.innerHTML = H.SKINS.map(function (skin) {
        return '<button type="button" class="skin-option" data-skin="' + skin.id + '"><span class="skin-swatch"></span><span class="skin-name"><b>' + skin.name + '</b><span>' + skin.hint + '</span></span></button>';
      }).join("");
    }

    const palette = $("paletteControl");
    if (palette) {
      palette.innerHTML = H.PALETTES.map(function (p) {
        return '<button type="button" class="palette-dot" data-palette="' + p.id + '" style="--dot-a:' + p.accent + ';--dot-b:' + p.second + '" title="' + p.name + '" aria-label="' + p.name + ' palette"></button>';
      }).join("");
    }

    const metrics = $("metricToggles");
    if (metrics) {
      metrics.innerHTML = H.METRIC_KEYS.map(function (key) {
        const label = esc(metricLabel(key));
        return '<label class="metric-toggle"><input type="checkbox" role="switch" aria-checked="false" aria-label="' + label + '" data-metric="' + key + '"><span class="check" aria-hidden="true"></span><span>' + label + '</span></label>';
      }).join("");
    }

    ui.presetButtons = Array.prototype.slice.call(document.querySelectorAll("#presetControl [data-preset]"));
    ui.quickButtons = Array.prototype.slice.call(document.querySelectorAll("#quickPresets [data-preset]"));
    ui.cornerButtons = Array.prototype.slice.call(document.querySelectorAll("#cornerControl [data-corner]"));
    ui.skinButtons = Array.prototype.slice.call(document.querySelectorAll("#skinControl [data-skin]"));
    ui.paletteDots = Array.prototype.slice.call(document.querySelectorAll("#paletteControl [data-palette]"));
    ui.chartButtons = Array.prototype.slice.call(document.querySelectorAll("#chartControl [data-chart]"));
    ui.metricInputs = Array.prototype.slice.call(document.querySelectorAll("#metricToggles input[data-metric]"));
    ui.pollButtons = Array.prototype.slice.call(document.querySelectorAll("#pollControl [data-poll]"));
  }

  function byId(list, key) {
    for (let i = 0; i < list.length; i++) {
      const node = list[i];
      if (node.dataset.preset === key || node.dataset.skin === key || node.dataset.corner === key ||
          node.dataset.chart === key || node.dataset.palette === key || node.dataset.poll === key) return node;
    }
    return null;
  }

  function nameOf(list, id) {
    for (let i = 0; i < list.length; i++) if (list[i].id === id) return list[i].name;
    return id;
  }

  function paletteId() {
    for (let i = 0; i < H.PALETTES.length; i++) {
      const p = H.PALETTES[i];
      if (p.accent.toLowerCase() === state.accent.toLowerCase()) return p.id;
    }
    return "";
  }

  function csvText() {
    if (!state.csvLog) return t("system.csvOff");
    if (!csvPath) return t("system.csvStarting");
    return t("system.csvSaving", { path: csvPath });
  }

  function updateActiveChip() {
    const chip = $("activeGameChip");
    const clear = $("clearActiveGame");
    if (!chip || !clear) return;
    chip.hidden = !activeGame;
    clear.hidden = !activeGame;
    if (activeGame) {
      chip.textContent = activeProfileId
        ? t("profiles.profileActive", { name: activeGame.name })
        : t("profiles.detected", { name: activeGame.name });
      chip.title = activeGame.exe || activeGame.name;
    }
  }

  function renderSettingsUI() {
    if (IS_OVERLAY) return;

    applyLanguage(false);
    document.body.classList.toggle("reduce-motion", state.reduceMotion === true);

    const count = visibleKeys(state.show, 0).length;
    const currentPreset = presetName(state.preset);

    for (let i = 0; i < ui.presetButtons.length; i++) {
      const active = ui.presetButtons[i].dataset.preset === state.preset;
      ui.presetButtons[i].classList.toggle("is-active", active);
      ui.presetButtons[i].setAttribute("aria-pressed", active ? "true" : "false");
    }
    for (let i = 0; i < ui.quickButtons.length; i++) {
      const active = ui.quickButtons[i].dataset.preset === state.preset;
      ui.quickButtons[i].classList.toggle("is-active", active);
      ui.quickButtons[i].setAttribute("aria-pressed", active ? "true" : "false");
    }
    for (let i = 0; i < ui.cornerButtons.length; i++) {
      const active = ui.cornerButtons[i].dataset.corner === state.corner;
      ui.cornerButtons[i].classList.toggle("is-active", active);
      ui.cornerButtons[i].setAttribute("aria-pressed", active ? "true" : "false");
    }
    for (let i = 0; i < ui.skinButtons.length; i++) {
      const active = ui.skinButtons[i].dataset.skin === state.skin;
      ui.skinButtons[i].classList.toggle("is-active", active);
      ui.skinButtons[i].setAttribute("aria-pressed", active ? "true" : "false");
    }
    const activePalette = paletteId();
    for (let i = 0; i < ui.paletteDots.length; i++) {
      const active = ui.paletteDots[i].dataset.palette === activePalette;
      ui.paletteDots[i].classList.toggle("is-active", active);
      ui.paletteDots[i].setAttribute("aria-pressed", active ? "true" : "false");
    }
    for (let i = 0; i < ui.chartButtons.length; i++) {
      const active = ui.chartButtons[i].dataset.chart === state.chart;
      ui.chartButtons[i].classList.toggle("is-active", active);
      ui.chartButtons[i].setAttribute("aria-pressed", active ? "true" : "false");
    }
    for (let i = 0; i < ui.pollButtons.length; i++) {
      const active = Number(ui.pollButtons[i].dataset.poll) === state.pollInterval;
      ui.pollButtons[i].classList.toggle("is-active", active);
      ui.pollButtons[i].setAttribute("aria-pressed", active ? "true" : "false");
    }
    for (let i = 0; i < ui.metricInputs.length; i++) {
      const input = ui.metricInputs[i];
      syncCheck(input, state.show[input.dataset.metric] === true);
    }

    syncCheck($("blurToggle"), state.blur);
    syncCheck($("reactiveToggle"), state.reactive);
    syncCheck($("clickThrough"), state.clickThrough);
    syncCheck($("autoOverlay"), state.autoOverlay);
    syncCheck($("autoProfiles"), state.autoProfiles);
    syncCheck($("csvToggle"), state.csvLog);
    syncCheck($("autostartToggle"), state.startWithWindows);
    syncCheck($("reduceMotion"), state.reduceMotion);

    const scaleRange = $("scaleRange");
    syncValue(scaleRange, state.scale);
    setVar(scaleRange, "--fill", (((state.scale - H.SCALE_MIN) / (H.SCALE_MAX - H.SCALE_MIN)) * 100).toFixed(1) + "%");
    if (scaleRange) scaleRange.setAttribute("aria-valuetext", state.scale + "%");
    setText($("scaleOutput"), state.scale + "%");
    const opacityRange = $("opacityRange");
    syncValue(opacityRange, state.opacity);
    setVar(opacityRange, "--fill", (((state.opacity - H.OPACITY_MIN) / (H.OPACITY_MAX - H.OPACITY_MIN)) * 100).toFixed(1) + "%");
    if (opacityRange) opacityRange.setAttribute("aria-valuetext", state.opacity + "%");
    setText($("opacityOutput"), state.opacity + "%");

    if ($("accentPicker")) $("accentPicker").value = state.accent;
    if ($("secondPicker")) $("secondPicker").value = state.second;

    const hotkeyButton = $("hotkeyButton");
    setText($("layoutHint"), currentPreset + " · " + count + " " + (count === 1 ? t("studio.rowOne") : t("studio.rowMany")));
    setText($("readingCount"), t("studio.readingCount", { n: count }));
    setText($("skinHint"), nameOf(H.SKINS, state.skin));
    const gpuTheme = activeGpuTheme();
    const paletteName = activePalette
      ? nameOf(H.PALETTES, activePalette)
      : (gpuTheme && gpuTheme.accent.toLowerCase() === state.accent.toLowerCase() ? gpuTheme.name : t("preset.custom"));
    setText($("paletteHint"), paletteName);
    setText($("canvasPresetLabel"), currentPreset);
    setText($("canvasCornerLabel"), cornerName(state.corner));
    setText($("canvasRowCount"), t("studio.rows", { n: count, scale: state.scale }));
    setText($("railPresetHint"), t("dash.readingsCount", { n: count }));
    setText($("railProfileName"), t("dash.layoutSuffix", { name: currentPreset }));
    setText($("hwPoll"), pollLabel(state.pollInterval));
    setText($("aboutVersion"), t("system.aboutVersion", { version: APP_VERSION }));
    setText($("versionLabel"), APP_VERSION);

    if (hotkeyButton) {
      setText(hotkeyButton, hotkeyCapture ? t("system.hotkeyPress") : state.hotkey.label);
      hotkeyButton.classList.toggle("is-capturing", hotkeyCapture);
      hotkeyButton.setAttribute("aria-label", t("system.hotkey") + ": " + (hotkeyCapture ? t("system.hotkeyPress") : state.hotkey.label));
    }
    const hotkeyHint = $("hotkeyHint");
    if (hotkeyHint) {
      setText(hotkeyHint, hotkeyCapture
        ? t("system.hotkeyCapture")
        : t("system.hotkeyHint"));
    }

    const csvNode = $("csvPath");
    if (csvNode) {
      setText(csvNode, csvText());
      csvNode.classList.toggle("is-on", state.csvLog === true);
      csvNode.title = csvText();
    }
    const languageSelect = $("languageSelect");
    if (languageSelect) syncValue(languageSelect, state.lang);
    renderUpdateState();
    updateActiveChip();
  }

  /* ------------------------------ profiles ------------------------------- */

  function initials(name) {
    const parts = String(name).replace(/[^A-Za-z0-9]+/g, " ").trim().split(/\s+/).filter(Boolean);
    if (!parts.length) return "??";
    if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
    return (parts[0].charAt(0) + parts[1].charAt(0)).toUpperCase();
  }

  function findProfile(id) {
    for (let i = 0; i < state.profiles.length; i++) if (state.profiles[i].id === id) return state.profiles[i];
    return null;
  }

  function snapshotLook() {
    return {
      accent: state.accent, second: state.second, skin: state.skin, chart: state.chart,
      preset: state.preset, show: Object.assign({}, state.show), corner: state.corner
    };
  }

  function renderProfiles() {
    if (IS_OVERLAY) return;
    const grid = $("profilesGrid");
    if (!grid) return;
    if (!state.profiles.length) {
      grid.innerHTML = '<div class="card profile-empty">' + esc(t("profiles.none")) + '</div>';
      seenProfiles = {};
      lastRenderedActive = activeProfileId;
      updateActiveChip();
      return;
    }
    const entering = {};
    state.profiles.forEach(function (p) { if (!seenProfiles[p.id]) entering[p.id] = true; });
    const activeChanged = activeProfileId !== lastRenderedActive;
    grid.innerHTML = state.profiles.map(function (p) {
      const active = activeProfileId === p.id;
      return '<article class="card profile-card' + (active ? " is-active" : "") + (entering[p.id] ? " is-new" : "") + (active && activeChanged ? " is-activated" : "") + '" data-profile="' + esc(p.id) + '" style="--p1:' + p.accent + ';--p2:' + p.second + '">' +
        '<div class="profile-art">' +
          '<span class="profile-tag">' + esc(p.tag) + '</span>' +
          (active
            ? '<span class="profile-active-flag"><i aria-hidden="true"></i>' + esc(t("profiles.active")) + '</span>'
            : '<button type="button" class="profile-delete" data-delete="' + esc(p.id) + '" aria-label="' + esc(t("profiles.delete", { name: p.name })) + '"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 7h14M10 7V5h4v2M7 7l1 12h8l1-12"/></svg></button>') +
          '<span class="profile-monogram" aria-hidden="true">' + esc(initials(p.name)) + '</span>' +
        '</div>' +
        '<div class="profile-body">' +
          '<div class="profile-title-row"><b>' + esc(p.name) + '</b></div>' +
          '<span class="profile-exe">' + esc(p.exe) + '</span>' +
          '<div class="profile-meta"><span>' + esc(nameOf(H.SKINS, p.skin)) + '</span><span>' + esc(presetName(p.preset)) + '</span><span>' + esc(cornerName(p.corner)) + '</span><span>' + esc(chartName(p.chart)) + '</span></div>' +
          '<div class="profile-actions">' +
            '<div class="profile-swatches" aria-hidden="true"><i style="--sw:' + p.accent + '"></i><i style="--sw:' + p.second + '"></i></div>' +
            '<button type="button" class="profile-apply" data-apply="' + esc(p.id) + '" aria-pressed="' + (active ? "true" : "false") + '">' + esc(active ? t("profiles.liveNow") : t("profiles.previewLook")) + '</button>' +
          '</div>' +
        '</div>' +
      '</article>';
    }).join("");
    const current = {};
    state.profiles.forEach(function (p) { current[p.id] = true; });
    seenProfiles = current;
    lastRenderedActive = activeProfileId;
    updateActiveChip();
  }

  function applyProfile(id, fromGame) {
    const p = findProfile(id);
    if (!p) return false;
    if (fromGame && !autoBaseLook) autoBaseLook = snapshotLook();
    state.accent = p.accent;
    state.second = p.second;
    state.skin = p.skin;
    state.chart = p.chart;
    state.preset = p.preset;
    state.show = H.showForPreset(p.preset);
    state.corner = p.corner;
    activeProfileId = p.id;
    activeGame = { exe: p.exe, name: p.name, auto: !!fromGame };
    persist();
    refreshLook();
    renderProfiles();
    if (!fromGame) showToast(t("toast.profileLoaded", { name: p.name }), "ok");
    return true;
  }

  function clearActiveGame(restore, silent) {
    activeProfileId = null;
    activeGame = null;
    if (restore && autoBaseLook) {
      Object.keys(autoBaseLook).forEach(function (key) {
        state[key] = key === "show" ? Object.assign({}, autoBaseLook.show) : autoBaseLook[key];
      });
    }
    autoBaseLook = null;
    persist();
    refreshLook();
    renderProfiles();
    if (!silent) showToast(t("toast.profileEnded"));
  }

  function deleteProfile(id) {
    const p = findProfile(id);
    if (!p) return;
    if (activeProfileId === id) {
      activeProfileId = null;
      activeGame = null;
      autoBaseLook = null;
    }
    state.profiles = state.profiles.filter(function (item) { return item.id !== id; });
    persist();
    renderProfiles();
    refreshLook();
    showToast(t("toast.profileRemoved", { name: p.name }));
  }

  function onGameActivity(payload) {
    if (!payload || typeof payload !== "object") return;
    if (payload.active && payload.exclusive) {
      showToast(t("toast.exclusive"), "error");
    }
    if (payload.active) {
      const exe = typeof payload.exe === "string" ? payload.exe.toLowerCase() : "";
      if (exe && state.autoProfiles) {
        const match = H.findProfileByExe(state.profiles, exe);
        if (match) {
          applyProfile(match.id, true);
          return;
        }
        activeProfileId = null;
        activeGame = { exe: exe, name: exe, auto: true };
        renderProfiles();
      }
      return;
    }
    if (autoBaseLook) {
      clearActiveGame(true, true);
    } else if (activeGame) {
      activeProfileId = null;
      activeGame = null;
      renderProfiles();
    }
  }

  /* --------------------------- state mutations --------------------------- */

  function persist() {
    if (IS_OVERLAY) return;
    try {
      localStorage.setItem(H.STORAGE_KEY, JSON.stringify(state));
    } catch (error) { /* storage can be full or blocked; the session still works */ }
  }

  function pushOverlay() {
    if (IS_OVERLAY || !TAURI) return;
    clearTimeout(overlayPushTimer);
    overlayPushTimer = setTimeout(function () {
      overlayPushTimer = null;
      invokeValue("sync_settings", { json: JSON.stringify(H.lookForOverlay(state, activeHot())) });
    }, 70);
  }

  function sendOverlayNow() {
    if (IS_OVERLAY || !TAURI) return;
    invokeValue("sync_settings", { json: JSON.stringify(H.lookForOverlay(state, activeHot())) });
  }

  function syncFpsWanted() {
    if (!TAURI || IS_OVERLAY) return;
    invokeValue("set_fps_wanted", { enabled: state.show.fps === true });
  }

  function refreshLook() {
    applyGpuTheme();
    const accent = displayAccent();
    applyRootAccent(accent);
    applyRootSecond();
    const mounts = allMounts();
    for (let i = 0; i < mounts.length; i++) applyStripLook(mounts[i], accent);
    updateStripValues();
    if (IS_OVERLAY) {
      requestOverlayFit();
      return;
    }
    renderSettingsUI();
    renderDashboard();
    schedulePreviewScale();
    pushOverlay();
  }

  function changeLook() {
    persist();
    refreshLook();
  }

  function setPreset(id) {
    if (!H.PRESETS[id] || IS_OVERLAY) return;
    state.preset = id;
    state.show = H.showForPreset(id);
    persist();
    syncFpsWanted();
    refreshLook();
    showToast(t("toast.presetApplied", { name: presetName(id) }), "ok");
  }

  function setMetric(key, enabled) {
    if (!state.show.hasOwnProperty(key)) return;
    if (!enabled && visibleKeys(state.show, 0).length <= 1) {
      const input = ui.metricInputs.find(function (node) { return node.dataset.metric === key; });
      syncCheck(input, true);
      showToast(t("toast.keepOne"));
      return;
    }
    state.show[key] = enabled;
    state.preset = H.matchedPreset(state.show);
    if (key === "fps") syncFpsWanted();
    changeLook();
  }

  function resetLook() {
    const base = H.defaultSettings();
    ["show", "preset", "corner", "skin", "accent", "second", "autoTheme", "chart", "opacity", "scale", "blur", "reactive"].forEach(function (key) {
      state[key] = key === "show" ? Object.assign({}, base.show) : base[key];
    });
    syncFpsWanted();
    changeLook();
    showToast(t("toast.lookReset"), "ok");
  }

  function setPoll(ms) {
    if (!H.POLL_RATES.some(function (p) { return p.value === ms; })) return;
    state.pollInterval = ms;
    historyCapacity = capacityFor(ms);
    trimHistory();
    persist();
    renderSettingsUI();
    renderDashboard();
    updateStripValues();
    schedulePreviewScale();
    restartPolling();
    showToast(t("toast.refreshing", { rate: pollLabel(ms) }), "ok");
  }

  async function setCsv(enabled, quiet) {
    if (!TAURI) {
      state.csvLog = enabled;
      csvPath = enabled ? "%LOCALAPPDATA%\\AMDLiquidHUD\\logs\\readings-<time>.csv" : "";
      persist();
      renderSettingsUI();
      if (!quiet) showToast(enabled ? t("toast.csvAvailable") : t("toast.csvOff"));
      return;
    }
    const result = await call("set_csv_log", { enabled: enabled });
    if (!result.ok) {
      syncCheck($("csvToggle"), state.csvLog);
      showToast(typeof result.error === "string" ? result.error : t("toast.csvError"), "error");
      return;
    }
    state.csvLog = enabled;
    csvPath = enabled ? String(result.value || "") : "";
    persist();
    renderSettingsUI();
    if (!quiet) {
      showToast(enabled ? (csvPath ? t("toast.csvOn", { path: csvPath }) : t("toast.csvOnNew")) : t("toast.csvOff"), "ok");
    }
  }

  async function setClickThrough(enabled) {
    state.clickThrough = enabled;
    persist();
    if (TAURI) await invokeValue("set_click_through", { enabled: enabled });
    renderSettingsUI();
    // One-time hint the first time click-through is switched on.
    if (enabled && !state.clickThroughHint) {
      state.clickThroughHint = true;
      persist();
      showToast(t("toast.clickThroughOn"), "ok");
    }
  }

  async function toggleClickThroughByKey() {
    await setClickThrough(!state.clickThrough);
    showToast(state.clickThrough ? t("toast.clickThroughOn") : t("toast.clickThroughOff"), "ok");
  }

  async function setAutoOverlay(enabled) {
    state.autoOverlay = enabled;
    persist();
    if (TAURI) await invokeValue("set_game_switch", { enabled: enabled });
    renderSettingsUI();
    showToast(enabled ? t("toast.autoOverlayOn") : t("toast.autoOverlayOff"));
  }

  function cycleCorner() {
    const index = H.CORNERS.findIndex(function (c) { return c.id === state.corner; });
    state.corner = H.CORNERS[(index + 1) % H.CORNERS.length].id;
    changeLook();
    showToast(t("toast.anchor", { name: cornerName(state.corner) }), "ok");
  }

  function cycleSkin() {
    const index = H.SKINS.findIndex(function (s) { return s.id === state.skin; });
    state.skin = H.SKINS[(index + 1) % H.SKINS.length].id;
    changeLook();
    showToast(t("toast.style", { name: nameOf(H.SKINS, state.skin) }), "ok");
  }

  async function refreshAutostart() {
    if (!TAURI || IS_OVERLAY) return;
    const result = await call("autostart_status");
    if (result.ok) {
      state.startWithWindows = result.value === true;
      persist();
      syncCheck($("autostartToggle"), state.startWithWindows);
    }
  }

  async function setAutostart(enabled) {
    if (!TAURI) {
      state.startWithWindows = enabled;
      persist();
      renderSettingsUI();
      showToast(t("toast.autostartDesktop"));
      return;
    }
    const toggle = $("autostartToggle");
    if (toggle) toggle.disabled = true;
    const result = await call("set_autostart", { enabled: enabled });
    if (toggle) toggle.disabled = false;
    if (!result.ok) {
      syncCheck(toggle, state.startWithWindows);
      showToast(typeof result.error === "string" ? result.error : t("toast.autostartError"), "error");
      return;
    }
    if (result.value === "asked") {
      showToast(t("toast.autostartAsk"), "ok");
      [1400, 3500, 7000].forEach(function (delay) { setTimeout(refreshAutostart, delay); });
      return;
    }
    state.startWithWindows = enabled;
    persist();
    renderSettingsUI();
    showToast(enabled ? t("toast.autostartOn") : t("toast.autostartOff"), "ok");
  }

  async function syncBackendOnBoot() {
    if (!TAURI || IS_OVERLAY) return;
    invokeValue("set_fps_wanted", { enabled: state.show.fps === true });
    invokeValue("set_game_switch", { enabled: state.autoOverlay });
    invokeValue("set_click_through", { enabled: state.clickThrough });

    const savedPath = await call("csv_log_path");
    if (savedPath.ok && typeof savedPath.value === "string" && savedPath.value) csvPath = savedPath.value;
    if (state.csvLog) await setCsv(true, true);
    renderSettingsUI();
    await refreshAutostart();
  }

  async function resetEverything() {
    const base = H.defaultSettings();
    const keepStart = state.startWithWindows;
    const wasCsv = state.csvLog;
    Object.keys(base).forEach(function (key) { state[key] = key === "show" || key === "hotkey" ? Object.assign({}, base[key]) : (key === "profiles" ? base.profiles.map(function (p) { return Object.assign({}, p); }) : base[key]); });
    state.startWithWindows = keepStart;
    activeProfileId = null;
    activeGame = null;
    autoBaseLook = null;
    csvPath = "";
    persist();
    if (TAURI) {
      if (wasCsv) await call("set_csv_log", { enabled: false });
      invokeValue("set_hotkey", { vk: state.hotkey.vk, ctrl: state.hotkey.ctrl, alt: state.hotkey.alt, shift: state.hotkey.shift });
      invokeValue("set_click_through", { enabled: true });
      invokeValue("set_game_switch", { enabled: true });
      invokeValue("set_fps_wanted", { enabled: true });
    }
    appliedLang = null;
    applyLanguage(true);
    switchTab("dashboard", true);
    refreshLook();
    renderProfiles();
    restartPolling();
    showToast(t("toast.resetAll"), "ok");
  }

  async function finishHotkeyCapture(candidate) {
    hotkeyCapture = false;
    renderSettingsUI();
    if (TAURI) {
      const result = await call("set_hotkey", { vk: candidate.vk, ctrl: candidate.ctrl, alt: candidate.alt, shift: candidate.shift });
      if (!result.ok) {
        showToast(typeof result.error === "string" ? result.error : t("toast.hotkeyError"), "error");
        return;
      }
    }
    state.hotkey = candidate;
    persist();
    renderSettingsUI();
    showToast(t("toast.hotkeySet", { label: candidate.label }), "ok");
  }

  function stopHotkeyCapture() {
    if (!hotkeyCapture) return;
    hotkeyCapture = false;
    renderSettingsUI();
  }

  function keyToVk(event) {
    const key = event.key;
    if (/^F([1-9]|1[0-9]|2[0-4])$/.test(key)) return 0x70 + (Number(key.slice(1)) - 1);
    if (/^[a-z0-9]$/i.test(key)) return key.toUpperCase().charCodeAt(0);
    const map = {
      "Backspace": 8, "Tab": 9, "Enter": 13, "Escape": 27, " ": 32,
      "PageUp": 33, "PageDown": 34, "End": 35, "Home": 36,
      "ArrowLeft": 37, "ArrowUp": 38, "ArrowRight": 39, "ArrowDown": 40,
      "Insert": 45, "Delete": 46, "-": 189, "=": 187, "[": 219, "]": 221,
      "\\": 220, ";": 186, "'": 222, ",": 188, ".": 190, "/": 191, "`": 192
    };
    return map.hasOwnProperty(key) ? map[key] : null;
  }

  function hotkeyLabel(event) {
    const parts = [];
    if (event.ctrlKey) parts.push("Ctrl");
    if (event.altKey) parts.push("Alt");
    if (event.shiftKey) parts.push("Shift");
    let key = event.key === " " ? "Space" : event.key;
    if (key.length === 1) key = key.toUpperCase();
    parts.push(key);
    return parts.join(" + ");
  }

  /* -------------------------- guide and dialogs -------------------------- */

  function guideFocusable() {
    const card = $("guideCard");
    if (!card) return [];
    return Array.prototype.slice.call(card.querySelectorAll("button, [href], input, select, [tabindex]:not([tabindex='-1'])"))
      .filter(function (node) { return !node.disabled && node.offsetParent !== null; });
  }

  function openGuide() {
    if (IS_OVERLAY) return;
    const backdrop = $("guideBackdrop");
    if (!backdrop) return;
    lastFocusedBeforeGuide = document.activeElement;
    guideOpen = true;
    backdrop.hidden = false;
    const close = $("guideCloseButton");
    if (close) close.focus();
  }

  function closeGuide() {
    const backdrop = $("guideBackdrop");
    if (!backdrop) return;
    guideOpen = false;
    backdrop.hidden = true;
    if (!state.onboarded) {
      state.onboarded = true;
      persist();
    }
    if (lastFocusedBeforeGuide && typeof lastFocusedBeforeGuide.focus === "function") {
      lastFocusedBeforeGuide.focus();
    }
    lastFocusedBeforeGuide = null;
  }

  async function showStripFromGuide() {
    closeGuide();
    if (TAURI) {
      await invokeValue("toggle_overlay");
      showToast(t("toast.stripShown"), "ok");
    } else {
      switchTab("overlay", false);
      showToast(t("toast.stripDemo"));
    }
  }

  /* ------------------------- updates and diagnostics ---------------------- */

  function renderUpdateState() {
    if (IS_OVERLAY) return;
    const note = $("updateNote");
    const badge = $("updateBadge");
    const link = $("updateLink");
    const button = $("checkUpdateButton");
    if (button) button.disabled = updateBusy;
    if (badge) {
      const newer = !!(updateInfo && updateInfo.newer);
      badge.hidden = !newer;
      badge.title = newer ? t("update.badge", { version: updateInfo.latest }) : "";
      const tab = $("tabSystem");
      if (tab) tab.setAttribute("aria-label", newer ? t("update.badge", { version: updateInfo.latest }) : t("tab.system"));
    }
    if (note) {
      let text;
      if (updateBusy) text = t("update.checking");
      else if (!updateInfo) text = t("update.idle");
      else if (updateInfo.newer) text = t("update.available", { version: updateInfo.latest });
      else if (updateInfo.latest) text = t("update.upToDate", { version: APP_VERSION });
      else text = t("update.error");
      setText(note, text);
      note.dataset.tone = updateInfo && updateInfo.newer ? "update" : "";
    }
    if (link && updateInfo) {
      link.hidden = false;
      link.href = updateInfo.url || RELEASES_URL;
    }
  }

  async function checkForUpdates() {
    if (updateBusy) return;
    updateBusy = true;
    renderUpdateState();
    try {
      if (typeof fetch !== "function") throw new Error("no fetch");
      const controller = typeof AbortController === "function" ? new AbortController() : null;
      const timer = controller ? setTimeout(function () { controller.abort(); }, 12000) : null;
      let data = null;
      try {
        const response = await fetch("https://api.github.com/repos/Styxiasy/AMD-Liquid-HUD/releases/latest", {
          headers: { Accept: "application/vnd.github+json" },
          cache: "no-store",
          signal: controller ? controller.signal : undefined
        });
        if (response && response.ok) data = await response.json();
      } finally {
        if (timer) clearTimeout(timer);
      }
      updateInfo = H.updateFromRelease(APP_VERSION, data);
    } catch (error) {
      updateInfo = { latest: "", url: RELEASES_URL, newer: false, checked: false };
    } finally {
      updateBusy = false;
      renderUpdateState();
    }
  }

  function platformText() {
    const ua = (typeof navigator !== "undefined" && navigator.userAgent) || "";
    if (/Windows NT 10\.0/.test(ua)) return "Windows 10/11 (Windows NT 10.0)";
    if (/Windows NT 6\.3/.test(ua)) return "Windows 8.1";
    if (/Windows NT 6\.1/.test(ua)) return "Windows 7";
    if (/Windows/.test(ua)) return "Windows";
    if (/Mac OS X|Macintosh/.test(ua)) return "macOS";
    if (/Linux/.test(ua)) return "Linux";
    return "Unknown";
  }

  function copyText(text) {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
      return navigator.clipboard.writeText(text).then(function () { return true; }, function () { return legacyCopy(text); });
    }
    return Promise.resolve(legacyCopy(text));
  }

  function legacyCopy(text) {
    try {
      const area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.opacity = "0";
      document.body.appendChild(area);
      area.select();
      const ok = document.execCommand("copy");
      area.remove();
      return ok;
    } catch (error) {
      return false;
    }
  }

  async function copyDiagnostics() {
    if (IS_OVERLAY) return;
    let native = "";
    if (TAURI) native = await invokeValue("diagnostics_info");
    const text = H.buildDiagnostics({
      appVersion: APP_VERSION,
      platform: platformText(),
      language: state.lang,
      source: stats.source,
      gpu: stats.gpu_name,
      cpu: stats.cpu_name,
      settings: { scale: state.scale, opacity: state.opacity, pollInterval: state.pollInterval, profileCount: state.profiles.length }
    }) + (native ? "\n" + native : "");
    const ok = await copyText(text);
    showToast(ok ? t("toast.diagnosticsCopied") : t("toast.diagnosticsError"), ok ? "ok" : "error");
  }

  function exportSettingsFile() {
    if (IS_OVERLAY) return;
    try {
      const blob = new Blob([H.exportSettings(state)], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = "liquid-hud-settings.json";
      document.body.appendChild(link);
      link.click();
      link.remove();
      setTimeout(function () { URL.revokeObjectURL(url); }, 1500);
      showToast(t("toast.exported"), "ok");
    } catch (error) {
      showToast(t("toast.importError"), "error");
    }
  }

  async function applyImportedSettings(text) {
    const result = H.importSettings(text);
    if (!result.ok) {
      showToast(t("toast.importError"), "error");
      return;
    }
    const imported = result.settings;
    const keepStart = state.startWithWindows;
    Object.keys(imported).forEach(function (key) {
      if (key === "show" || key === "hotkey") state[key] = Object.assign({}, imported[key]);
      else if (key === "profiles") state[key] = imported.profiles.map(function (p) { return Object.assign({}, p); });
      else state[key] = imported[key];
    });
    state.startWithWindows = keepStart;
    state.onboarded = true;
    activeProfileId = null;
    activeGame = null;
    autoBaseLook = null;
    appliedLang = null;
    applyLanguage(true);
    persist();
    switchTab(state.tab, true);
    renderProfiles();
    refreshLook();
    restartPolling();
    if (TAURI) {
      await invokeValue("set_hotkey", { vk: state.hotkey.vk, ctrl: state.hotkey.ctrl, alt: state.hotkey.alt, shift: state.hotkey.shift });
      await invokeValue("set_click_through", { enabled: state.clickThrough });
      await invokeValue("set_game_switch", { enabled: state.autoOverlay });
      await invokeValue("set_fps_wanted", { enabled: state.show.fps === true });
      if (state.csvLog) setCsv(true, true); else setCsv(false, true);
    }
    showToast(t("toast.imported"), "ok");
  }

  function changeLanguage(lang) {
    if (!I18N || !H.LANGUAGES.includes(lang) || lang === state.lang) return;
    state.lang = lang;
    persist();
    applyLanguage(true);
    renderSettingsUI();
    renderDashboard();
    renderProfiles();
    renderAgo();
    showToast(t("toast.languageChanged"), "ok");
  }

  function onKeyDown(event) {
    if (guideOpen) {
      if (event.key === "Escape") {
        event.preventDefault();
        closeGuide();
        return;
      }
      if (event.key === "Tab") {
        const items = guideFocusable();
        if (items.length) {
          const first = items[0];
          const last = items[items.length - 1];
          if (event.shiftKey && document.activeElement === first) {
            event.preventDefault();
            last.focus();
          } else if (!event.shiftKey && document.activeElement === last) {
            event.preventDefault();
            first.focus();
          }
        }
      }
      return;
    }
    if (hotkeyCapture) {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") {
        stopHotkeyCapture();
        showToast(t("toast.hotkeyCancel"));
        return;
      }
      if (event.key === "Control" || event.key === "Shift" || event.key === "Alt" || event.key === "Meta") return;
      const vk = keyToVk(event);
      if (vk === null) {
        showToast(t("toast.hotkeyUnsupported"), "error");
        return;
      }
      const isFunctionKey = /^F([1-9]|1[0-9]|2[0-4])$/.test(event.key);
      if (!event.ctrlKey && !event.altKey && !event.shiftKey && !isFunctionKey) {
        showToast(t("toast.hotkeyModifier"), "error");
        return;
      }
      finishHotkeyCapture({
        code: event.code || event.key, label: hotkeyLabel(event), vk: vk,
        ctrl: event.ctrlKey, alt: event.altKey, shift: event.shiftKey
      });
      return;
    }
    if (IS_OVERLAY) return;
    const target = event.target;
    if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.tagName === "SELECT" || target.isContentEditable)) return;
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    if (event.key === "F10") { event.preventDefault(); toggleClickThroughByKey(); }
    else if (event.key === "F11") { event.preventDefault(); cycleCorner(); }
    else if (event.key === "F12") { event.preventDefault(); cycleSkin(); }
  }

  /* ------------------------------- polling ------------------------------- */

  function pushPollHistory(sample) {
    pushHistory(sample);
  }

  function schedulePoll(delay) {
    clearTimeout(pollTimer);
    if (stopped) return;
    pollTimer = setTimeout(poll, delay === undefined ? state.pollInterval : delay);
  }

  function restartPolling() {
    schedulePoll(0);
  }

  async function poll() {
    if (polling || stopped) return;
    polling = true;
    try {
      if (IS_OVERLAY && TAURI) {
        const visible = await invokeValue("overlay_visible");
        if (visible === false) return;
      }
      if (!IS_OVERLAY && TAURI && document.hidden && !state.csvLog) return;

      let next;
      if (!TAURI) {
        next = H.makeDemoStats(demoStep++);
      } else {
        const result = await call("get_hardware_stats");
        if (result.ok && result.value && typeof result.value === "object") {
          next = H.normalizeStats(result.value);
          backendFailures = 0;
        } else {
          backendFailures += 1;
          next = H.emptyStats();
          if (backendFailures === 1 && !IS_OVERLAY) {
            showToast(t("toast.telemetryUnavailable"), "error");
          }
        }
      }

      stats = next;
      lastSampleAt = Date.now();
      heatNow = computeHeatNow();
      pushPollHistory(stats);
      refreshLook();
      if (!IS_OVERLAY) renderAgo();
    } finally {
      polling = false;
      if (!stopped) schedulePoll(state.pollInterval);
    }
  }

  /* ------------------------------ navigation ----------------------------- */

  function switchTab(tab, initial) {
    if (IS_OVERLAY || !H.TABS.includes(tab)) return;
    if (tab === activeTab && !initial) return;
    activeTab = tab;
    state.tab = tab;
    clearTimeout(viewLeaveTimer);
    viewLeaveTimer = null;
    const leaveMs = initial ? 0 : motionMs("--dur-fast", 150);
    const views = document.querySelectorAll(".view");
    let hasLeaving = false;
    for (let i = 0; i < views.length; i++) {
      const view = views[i];
      const wasActive = view.classList.contains("is-active");
      const next = view.dataset.view === tab;
      view.classList.remove("is-leaving");
      if (next) {
        view.classList.add("is-active");
      } else {
        view.classList.remove("is-active");
        if (wasActive && leaveMs > 0) {
          view.classList.add("is-leaving");
          hasLeaving = true;
        }
      }
    }
    if (hasLeaving) {
      viewLeaveTimer = setTimeout(function () {
        viewLeaveTimer = null;
        const leaving = document.querySelectorAll(".view.is-leaving");
        for (let i = 0; i < leaving.length; i++) leaving[i].classList.remove("is-leaving");
      }, leaveMs + 20);
    }
    const tabs = document.querySelectorAll(".tab");
    for (let i = 0; i < tabs.length; i++) {
      const active = tabs[i].dataset.tab === tab;
      tabs[i].classList.toggle("is-active", active);
      tabs[i].setAttribute("aria-selected", active ? "true" : "false");
      tabs[i].setAttribute("tabindex", active ? "0" : "-1");
    }
    if (!initial) persist();
    if (tab === "profiles") renderProfiles();
    if (!initial) {
      requestAnimationFrame(function () {
        updatePreviewScales();
      });
    }
  }

  /* ------------------------------- binding ------------------------------- */

  function fitBrowserPreview() {
    if (TAURI || IS_OVERLAY) return;
    const scale = Math.min(1, (window.innerWidth - 16) / 1140, (window.innerHeight - 16) / 720);
    document.documentElement.style.setProperty("--fit-scale", Math.max(0.45, scale).toFixed(4));
  }

  function bindEvents() {
    document.querySelectorAll(".tab").forEach(function (button) {
      button.addEventListener("click", function () { switchTab(button.dataset.tab, false); });
    });
    const tablist = document.querySelector(".tabs");
    if (tablist) {
      tablist.addEventListener("keydown", function (event) {
        const tabs = Array.prototype.slice.call(tablist.querySelectorAll(".tab"));
        const index = tabs.indexOf(document.activeElement);
        if (index === -1) return;
        const rtl = document.documentElement.dir === "rtl";
        let next = index;
        if (event.key === "ArrowRight") next = rtl ? (index - 1 + tabs.length) % tabs.length : (index + 1) % tabs.length;
        else if (event.key === "ArrowLeft") next = rtl ? (index + 1) % tabs.length : (index - 1 + tabs.length) % tabs.length;
        else if (event.key === "ArrowDown") next = (index + 1) % tabs.length;
        else if (event.key === "ArrowUp") next = (index - 1 + tabs.length) % tabs.length;
        else if (event.key === "Home") next = 0;
        else if (event.key === "End") next = tabs.length - 1;
        else return;
        event.preventDefault();
        const target = tabs[next];
        target.focus();
        switchTab(target.dataset.tab, false);
      });
    }

    $("minimizeButton").addEventListener("click", function () {
      if (TAURI) invokeValue("minimize_overlay");
      else showToast(t("toast.windowDesktop"));
    });
    $("closeButton").addEventListener("click", function () {
      if (TAURI) invokeValue("close_overlay");
      else showToast(t("toast.windowDesktop"));
    });
    $("openStudioButton").addEventListener("click", function () { switchTab("overlay", false); });

    const guideBackdrop = $("guideBackdrop");
    if (guideBackdrop) {
      guideBackdrop.addEventListener("mousedown", function (event) {
        if (event.target === guideBackdrop) closeGuide();
      });
    }
    if ($("guideCloseButton")) $("guideCloseButton").addEventListener("click", closeGuide);
    if ($("guideTestButton")) $("guideTestButton").addEventListener("click", showStripFromGuide);
    if ($("showGuideButton")) $("showGuideButton").addEventListener("click", openGuide);

    if ($("checkUpdateButton")) $("checkUpdateButton").addEventListener("click", checkForUpdates);
    if ($("updateLink")) $("updateLink").addEventListener("click", function (event) {
      if (!TAURI) return;
      event.preventDefault();
      invokeValue("open_url", { url: this.href });
    });
    if ($("languageSelect")) $("languageSelect").addEventListener("change", function (event) { changeLanguage(event.target.value); });
    if ($("copyDiagnosticsButton")) $("copyDiagnosticsButton").addEventListener("click", copyDiagnostics);
    if ($("exportButton")) $("exportButton").addEventListener("click", exportSettingsFile);
    if ($("importButton") && $("importFile")) {
      $("importButton").addEventListener("click", function () { $("importFile").click(); });
      $("importFile").addEventListener("change", function (event) {
        const file = event.target.files && event.target.files[0];
        event.target.value = "";
        if (!file) return;
        file.text().then(applyImportedSettings).catch(function () { showToast(t("toast.importError"), "error"); });
      });
    }

    $("presetControl").addEventListener("click", function (event) {
      const button = event.target.closest("[data-preset]");
      if (button) setPreset(button.dataset.preset);
    });
    $("quickPresets").addEventListener("click", function (event) {
      const button = event.target.closest("[data-preset]");
      if (button) setPreset(button.dataset.preset);
    });
    $("cornerControl").addEventListener("click", function (event) {
      const button = event.target.closest("[data-corner]");
      if (!button) return;
      state.corner = button.dataset.corner;
      changeLook();
    });
    $("skinControl").addEventListener("click", function (event) {
      const button = event.target.closest("[data-skin]");
      if (!button) return;
      state.skin = button.dataset.skin;
      changeLook();
    });
    $("paletteControl").addEventListener("click", function (event) {
      const button = event.target.closest("[data-palette]");
      if (!button) return;
      const palette = H.PALETTES.find(function (p) { return p.id === button.dataset.palette; });
      if (!palette) return;
      state.accent = palette.accent;
      state.second = palette.second;
      state.autoTheme = false;
      changeLook();
    });
    $("chartControl").addEventListener("click", function (event) {
      const button = event.target.closest("[data-chart]");
      if (!button) return;
      state.chart = button.dataset.chart;
      changeLook();
    });
    $("metricToggles").addEventListener("change", function (event) {
      const input = event.target.closest("input[data-metric]");
      if (input) setMetric(input.dataset.metric, input.checked);
    });

    $("accentPicker").addEventListener("input", function (event) {
      if (!H.isHex(event.target.value)) return;
      state.accent = event.target.value;
      state.autoTheme = false;
      changeLook();
    });
    $("secondPicker").addEventListener("input", function (event) {
      if (!H.isHex(event.target.value)) return;
      state.second = event.target.value;
      state.autoTheme = false;
      changeLook();
    });
    $("scaleRange").addEventListener("input", function (event) {
      state.scale = H.clampScale(Number(event.target.value), H.SCALE_DEFAULT);
      changeLook();
    });
    $("opacityRange").addEventListener("input", function (event) {
      state.opacity = H.clamp(Math.round(Number(event.target.value)), H.OPACITY_MIN, H.OPACITY_MAX);
      changeLook();
    });
    $("blurToggle").addEventListener("change", function (event) {
      state.blur = event.target.checked;
      changeLook();
    });
    $("reactiveToggle").addEventListener("change", function (event) {
      state.reactive = event.target.checked;
      changeLook();
    });
    $("resetLookButton").addEventListener("click", resetLook);

    $("autoProfiles").addEventListener("change", function (event) {
      state.autoProfiles = event.target.checked;
      persist();
      showToast(state.autoProfiles ? t("toast.profilesAutoOn") : t("toast.profilesAutoOff"));
    });
    $("clearActiveGame").addEventListener("click", function () { clearActiveGame(false, false); });
    $("profilesGrid").addEventListener("click", function (event) {
      const apply = event.target.closest("[data-apply]");
      if (apply) { applyProfile(apply.dataset.apply, false); return; }
      const remove = event.target.closest("[data-delete]");
      if (remove) {
        const id = remove.dataset.delete;
        const card = remove.closest(".profile-card");
        const wait = motionMs("--dur-fast", 150);
        if (card && wait > 0 && !card.classList.contains("is-leaving")) {
          card.classList.add("is-leaving");
          setTimeout(function () { deleteProfile(id); }, wait + 20);
        } else {
          deleteProfile(id);
        }
      }
    });
    $("profileForm").addEventListener("submit", function (event) {
      event.preventDefault();
      const nameInput = $("profileName");
      const exeInput = $("profileExe");
      const exe = exeInput.value.trim().toLowerCase();
      const name = nameInput.value.trim() || exe.replace(/\.exe$/i, "");
      if (!/^[a-z0-9][a-z0-9._ -]{0,63}\.exe$/i.test(exe)) {
        showToast(t("toast.exeFormat"), "error");
        exeInput.focus();
        return;
      }
      if (state.profiles.some(function (p) { return p.exe === exe; })) {
        showToast(t("toast.exeExists", { exe: exe }), "error");
        exeInput.focus();
        return;
      }
      if (state.profiles.length >= 30) {
        showToast(t("toast.profilesFull"), "error");
        return;
      }
      let id = "p" + Date.now().toString(36);
      while (findProfile(id)) id += "x";
      state.profiles.unshift({
        id: id, name: name.slice(0, 40), exe: exe, tag: "Custom",
        accent: state.accent, second: state.second, skin: state.skin,
        preset: state.preset === "custom" ? "essential" : state.preset,
        corner: state.corner, chart: state.chart
      });
      persist();
      renderProfiles();
      event.target.reset();
      showToast(t("toast.profileSaved", { name: name }), "ok");
    });

    $("pollControl").addEventListener("click", function (event) {
      const button = event.target.closest("[data-poll]");
      if (button) setPoll(Number(button.dataset.poll));
    });
    $("csvToggle").addEventListener("change", function (event) { setCsv(event.target.checked, false); });
    $("clickThrough").addEventListener("change", function (event) { setClickThrough(event.target.checked); });
    $("autoOverlay").addEventListener("change", function (event) { setAutoOverlay(event.target.checked); });
    $("autostartToggle").addEventListener("change", function (event) { setAutostart(event.target.checked); });
    $("reduceMotion").addEventListener("change", function (event) {
      state.reduceMotion = event.target.checked;
      persist();
      renderSettingsUI();
      showToast(state.reduceMotion ? t("toast.motionReduced") : t("toast.motionRestored"));
    });

    $("hotkeyButton").addEventListener("click", function () {
      if (hotkeyCapture) { stopHotkeyCapture(); return; }
      hotkeyCapture = true;
      renderSettingsUI();
      showToast(t("toast.hotkeyPrompt"));
    });

    $("resetButton").addEventListener("click", function () {
      const button = $("resetButton");
      if (!resetArmed) {
        resetArmed = true;
        button.classList.add("is-armed");
        button.textContent = t("system.resetConfirm");
        clearTimeout(resetTimer);
        resetTimer = setTimeout(function () {
          resetArmed = false;
          button.classList.remove("is-armed");
          button.textContent = t("system.reset");
        }, 5000);
        return;
      }
      resetArmed = false;
      clearTimeout(resetTimer);
      button.classList.remove("is-armed");
      button.textContent = t("system.reset");
      resetEverything();
    });

    window.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("visibilitychange", function () {
      if (!IS_OVERLAY && !document.hidden) schedulePoll(10);
    });
    window.addEventListener("resize", schedulePreviewScale, { passive: true });
    window.addEventListener("resize", fitBrowserPreview, { passive: true });
  }

  function bindTauriEvents() {
    if (!TAURI || !LISTEN) return;
    if (!IS_OVERLAY) {
      LISTEN("click-through-off", function () {
        state.clickThrough = false;
        persist();
        renderSettingsUI();
        showToast(t("toast.cursorRecovered"), "ok");
      }).catch(function () {});
      LISTEN("game-activity", function (event) { onGameActivity(event.payload); }).catch(function () {});
      return;
    }
    LISTEN("settings-changed", function (event) {
      try {
        const parsed = JSON.parse(event.payload);
        const incoming = H.sanitizeSettings(parsed);
        state.hot = H.isHex(parsed && parsed.hot) ? parsed.hot : "";
        LOOK_KEYS.forEach(function (key) {
          state[key] = key === "show" ? Object.assign({}, incoming.show) : incoming[key];
        });
        refreshLook();
      } catch (error) {
        console.warn("Liquid HUD: ignored invalid overlay settings.", error);
      }
    }).catch(function () {});
  }

  /* -------------------------------- boot --------------------------------- */

  function startPreviewObservers() {
    if (IS_OVERLAY) return;
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(schedulePreviewScale).catch(function () {});
    }
    if (typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(schedulePreviewScale);
      const canvas = $("gameCanvas");
      if (canvas) observer.observe(canvas);
      const mini = document.querySelector(".mini-canvas");
      if (mini) observer.observe(mini);
    }
  }

  function bootSettings() {
    buildTiles();
    buildControls();
    miniMount = mountStrip($("miniStripSlot"), 4);
    canvasMount = mountStrip($("canvasStripSlot"), 0);
    if (!TAURI) prefillDemoHistory();

    fitBrowserPreview();
    bindEvents();
    bindTauriEvents();
    applyRootSecond();
    applyLanguage(true);
    switchTab(activeTab, true);
    renderProfiles();
    refreshLook();
    startPreviewObservers();
    setInterval(renderAgo, 1000);
    restartPolling();
    if (TAURI) {
      syncBackendOnBoot();
      setTimeout(sendOverlayNow, 30);
    }
    if (!state.onboarded) {
      setTimeout(openGuide, 250);
    }
  }

  function bootOverlay() {
    const root = $("stripRoot");
    if (root) root.hidden = false;
    overlayMount = mountStrip(root, 0);
    if (!TAURI) prefillDemoHistory();
    bindTauriEvents();
    refreshLook();
    if (typeof ResizeObserver !== "undefined") {
      const root = $("stripRoot");
      if (root) new ResizeObserver(requestOverlayFit).observe(root);
    }
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(requestOverlayFit).catch(function () {});
    }
    restartPolling();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", function () {
      if (IS_OVERLAY) bootOverlay(); else bootSettings();
    });
  } else if (IS_OVERLAY) {
    bootOverlay();
  } else {
    bootSettings();
  }
})();
