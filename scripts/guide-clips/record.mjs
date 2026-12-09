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
const W = 900, H = 506;

// A visible mouse pointer (Playwright videos have none) with a soft click mark.
const CURSOR = () => {
  addEventListener("DOMContentLoaded", () => {
    const c = document.createElement("div");
    c.innerHTML = `<svg width="22" height="22" viewBox="0 0 24 24"><path d="M4 2l15 12-6.5 1 3.6 7-2.6 1.3-3.6-7L4 21z" fill="#fff" stroke="#000" stroke-width="1.4" stroke-linejoin="round"/></svg>`;
    Object.assign(c.style, { position: "fixed", left: "0", top: "0", zIndex: "2147483647", pointerEvents: "none", transform: "translate(-200px,-200px)", filter: "drop-shadow(0 2px 4px rgba(0,0,0,.5))" });
    const ring = document.createElement("div");
    Object.assign(ring.style, { position: "fixed", width: "30px", height: "30px", margin: "-15px 0 0 -15px", border: "2px solid #ff5fa2", borderRadius: "6px", zIndex: "2147483646", pointerEvents: "none", opacity: "0", transition: "opacity .35s, transform .35s" });
    document.documentElement.append(ring, c);
    addEventListener("mousemove", (e) => { c.style.transform = `translate(${e.clientX - 3}px,${e.clientY - 2}px)`; }, true);
    const kb = document.createElement("div");
    Object.assign(kb.style, { position: "fixed", left: "50%", bottom: "112px", transform: "translateX(-50%)", padding: "10px 16px", borderRadius: "8px", background: "rgba(20,20,20,.92)", border: "1px solid rgba(255,255,255,.14)", color: "#fff", font: "600 20px Inter, sans-serif", zIndex: "2147483647", pointerEvents: "none", opacity: "0", transition: "opacity .25s" });
    document.documentElement.append(kb);
    let kt = 0;
    addEventListener("keydown", (e) => {
      if (!e.altKey && !e.ctrlKey) return;
      kb.textContent = [e.ctrlKey && "Ctrl", e.altKey && "Alt", e.key.length === 1 ? e.key.toUpperCase() : e.key].filter(Boolean).join(" + ");
      kb.style.opacity = "1"; clearTimeout(kt); kt = setTimeout(() => { kb.style.opacity = "0"; }, 1100);
    }, true);
    addEventListener("mousedown", (e) => {
      ring.style.transition = "none"; ring.style.left = e.clientX + "px"; ring.style.top = e.clientY + "px";
      ring.style.opacity = "1"; ring.style.transform = "scale(.6)";
      requestAnimationFrame(() => requestAnimationFrame(() => { ring.style.transition = "opacity .45s, transform .45s"; ring.style.opacity = "0"; ring.style.transform = "scale(1.3)"; }));
    }, true);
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

const playing = async (page) => { await page.locator("[data-part=player-bar] button.play").first().click().catch(() => {}); };
const np = async (page) => { await page.getByRole("button", { name: "Now playing" }).click(); await page.waitForTimeout(1800); };
const key = async (page, combo) => { await page.keyboard.press(combo); await page.waitForTimeout(250); };

const CLIPS = {
  async wrong(page, mark) {
    await page.getByText("Liked Songs").first().click(); await page.waitForTimeout(1500);
    await page.mouse.move(600, 300); await page.mouse.wheel(0, 200); await page.waitForTimeout(900);
    mark();
    await page.waitForTimeout(400);
    await click(page, page.getByText("Borderline").first(), { button: "right", ms: 800 });
    await page.waitForTimeout(500);
    await go(page, page.getByText("More", { exact: true }));
    await page.waitForTimeout(450);
    await click(page, page.getByText("Not the right one?"));
    await page.waitForTimeout(1300);
    await click(page, page.getByText("Borderline (Official Audio)"));
    await page.waitForTimeout(900);
    await click(page, page.getByText("Use this version"));
    await page.waitForTimeout(1200);
  },
  async lyrics(page, mark) {
    await playing(page); await np(page);
    await page.getByRole("button", { name: "Lyrics", exact: true }).click(); await page.waitForTimeout(1200);
    mark();
    await page.waitForTimeout(700);
    const minus = page.getByText(/^[+−-]\d+\.\ds$/).first().locator("xpath=preceding-sibling::button[1]");
    await click(page, minus, { ms: 900 });
    await page.waitForTimeout(500);
    await page.mouse.click(mx, my); await page.waitForTimeout(500);
    await page.mouse.click(mx, my); await page.waitForTimeout(1800);
  },
  async modes(page, mark) {
    await playing(page); await np(page);
    mark();
    await page.waitForTimeout(800);
    await click(page, page.getByRole("button", { name: "Lyrics", exact: true }));
    await page.waitForTimeout(1600);
    await click(page, page.getByRole("button", { name: "Video", exact: true }).first());
    await page.waitForTimeout(2200);
    await click(page, page.getByRole("button", { name: /^Song/ }).first());
    await page.waitForTimeout(1500);
  },
  async loop(page, mark) {
    await playing(page);
    mark();
    await page.waitForTimeout(900);
    await key(page, "Alt+1");
    await page.waitForTimeout(700);
    const seek = page.locator(".seek").first();
    const b = await seek.boundingBox();
    await moveTo(page, b.x + b.width * 0.42, b.y + b.height / 2, 800);
    await page.mouse.click(mx, my);
    await page.waitForTimeout(500);
    await key(page, "Alt+2");
    await page.waitForTimeout(3200);
  },
  async taste(page, mark) {
    await page.getByText("Your taste").first().click(); await page.waitForTimeout(3500);
    await page.mouse.move(600, 300); await page.mouse.wheel(0, 190); await page.waitForTimeout(900);
    mark();
    await page.waitForTimeout(500);
    await click(page, page.getByRole("button", { name: "Start", exact: true }).first(), { ms: 800 });
    await page.getByRole("button", { name: "Good", exact: true }).waitFor();
    await page.waitForTimeout(1300);
    await click(page, page.getByRole("button", { name: "Good", exact: true }), { ms: 800 });
    await page.waitForTimeout(1500);
    await click(page, page.getByRole("button", { name: "Not for me", exact: true }), { ms: 700 });
    await page.waitForTimeout(1500);
  },
  async plugins(page, mark) {
    await page.evaluate(() => { location.hash = "#settings/plugins/browse"; }); await page.waitForTimeout(4500);
    mark();
    await page.waitForTimeout(700);
    const row = page.getByText("Sunset Palette", { exact: true }).first().locator("xpath=ancestor::*[.//button][1]");
    await click(page, row.locator("button").last(), { ms: 1000 });
    await page.waitForTimeout(1600);
    await click(page, page.getByRole("button", { name: /Install anyway/ }).first(), { ms: 900 });
    await page.waitForTimeout(3000);
  },
  async jam(page, mark) {
    await playing(page);
    mark();
    await page.waitForTimeout(500);
    await click(page, page.locator("button[aria-label='Connect to a device']").first(), { ms: 900 });
    await page.waitForTimeout(1200);
    await click(page, page.getByText("Living room TV"));
    await page.waitForTimeout(2200);
  },
};

async function record(name) {
  const browser = await chromium.launch({ executablePath: exe, args: ["--autoplay-policy=no-user-gesture-required"] });
  const ctx = await browser.newContext({ viewport: { width: W, height: H }, deviceScaleFactor: 1.25, locale: "en-US" });
  await ctx.addInitScript((keys) => { for (const k of keys) localStorage.setItem(k, "1"); }, KEYS);
  await ctx.addInitScript(CURSOR);
  const page = await ctx.newPage();
  await page.goto(URL);
  await page.waitForTimeout(3500);
  mx = W / 2; my = H / 2; await page.mouse.move(mx, my);
  // Frames straight from the compositor (CDP screencast), each with its time.
  const dir = `raw/${name}`;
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
  await cdp.send("Page.startScreencast", { format: "jpeg", quality: 92, everyNthFrame: 1, maxWidth: Math.round(W * 1.25), maxHeight: Math.round(H * 1.25) });
  await CLIPS[name](page, () => { on = true; });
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
