/* Headless browser smoke test for the control center.
   Run with: npm run test:smoke
   Starts the static preview server, opens the page in Chromium and checks the
   things pure logic tests cannot see: rendering, tab switching from the
   keyboard, the first-run guide, switch roles, and the overlay-only role. */
"use strict";

const { spawn } = require("node:child_process");
const path = require("node:path");
const { chromium } = require("playwright");

const PORT = Number(process.env.SMOKE_PORT) || 3217;
const BASE = "http://127.0.0.1:" + PORT;
const root = path.resolve(__dirname, "..");

function startServer() {
  return new Promise(function (resolve, reject) {
    const child = spawn(process.execPath, [path.join(root, "scripts", "preview-server.js")], {
      env: Object.assign({}, process.env, { PORT: String(PORT) }),
      stdio: ["ignore", "pipe", "pipe"]
    });
    let settled = false;
    const timer = setTimeout(function () {
      if (!settled) { settled = true; reject(new Error("preview server did not start in time")); }
    }, 15000);
    child.stdout.on("data", function (chunk) {
      if (!settled && String(chunk).indexOf("preview:") !== -1) {
        settled = true;
        clearTimeout(timer);
        resolve(child);
      }
    });
    child.stderr.on("data", function (chunk) { process.stderr.write(String(chunk)); });
    child.on("error", function (error) {
      if (!settled) { settled = true; clearTimeout(timer); reject(error); }
    });
  });
}

function check(condition, message) {
  if (!condition) throw new Error(message);
}

