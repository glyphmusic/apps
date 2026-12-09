// Records the feature guide clips from the real app (demo web UI), in English.
// record.mjs = desktop (16:9), mrecord.mjs = phone (9:16).
// 1. Start the UI dev server on port 5199 (launch config "glyph-ui-5199").
// 2. npm i playwright-core (outside the repo is fine) and `npx playwright install chromium`.
// 3. node record.mjs|mrecord.mjs wrong lyrics loop taste modes plugins jam  -> raw/ or rawm/ frames
// 4. bash encode.sh   -> glyph-ui/src/lib/pages/guide/clips/*.webm
import { chromium } from "playwright-core";
import path from "node:path";
import fs from "node:fs";

// Set CHROME to a Chromium binary, or let Playwright find its own.
const exe = process.env.CHROME || undefined;
const URL = "http://localhost:5199/";
const KEYS = ["glyph.ui_style_notice.v1", "glyph.guide.home_v1", "glyph.np_guide_v1", "glyph.guide.mobile_v1", "glyph.guide.mobile_np_v1"];
const W = 390, H = 694;

// A visible mouse pointer (Playwright videos have none) with a soft click mark.
// A visible finger mark (screen recordings show no touches).
const CURSOR = () => {
  addEventListener("DOMContentLoaded", () => {
    const d = document.createElement("div");
    Object.assign(d.style, { position: "fixed", left: "0", top: "0", width: "34px", height: "34px", margin: "-17px 0 0 -17px", borderRadius: "10px", background: "rgba(255,255,255,.38)", border: "2px solid rgba(255,255,255,.85)", boxShadow: "0 2px 10px rgba(0,0,0,.4)", zIndex: "2147483647", pointerEvents: "none", opacity: "0", transform: "scale(.7)", transition: "opacity .18s, transform .18s" });
    document.documentElement.append(d);
    const at = (e) => { d.style.left = e.clientX + "px"; d.style.top = e.clientY + "px"; };
    addEventListener("pointerdown", (e) => { at(e); d.style.opacity = "1"; d.style.transform = "scale(1)"; }, true);
    addEventListener("pointermove", at, true);
    addEventListener("pointerup", () => { d.style.opacity = "0"; d.style.transform = "scale(.7)"; }, true);
  });
};

let mx = W / 2, my = H / 2;
async function moveTo(page, x, y, ms = 600) {
  const steps = Math.max(8, Math.round(ms / 16));
  const sx = mx, sy = my;
  for (let i = 1; i <= steps; i++) {
    const k = i / steps, e = k < .5 ? 2 * k * k : 1 - Math.pow(-2 * k + 2, 2) / 2;
    await page.mouse.move(sx + (x - sx) * e, sy + (y - sy) * e);
    await page.waitForTimeout(ms / steps);
  }
  mx = x; my = y;
}
async function center(loc) {
  const b = await loc.boundingBox();
  if (!b) throw new Error("no box");
  return [b.x + b.width / 2, b.y + b.height / 2];
}
async function go(page, loc, opts = {}) { const [x, y] = await center(loc); await moveTo(page, x, y, opts.ms ?? 650); }
async function click(page, loc, opts = {}) { await go(page, loc, opts); await page.waitForTimeout(120); await page.mouse.click(mx, my, { button: opts.button ?? "left" }); }

async function tap(page, loc, wait = 250) {
  const [x, y] = await center(loc);
  await page.mouse.move(x, y); await page.mouse.down(); await page.waitForTimeout(110); await page.mouse.up();
  mx = x; my = y; await page.waitForTimeout(wait);
}
async function hold(page, x, y, ms = 750) {
  await page.mouse.move(x, y); await page.mouse.down(); await page.waitForTimeout(ms); await page.mouse.up(); mx = x; my = y;
}
const playing = async (page) => { await page.locator("[data-part=mini-bar] button.play").first().click().catch(() => {}); await page.waitForTimeout(400); };
const np = async (page) => {
  const b = await page.locator("[data-part=mini-bar]").first().boundingBox();
  await page.mouse.click(130, b.y + b.height / 2); await page.waitForTimeout(1800);
};
const pause = (page, ms) => page.waitForTimeout(ms);
async function openLyrics(page, wait) {
  const line = page.locator("button.line").first();
  if (await line.isVisible().catch(() => false)) return tap(page, line, wait);
  await page.mouse.move(195, 400); await page.mouse.wheel(0, 450); await pause(page, 700);
  await tap(page, page.locator(".card.ly").first(), wait);
}

