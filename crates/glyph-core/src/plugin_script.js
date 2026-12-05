// The `glyph` object of JavaScript plugins (see src/plugin_script.rs and
// glyph-docs/plugins/scripts.md). Runs before the plugin's script. Every
// function here sends the same requests as a WebAssembly plugin.
(() => {
  "use strict";
  const call = (fn, args) => {
    const r = JSON.parse(__glyph_call(JSON.stringify({ fn: String(fn), args: args === undefined || args === null ? {} : args })));
    if (r && Object.prototype.hasOwnProperty.call(r, "error")) throw new Error(fn + ": " + r.error);
    return r ? r.ok : null;
  };

  // Short forms: glyph.ui.toast("Hi") is glyph.call("ui.toast", { text: "Hi" }).
  const FIRST = {
    "app.text": "key", "ui.toast": "text", "ui.search": "query", "ui.open_artist": "name", "ui.open_url": "url",
    "ui.copy": "text", "ui.status": "text", "ui.slot": "id", "ui.navigate": "to", "ui.get": "id", "ui.set": "id", "ui.update": "id", "ui.page": "rows",
    "storage.get": "key", "storage.set": "key", "storage.delete": "key",
    "timer.clear": "id", "net.fetch": "url",
    "player.seek": "seconds", "player.volume": "volume", "player.shuffle": "on", "player.repeat": "mode",
    "player.play_song": "query", "player.play_artist": "name", "player.skip": "rules",
    "queue.add": "query", "queue.remove": "index", "queue.play_next": "ref", "player.radio": "ref",
    "search": "query", "library.playlist": "id", "library.play_playlist": "id", "library.create_playlist": "name",
    "library.delete_playlist": "id", "library.dedupe_playlist": "id", "library.sort_playlist": "id",
    "library.like": "ref", "library.unlike": "ref", "library.download": "ref",
    "stats.get": "range", "settings.get": "section", "settings.set": "section",
    "songs.info": "ref", "songs.mark": "ref", "songs.rules": "rules",
  };
  const SECOND = { "ui.slot": "html", "storage.set": "value", "settings.set": "value", "ui.set": "value", "ui.toast": "error", "search": "limit", "library.sort_playlist": "by", "songs.mark": "deco" };
  const plain = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
  const args = (fn, a, b) => {
    if (a === undefined) return {};
    if (plain(a) && b === undefined && !(fn in FIRST && FIRST[fn] === "rules")) return a;
    const out = {};
    // A list of songs: glyph.songs.mark([ref1, ref2], deco), glyph.library.download([ref1, ref2]).
    const many = Array.isArray(a) && (fn.startsWith("songs.") || fn === "library.download" || fn === "queue.play_next");
    out[many ? "refs" : FIRST[fn] || "value"] = a;
    if (b !== undefined) {
      if (SECOND[fn]) out[SECOND[fn]] = b;
      else if (plain(b)) Object.assign(out, b);
    }
    return out;
  };
  const ns = (name) => new Proxy({}, {
    get: (_, k) => typeof k === "string" ? (a, b) => call(name + "." + k, args(name + "." + k, a, b)) : undefined,
  });

  const text = (a) => a.map((x) => {
    if (typeof x === "string") return x;
    if (x instanceof Error) return x.stack ? x.message + "\n" + x.stack : x.message;
    try { return JSON.stringify(x); } catch (_) { return String(x); }
  }).join(" ");

  const handlers = {};
  const on = (type, f) => {
    if (typeof f !== "function") throw new TypeError("glyph.on needs a function");
    (handlers[type] = handlers[type] || []).push(f);
    return glyph;
  };
  const byId = (type) => (id, f) => on(type, (e) => { if (e.id === id) return f(e); });

  // Timers by function: glyph.after / glyph.every, also setTimeout / setInterval.
  let timerN = 0;
  const timers = {};
  const timer = (ms, f, repeat) => {
    if (typeof f !== "function") throw new TypeError("a timer needs a function");
    const id = "js-" + (++timerN);
    timers[id] = { f, repeat };
    call("timer.set", { id, ms: Math.max(50, Math.round(Number(ms) || 0)), repeat });
    return id;
  };
  const cancel = (id) => {
    if (id === undefined || id === null || !timers[id]) return;
    delete timers[id];
    call("timer.clear", { id: String(id) });
  };

  const glyph = {
    call, on,
    onAction: byId("action"),
    onMenu: byId("menu"),
    onCommand: byId("command"),
    onSetting: byId("setting"),
    onPage: (f) => on("page", f),
    // A press in one of the plugin's slots: glyph.onSlot("save", (e) => e.action ...).
    onSlot: byId("slot"),
    slot: (id, html) => call("ui.slot", { id: String(id), html: html === undefined || html === null ? null : String(html) }),
    onSongs: (f) => on("songs_shown", f),
    after: (ms, f) => timer(ms, f, false),
    every: (ms, f) => timer(ms, f, true),
    cancel,
    toast: (t, error) => call("ui.toast", { text: String(t), error: !!error }),
    search: (query, limit) => call("search", args("search", query, limit)),
    fetch: (url, opts) => call("net.fetch", Object.assign({ url: String(url) }, plain(opts) ? opts : {})),
    text: (key) => call("app.text", { key }),
    log: (...a) => __glyph_log(1, text(a)),
    app: ns("app"), ui: ns("ui"), storage: ns("storage"), timer: ns("timer"), net: ns("net"),
    player: ns("player"), queue: ns("queue"), library: ns("library"), lyrics: ns("lyrics"),
    stats: ns("stats"), settings: ns("settings"), audio: ns("audio"),
    songs: ns("songs"),
  };

  Object.defineProperty(globalThis, "glyph", { value: Object.freeze(glyph), enumerable: true });
  globalThis.console = Object.freeze({
    debug: (...a) => __glyph_log(0, text(a)),
    log: (...a) => __glyph_log(1, text(a)),
    info: (...a) => __glyph_log(1, text(a)),
    warn: (...a) => __glyph_log(2, text(a)),
    error: (...a) => __glyph_log(3, text(a)),
  });
  globalThis.setTimeout = (f, ms) => timer(ms, f, false);
  globalThis.setInterval = (f, ms) => timer(ms, f, true);
  globalThis.clearTimeout = cancel;
  globalThis.clearInterval = cancel;

  // Glyph calls this with each event (JSON). Errors count as a failed event.
  Object.defineProperty(globalThis, "__glyph_event", {
    value: (json) => {
      const e = JSON.parse(json);
      if (e.type === "timer" && timers[e.id]) {
        const t = timers[e.id];
        if (!t.repeat) delete timers[e.id];
        return t.f(e);
      }
      const list = (handlers[e.type] || []).concat(handlers["*"] || []);
      let failed = null;
      for (const f of list) {
        try {
          const r = f(e);
          if (r && typeof r.then === "function") r.then(null, (err) => __glyph_log(3, text([e.type + ":", err])));
        } catch (err) { failed = failed || err; }
      }
      if (failed) throw failed;
    },
  });
})();
