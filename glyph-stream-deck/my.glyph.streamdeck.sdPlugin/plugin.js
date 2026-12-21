// Glyph for Stream Deck. Talks to Glyph on this computer through the small
// local server Glyph opens while Settings > Integrations > Stream Deck is on
// (glyph-apps: crates/glyph-app/src/deck.rs). No dependencies.
"use strict";
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const PREFIX = "my.glyph.streamdeck.";
const ON = "#FFFFFF";
const ACCENT = "#FF5FD2";
const DIM = "#5A5A5A";

// ---------------------------------------------------------------- Glyph

function connectionFile() {
  const base = process.platform === "darwin" ? path.join(os.homedir(), "Library", "Application Support") : process.env.APPDATA || "";
  // A test build keeps its own folder; the normal app comes first.
  return ["glyph", "glyph-test"].map((d) => path.join(base, d, "stream-deck.json"));
}

let link = null;

async function post(conn, body) {
  const r = await fetch(`http://127.0.0.1:${conn.port}/deck`, {
    method: "POST",
    headers: { authorization: `Bearer ${conn.token}`, "content-type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(8000),
  });
  if (!r.ok) throw new Error(`Glyph answered ${r.status}`);
  return r.json();
}

/** Runs one command in Glyph. Throws when Glyph is not there or says no. */
async function glyph(cmd, args = {}) {
  const body = { ...args, cmd };
  let answer = null;
  if (link) {
    try {
      answer = await post(link, body);
    } catch (e) {
      link = null;
      // A slow answer may still have done its job: never send it twice.
      if (e.name === "TimeoutError") throw e;
    }
  }
  // Glyph picks a new port and token on every start.
  for (const file of answer ? [] : connectionFile()) {
    try {
      const conn = JSON.parse(fs.readFileSync(file, "utf8"));
      answer = await post(conn, body);
      link = conn;
      break;
    } catch (e) {
      if (e.name === "TimeoutError") throw e;
    }
  }
  if (!answer) throw new Error("Glyph is not running or Stream Deck is off in its settings");
  if (!answer.ok) throw new Error(answer.error);
  return answer.result;
}

// -------------------------------------------------------------- pictures

const icons = {};
function icon(name) {
  icons[name] ??= fs
    .readFileSync(path.join(__dirname, "icons", `${name}.svg`), "utf8")
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(/^[\s\S]*?<svg[^>]*>|<\/svg>\s*$/g, "");
  return icons[name];
}

const xml = (s) => String(s).replace(/[<>&"']/g, (c) => `&#${c.charCodeAt(0)};`);
const cut = (s, n) => ([...s].length > n ? `${[...s].slice(0, n - 1).join("").trimEnd()}…` : s);

/** One key: icon, optional small text below, optional cover behind. */
function key({ name, color = ON, label = "", cover = null, bar = null }) {
  const size = cover ? 60 : 68;
  const y = label ? 26 : (144 - size) / 2;
  const parts = [`<rect width="144" height="144" fill="#000000"/>`];
  if (cover) parts.push(`<image width="144" height="144" preserveAspectRatio="xMidYMid slice" xlink:href="${cover}"/>`);
  if (cover && name) parts.push(`<rect width="144" height="144" fill="#000000" fill-opacity="0.55"/>`);
  if (name) {
    parts.push(
      `<g transform="translate(${(144 - size) / 2} ${y}) scale(${size / 24})" color="${color}" fill="none" stroke="${color}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">${icon(name).replaceAll("currentColor", color)}</g>`,
    );
  }
  if (label) parts.push(`<text x="72" y="122" text-anchor="middle" font-family="Inter, Segoe UI, Helvetica, sans-serif" font-size="20" font-weight="600" fill="${color === DIM ? DIM : ON}">${xml(label)}</text>`);
  if (bar !== null) {
    parts.push(`<rect x="0" y="138" width="144" height="6" fill="#000000" fill-opacity="0.5"/><rect x="0" y="138" width="${(144 * Math.min(1, Math.max(0, bar))).toFixed(1)}" height="6" fill="${ACCENT}"/>`);
  }
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="144" height="144" viewBox="0 0 144 144">${parts.join("")}</svg>`;
  return `data:image/svg+xml;base64,${Buffer.from(svg).toString("base64")}`;
}

const arg = (name) => process.argv[process.argv.indexOf(name) + 1];
const STANDARD = JSON.parse(arg("-info")).application?.language === "de" ? "Standard" : "Default";

// The newest cover as a data URL.
const covers = new Map();
const MAX_COVER = 4 * 1024 * 1024;

async function loadCover(url) {
  if (!url) return;
  if (covers.has(url)) return;
  covers.set(url, null);
  try {
    let bytes;
    if (/^https?:/.test(url)) {
      const r = await fetch(url, { signal: AbortSignal.timeout(10000) });
      if (!r.ok || Number(r.headers.get("content-length") || 0) > MAX_COVER) return;
      bytes = Buffer.from(await r.arrayBuffer());
    } else if (path.isAbsolute(url)) {
      bytes = await fs.promises.readFile(url);
    } else return;
    const type = bytes[0] === 0xff ? "jpeg" : bytes[0] === 0x89 ? "png" : bytes.toString("latin1", 8, 12) === "WEBP" ? "webp" : null;
    if (!type || bytes.length > MAX_COVER) return;
    covers.set(url, `data:image/${type};base64,${bytes.toString("base64")}`);
    render();
  } catch {
    // Without a cover the key shows the music note.
  }
}

const coverData = (url) => url ? covers.get(url) : null;

// ---------------------------------------------------------------- state

/** context -> { action, settings, image, held } of every visible key. */
const keys = new Map();
let state = null;
let outputs = null;

const KIND_ICON = { bluetooth: "bluetooth", wired: "headphones", usb: "headphones", hdmi: "tv" };
const kindOf = (name) => outputs?.outputs.find((o) => o.name === name)?.kind;
// "Headphones (2- Arctis Nova)" -> "Arctis Nova", "Desk screen (NVIDIA ...)" -> "Desk screen"
const GENERIC = /^(speakers?|headphones?|headset|earphones?|lautsprecher|kopfh\u00f6rer)\b/i;
function shortOutput(name) {
  const [, first, device] = /^(.*?)\s*\((?:\d+- ?)?(.+)\)\s*$/.exec(name) ?? [null, name, name];
  return cut(GENERIC.test(first) || !first ? device : first, 12);
}

function picture({ action, settings }) {
  const s = state;
  const c = s ? ON : DIM;
  switch (action) {
    case "song": {
      if (!s?.song) return { name: "music-2", color: DIM };
      const songCover = coverData(s.song.cover);
      const bar = settings.progress !== false && s.duration ? s.position / s.duration : null;
      if (!songCover) return { name: s.status === "playing" ? "music-2" : "play", bar, label: cut(s.song.title, 12) };
      return { cover: songCover, name: s.status === "playing" || s.status === "loading" ? null : "play", bar };
    }
    case "play": {
      const songCover = coverData(s?.song?.cover);
      return { cover: songCover, name: s?.status === "playing" || s?.status === "loading" ? "pause" : "play", color: c };
    }
    case "next":
      return { name: "skip-forward", color: c };
    case "previous":
      return { name: "skip-back", color: c };
    case "like":
      return { name: s?.liked ? "heart-fill" : "heart", color: !s?.song ? DIM : s.liked ? ACCENT : ON };
    case "volume-up":
      return { name: "plus", color: c, label: s ? `${s.volume} %` : "" };
    case "volume-down":
      return { name: "minus", color: c, label: s ? `${s.volume} %` : "" };
    case "mute":
      return { name: s?.muted ? "volume-x" : "volume-2", color: s?.muted ? ACCENT : c };
    case "shuffle":
      return { name: "shuffle", color: s?.shuffle ? ACCENT : c };
    case "repeat":
      return { name: s?.repeat === "one" ? "repeat-1" : "repeat", color: s && s.repeat !== "off" ? ACCENT : c };
    case "output": {
      const now = outputs?.current;
      return { name: (now && KIND_ICON[kindOf(now)]) || "speaker", color: c, label: !s || !outputs ? "" : now ? shortOutput(now) : STANDARD };
    }
    case "playlist": {
      const playlistCover = settings.showCover !== false && settings.cover ? coverData(settings.cover) : null;
      return { cover: playlistCover, name: "list-music", color: c, label: settings.name ? cut(settings.name, 12) : "" };
    }
  }
  return { name: "music-2", color: DIM };
}

function render() {
  for (const [context, k] of keys) {
    const image = key(picture(k));
    if (image === k.image) continue;
    k.image = image;
    send({ event: "setImage", context, payload: { image, target: 0 } });
  }
}

function take(s) {
  state = s;
  for (const k of keys.values()) {
    if (k.action === "song" || k.action === "play") loadCover(s?.song?.cover ?? null);
    if (k.action === "playlist" && k.settings.showCover !== false && k.settings.cover) loadCover(k.settings.cover);
  }
  render();
}

// Numbers every request, so a slow old answer never replaces a newer one.
let asked = 0;
let shown = 0;
async function refresh(cmd = "state", args) {
  const n = ++asked;
  try {
    const s = await glyph(cmd, args);
    if (n > shown) {
      shown = n;
      take(s);
    }
  } catch (e) {
    if (cmd !== "state") throw e;
    if (n > shown) {
      shown = n;
      outputs = null;
      take(null);
    }
  }
}

async function loadOutputs() {
  try {
    outputs = await glyph("outputs");
    render();
  } catch {
    // Shown as "not connected" by the next refresh.
  }
}

let polling = false;
let tick = 0;
setInterval(async () => {
  if (!keys.size || polling) return;
  polling = true;
  try {
    await refresh();
    // Listing sound devices is slower, so it happens less often.
    if (state && (!outputs || tick++ % 10 === 0) && [...keys.values()].some((k) => k.action === "output")) await loadOutputs();
  } finally {
    polling = false;
  }
}, 1000);

// ----------------------------------------------------------------- keys

const DEFAULT = "@default";

/** The output the key switches to: the other one of the two picked, the
 *  single picked one, or the next of all connected ones. */
function nextOutput({ first, second }) {
  const now = outputs.current ?? DEFAULT;
  if (first && second) return now === first ? second : first;
  if (first || second) return first || second;
  const all = [DEFAULT, ...outputs.outputs.map((o) => o.name)];
  return all[(all.indexOf(now) + 1) % all.length];
}

async function press({ action, settings }) {
  switch (action) {
    case "song":
    case "play":
      return refresh("toggle_play");
    case "next":
    case "previous":
    case "like":
    case "mute":
    case "shuffle":
    case "repeat":
      return refresh(action);
    case "volume-up":
    case "volume-down": {
      const step = Math.min(50, Math.max(1, Number(settings.step) || 5));
      return refresh("volume", { by: action === "volume-up" ? step : -step });
    }
    case "output": {
      outputs = await glyph("outputs");
      const name = nextOutput(settings);
      outputs = await glyph("set_output", { name: name === DEFAULT ? null : name });
      return render();
    }
    case "playlist":
      if (!settings.id) throw new Error("no playlist picked");
      await glyph("play_playlist", { id: settings.id, shuffle: settings.shuffle === true });
      return refresh();
  }
}

async function run(context, k) {
  try {
    await press(k);
    // Skipping needs a moment until the next song is there.
    setTimeout(refresh, 300);
  } catch (e) {
    log(`${k.action}: ${e.message}`);
    send({ event: "showAlert", context });
    return false;
  }
  return true;
}

function release(k) {
  clearTimeout(k?.held);
  if (k) k.held = null;
}

function hold(context, k) {
  release(k);
  const again = async () => {
    const mine = k.held;
    if (!(await run(context, k)) || k.held !== mine) return;
    k.held = setTimeout(again, 120);
  };
  k.held = setTimeout(again, 400);
  run(context, k);
}

// ---------------------------------------------------------- Stream Deck

const deck = new WebSocket(`ws://127.0.0.1:${arg("-port")}`);
const send = (m) => deck.readyState === WebSocket.OPEN && deck.send(JSON.stringify(m));
const log = (message) => send({ event: "logMessage", payload: { message } });

/** What the settings panel of a key asks for (its lists). */
async function panel(context, action, what) {
  const answer = { what, connected: true };
  try {
    if (what === "outputs") answer.outputs = outputs = await glyph("outputs");
    if (what === "playlists") answer.playlists = (await glyph("playlists")).playlists;
  } catch {
    answer.connected = false;
  }
  send({ event: "sendToPropertyInspector", action, context, payload: answer });
}

const handlers = {
  willAppear(m, action) {
    release(keys.get(m.context));
    keys.set(m.context, { action, settings: m.payload.settings ?? {}, image: null, held: null });
    render();
    refresh();
  },
  willDisappear(m) {
    release(keys.get(m.context));
    keys.delete(m.context);
  },
  didReceiveSettings(m) {
    const k = keys.get(m.context);
    if (k) k.settings = m.payload.settings ?? {};
    render();
  },
  keyDown(m, action) {
    // Multi actions press keys that are not visible.
    const k = keys.get(m.context) ?? { action, settings: m.payload.settings ?? {} };
    if (action.startsWith("volume-") && keys.has(m.context) && !m.payload.isInMultiAction) hold(m.context, k);
    else run(m.context, k);
  },
  keyUp(m) {
    release(keys.get(m.context));
  },
  sendToPlugin(m) {
    panel(m.context, m.action, m.payload?.what);
  },
  systemDidWakeUp() {
    refresh();
  },
};

deck.addEventListener("open", () => send({ event: arg("-registerEvent"), uuid: arg("-pluginUUID") }));
deck.addEventListener("message", (e) => {
  const m = JSON.parse(e.data);
  handlers[m.event]?.(m, (m.action ?? "").replace(PREFIX, ""));
});
deck.addEventListener("close", () => process.exit(0));