(async function main() {
  let server = null;
  let browser = null;
  const failures = [];
  try {
    server = await startServer();
    browser = await chromium.launch({ headless: true });

    /* ---------- control center ---------- */
    const context = await browser.newContext({ viewport: { width: 1280, height: 820 } });
    const page = await context.newPage();
    const errors = [];
    page.on("console", function (message) { if (message.type() === "error") errors.push(message.text()); });
    page.on("pageerror", function (error) { errors.push(String(error)); });

    await page.goto(BASE + "/", { waitUntil: "domcontentloaded" });
    await page.waitForFunction(function () {
      const node = document.getElementById("heroFps");
      return node && node.textContent.trim() !== "--";
    }, null, { timeout: 8000 });
    check((await page.title()) === "AMD Liquid HUD", "unexpected page title");

    /* first-run guide opens, traps focus, closes and stays closed */
    await page.waitForSelector("#guideBackdrop:not([hidden])", { timeout: 4000 });
    const inDialog = await page.evaluate(function () {
      return document.activeElement && document.activeElement.closest("#guideCard") !== null;
    });
    check(inDialog, "first-run guide did not take focus");
    await page.keyboard.press("Tab");
    await page.keyboard.press("Tab");
    const stillInDialog = await page.evaluate(function () {
      return document.activeElement && document.activeElement.closest("#guideCard") !== null;
    });
    check(stillInDialog, "focus escaped the first-run guide");
    await page.keyboard.press("Escape");
    await page.waitForSelector("#guideBackdrop[hidden]", { state: "attached", timeout: 2000 });

    const tabs = await page.$$eval(".tab", function (nodes) { return nodes.length; });
    check(tabs === 4, "expected four tabs, got " + tabs);

    /* arrow keys move and activate tabs */
    await page.focus("#tabDashboard");
    await page.keyboard.press("ArrowRight");
    let active = await page.evaluate(function () {
      return {
        id: document.activeElement && document.activeElement.id,
        selected: document.getElementById("tabOverlay").getAttribute("aria-selected"),
        tabindex: document.getElementById("tabOverlay").getAttribute("tabindex"),
        visible: document.getElementById("viewOverlay").classList.contains("is-active"),
        dashboardHidden: !document.getElementById("viewDashboard").classList.contains("is-active")
      };
    });
    check(active.id === "tabOverlay", "ArrowRight did not focus the next tab, got " + active.id);
    check(active.selected === "true" && active.tabindex === "0", "selected tab ARIA state is wrong");
    check(active.visible && active.dashboardHidden, "ArrowRight did not switch the visible panel");

    await page.keyboard.press("End");
    active = await page.evaluate(function () {
      return { id: document.activeElement && document.activeElement.id, visible: document.getElementById("viewSystem").classList.contains("is-active") };
    });
    check(active.id === "tabSystem" && active.visible, "End did not activate the last tab");
    await page.keyboard.press("Home");
    active = await page.evaluate(function () { return document.activeElement && document.activeElement.id; });
    check(active === "tabDashboard", "Home did not return to the first tab");

    /* metric toggles are real switches with labels, sliders and colour fields are named */
    await page.click("#tabOverlay");
    const a11y = await page.evaluate(function () {
      const toggles = Array.from(document.querySelectorAll("#metricToggles input[data-metric]"));
      const switches = Array.from(document.querySelectorAll("input[role='switch']"));
      const scale = document.getElementById("scaleRange");
      const accent = document.getElementById("accentPicker");
      const second = document.getElementById("secondPicker");
      const metric = toggles.find(function (node) { return node.dataset.metric === "gpuTemp"; });
      return {
        toggles: toggles.length,
        allSwitchRole: toggles.length === 10 && toggles.every(function (node) { return node.getAttribute("role") === "switch" && node.getAttribute("aria-label"); }),
        allSwitchesLabelled: switches.every(function (node) { return node.getAttribute("aria-label") && node.hasAttribute("aria-checked"); }),
        gpuTempChecked: metric.getAttribute("aria-checked"),
        gpuTempName: metric.getAttribute("aria-label"),
        scaleLabel: scale.labels && scale.labels[0] ? scale.labels[0].textContent.trim() : "",
        scaleValueText: scale.getAttribute("aria-valuetext"),
        accentLabel: accent.getAttribute("aria-label"),
        secondLabel: second.getAttribute("aria-label")
      };
    });
    check(a11y.toggles === 10, "expected 10 metric toggles");
    check(a11y.allSwitchRole, "metric toggles lack role=switch or labels");
    check(a11y.allSwitchesLabelled, "a switch lacks aria-label or aria-checked");
    check(a11y.gpuTempChecked === "true" && a11y.gpuTempName.length > 0, "gpuTemp toggle state is wrong");
    check(a11y.scaleLabel.length > 0 && a11y.scaleValueText === "100%", "scale slider is missing its label or value text");
    check(a11y.accentLabel.length > 0 && a11y.secondLabel.length > 0, "colour fields are missing labels");

    await page.locator("#metricToggles input[data-metric='gpuTemp']").evaluate(function (node) { node.click(); });
    await page.waitForFunction(function () {
      const metric = document.querySelector("#metricToggles input[data-metric='gpuTemp']");
      return metric && metric.getAttribute("aria-checked") === "false";
    }, null, { timeout: 2000 });

    /* keyboard activation of a switch */
    await page.focus("#metricToggles input[data-metric='vram']");
    await page.keyboard.press("Space");
    const vramOn = await page.evaluate(function () {
      const metric = document.querySelector("#metricToggles input[data-metric='vram']");
      return metric.checked === true && metric.getAttribute("aria-checked") === "true";
    });
    check(vramOn, "Space did not toggle the focused metric switch");

    /* language switch translates and sets the direction, then restores */
    await page.click("#tabSystem");
    await page.selectOption("#languageSelect", "ar");
    const arabic = await page.evaluate(function () {
      return {
        dir: document.documentElement.dir,
        lang: document.documentElement.lang,
        title: document.querySelector("#viewSystem h1").textContent.trim()
      };
    });
    check(arabic.dir === "rtl" && arabic.lang === "ar", "Arabic did not set RTL and lang");
    check(arabic.title !== "System", "static text was not translated");
    await page.selectOption("#languageSelect", "en");
    const english = await page.evaluate(function () {
      return { dir: document.documentElement.dir, title: document.querySelector("#viewSystem h1").textContent.trim() };
    });
    check(english.dir === "ltr" && english.title === "System", "English did not restore the page");

    /* update check handles a release reply without touching the network here */
    await page.evaluate(function () {
      window.fetch = function () {
        return Promise.resolve({
          ok: true,
          json: function () {
            return Promise.resolve({ tag_name: "v99.0.0", html_url: "https://github.com/Styxiasy/AMD-Liquid-HUD/releases/tag/v99.0.0" });
          }
        });
      };
    });
    await page.click("#checkUpdateButton");
    await page.waitForFunction(function () {
      const badge = document.getElementById("updateBadge");
      return badge && !badge.hidden;
    }, null, { timeout: 3000 });
    const update = await page.evaluate(function () {
      return {
        note: document.getElementById("updateNote").textContent,
        link: document.getElementById("updateLink").getAttribute("href"),
        hidden: document.getElementById("updateLink").hidden
      };
    });
    check(update.note.indexOf("99.0.0") !== -1, "update note does not name the new version");
    check(!update.hidden && update.link.indexOf("releases/tag/v99.0.0") !== -1, "update link is missing");

    /* settings export and import round-trip through the UI */
    await page.selectOption("#languageSelect", "ar");
    const exported = await page.evaluate(function () {
      const blobUrls = [];
      const originalCreate = URL.createObjectURL;
      let captured = null;
      URL.createObjectURL = function (blob) {
        captured = blob;
        blobUrls.push(blob);
        return originalCreate.call(URL, blob);
      };
      document.getElementById("exportButton").click();
      URL.createObjectURL = originalCreate;
      return captured ? captured.text() : Promise.resolve("");
    });
    check(exported.indexOf("\"lang\": \"ar\"") !== -1, "exported JSON does not contain the chosen language");
    await page.setInputFiles("#importFile", {
      name: "settings.json",
      mimeType: "application/json",
      buffer: Buffer.from(JSON.stringify({ settings: { lang: "en", scale: 111, opacity: 90 } }))
    });
    await page.waitForFunction(function () {
      return document.getElementById("scaleRange").value === "111";
    }, null, { timeout: 3000 });
    const imported = await page.evaluate(function () {
      return {
        dir: document.documentElement.dir,
        scale: document.getElementById("scaleRange").value,
        opacity: document.getElementById("opacityRange").value
      };
    });
    check(imported.dir === "ltr", "imported language did not apply");
    check(imported.scale === "111" && imported.opacity === "90", "imported scale or opacity did not apply");

    check(errors.length === 0, "console errors on the control center: " + errors.join(" | "));

    /* ---------- overlay role ---------- */
    const overlayContext = await browser.newContext({ viewport: { width: 800, height: 600 } });
    const overlay = await overlayContext.newPage();
    const overlayErrors = [];
    overlay.on("console", function (message) { if (message.type() === "error") overlayErrors.push(message.text()); });
    overlay.on("pageerror", function (error) { overlayErrors.push(String(error)); });
    await overlay.goto(BASE + "/?role=overlay", { waitUntil: "domcontentloaded" });
    await overlay.waitForFunction(function () {
      const root = document.getElementById("stripRoot");
      const value = root && root.querySelector(".srow-val b");
      return value && value.textContent.trim() !== "--";
    }, null, { timeout: 8000 });
    const overlayState = await overlay.evaluate(function () {
      const root = document.getElementById("stripRoot");
      const control = document.getElementById("overlay");
      return {
        stripVisible: !root.hidden && getComputedStyle(root).display !== "none",
        controlHidden: getComputedStyle(control).display === "none",
        rows: root.querySelectorAll(".srow").length,
        guideHidden: document.getElementById("guideBackdrop").hidden
      };
    });
    check(overlayState.stripVisible, "overlay role did not show the strip");
    check(overlayState.controlHidden, "overlay role still shows the control center");
    check(overlayState.rows === 10, "overlay strip does not contain ten rows");
    check(overlayState.guideHidden, "overlay role opened the first-run guide");
    check(overlayErrors.length === 0, "console errors on the overlay role: " + overlayErrors.join(" | "));

    console.log("PASS smoke test: dashboard, keyboard tabs, switches, guide, update check, import/export, overlay role");
  } catch (error) {
    failures.push(error);
    console.error("FAIL smoke test:", error && error.message ? error.message : error);
  } finally {
    if (browser) await browser.close().catch(function () {});
    if (server) server.kill();
  }
  if (failures.length) process.exit(1);
})();