const CLIPS = {
  async wrong(page, mark) {
    await page.getByText("Liked Songs").first().click(); await pause(page, 1800);
    mark(); await pause(page, 600);
    const b = await page.getByText("Borderline").first().boundingBox();
    await hold(page, b.x + 30, b.y + 8, 750); await pause(page, 700);
    await page.mouse.move(195, 560); await page.mouse.wheel(0, 400); await pause(page, 600);
    await tap(page, page.getByText("More", { exact: true }).last(), 700);
    await tap(page, page.getByText("Not the right one?").last(), 1500);
    await tap(page, page.getByText("Borderline (Official Audio)").last(), 900);
    await tap(page, page.getByText("Use this version").last(), 1400);
  },
  async lyrics(page, mark) {
    await playing(page); await np(page);
    mark(); await pause(page, 700);
    await openLyrics(page, 1400);
    await tap(page, page.locator("button[aria-label='Source']").first(), 1000);
    const minus = page.getByText(/^[+−-]\d+\.\ds$/).last().locator("xpath=preceding-sibling::*[1]");
    await tap(page, minus, 500); await tap(page, minus, 500); await tap(page, minus, 1600);
  },
  async loop(page, mark) {
    await playing(page); await np(page);
    mark(); await pause(page, 700);
    const b = await page.locator(".seek-bar").first().boundingBox();
    await hold(page, b.x + b.width * 0.12, b.y + b.height / 2, 800); await pause(page, 900);
    await hold(page, b.x + b.width * 0.55, b.y + b.height / 2, 800); await pause(page, 2600);
  },
  async taste(page, mark) {
    await page.getByText("Your taste").first().click(); await pause(page, 3500);
    mark(); await pause(page, 500);
    await page.getByRole("button", { name: "Start", exact: true }).first().scrollIntoViewIfNeeded(); await pause(page, 500);
    await tap(page, page.getByRole("button", { name: "Start", exact: true }).first(), 300);
    await page.getByRole("button", { name: "Good", exact: true }).waitFor(); await pause(page, 600);
    await page.mouse.move(195, 300); await page.mouse.wheel(0, 260); await pause(page, 800);
    await tap(page, page.getByRole("button", { name: "Good", exact: true }), 1500);
    await tap(page, page.getByRole("button", { name: "Not for me", exact: true }), 1500);
  },
  async modes(page, mark) {
    await playing(page); await np(page);
    mark(); await pause(page, 700);
    await openLyrics(page, 2000);
    await tap(page, page.locator(".lv .hd button").first(), 900);
    await tap(page, page.locator("button[aria-label='ellipsis-vertical']").first(), 700);
    await page.mouse.move(195, 560); await page.mouse.wheel(0, 400); await pause(page, 500);
    await tap(page, page.getByText("More", { exact: true }).last(), 700);
    await tap(page, page.getByText("Watch video").last(), 2800);
  },
  async plugins(page, mark) {
    await page.evaluate(() => { location.hash = "#settings/plugins/browse"; }); await pause(page, 4500);
    mark(); await pause(page, 700);
    const row = page.getByText("Sunset Palette", { exact: true }).first().locator("xpath=ancestor::*[.//button][1]");
    await tap(page, row.locator("button").last(), 1500);
    await tap(page, page.getByRole("button", { name: /Install anyway/ }).first(), 2800);
  },
  async jam(page, mark) {
    await playing(page); await np(page);
    mark(); await pause(page, 700);
    await tap(page, page.getByText("This browser").first(), 1300);
    await tap(page, page.getByText("Living room TV").last(), 2400);
  },
};

async function record(name) {
  const browser = await chromium.launch({ executablePath: exe, args: ["--autoplay-policy=no-user-gesture-required"] });
  const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 2, isMobile: true, hasTouch: true, locale: "en-US" });
  await ctx.addInitScript((keys) => { for (const k of keys) localStorage.setItem(k, "1"); }, KEYS);
  await ctx.addInitScript(CURSOR);
  const page = await ctx.newPage();
  await page.goto(URL);
  await page.waitForTimeout(3500);
  // Frames straight from the compositor (CDP screencast), each with its time.
  const dir = `rawm/${name}`;
  fs.rmSync(dir, { recursive: true, force: true }); fs.mkdirSync(dir, { recursive: true });
  const cdp = await ctx.newCDPSession(page);
  const frames = [];
  let on = false;
  cdp.on("Page.screencastFrame", async (f) => {
    cdp.send("Page.screencastFrameAck", { sessionId: f.sessionId }).catch(() => {});
    if (!on) return;
    const file = `${dir}/${String(frames.length).padStart(5, "0")}.jpg`;
    fs.writeFileSync(file, Buffer.from(f.data, "base64"));
    frames.push({ file, t: f.metadata.timestamp });
  });
  await cdp.send("Page.startScreencast", { format: "jpeg", quality: 92, everyNthFrame: 1, maxWidth: W * 2, maxHeight: H * 2 });
  try { await CLIPS[name](page, () => { on = true; }); }
  catch (e) { await page.screenshot({ path: `fail-${name}.png` }); throw e; }
  await page.waitForTimeout(100);
  const tEnd = Date.now() / 1000;
  await cdp.send("Page.stopScreencast").catch(() => {});
  await ctx.close(); await browser.close();
  // ffmpeg concat list with real frame durations.
  let list = "";
  frames.forEach((f, i) => {
    const next = frames[i + 1]?.t ?? Math.max(f.t + 0.04, tEnd);
    list += `file '${path.basename(f.file)}'
duration ${Math.max(0.001, next - f.t).toFixed(4)}
`;
  });
  if (frames.length) list += `file '${path.basename(frames[frames.length - 1].file)}'
`;
  fs.writeFileSync(`${dir}/list.txt`, list);
  console.log(name, frames.length, "frames");
}

for (const n of process.argv.slice(2)) await record(n);
