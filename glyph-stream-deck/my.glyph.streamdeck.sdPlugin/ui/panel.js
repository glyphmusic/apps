// Shared by all settings panels: fields with `data-key` are saved as they
// change; lists come from Glyph through the plugin.
const DE = {
  "Show progress": "Fortschritt zeigen",
  "Step in %": "Schritt in %",
  "Output 1": "Ausgabe 1",
  "Output 2": "Ausgabe 2",
  "System default": "Systemstandard",
  "Not set": "Nicht gesetzt",
  "Pick two to switch between them. Without a choice, the key goes through all outputs.": "Wähle zwei, um zwischen ihnen zu wechseln. Ohne Auswahl geht die Taste alle Ausgaben durch.",
  Playlist: "Playlist",
  "Show playlist cover": "Playlist-Cover anzeigen",
  Shuffle: "Zufall",
  "Open Glyph and turn on Settings > Integrations > Stream Deck.": "Öffne Glyph und schalte Einstellungen > Integrationen > Stream Deck ein.",
};
let lang = "en";
const t = (s) => (lang === "de" && DE[s]) || s;
let socket, uuid, action;
let settings = {};
const send = (m) => socket.send(JSON.stringify(m));
const fields = () => document.querySelectorAll("[data-key]");
const lists = document.body.dataset.list;

function show() {
  for (const f of fields()) {
    const v = settings[f.dataset.key];
    if (f.type === "checkbox") f.checked = v ?? f.hasAttribute("data-on");
    else f.value = v ?? f.dataset.default ?? "";
  }
}

function save(f) {
  settings[f.dataset.key] = f.type === "checkbox" ? f.checked : f.value;
  // The key shows the playlist's name.
  if (lists === "playlists" && f.tagName === "SELECT") {
    settings.name = f.value ? f.selectedOptions[0].textContent : "";
    settings.cover = f.value ? (f.selectedOptions[0].dataset.cover || "") : "";
  }
  send({ event: "setSettings", context: uuid, payload: settings });
}

function fill(options) {
  for (const f of document.querySelectorAll("select")) {
    const saved = settings[f.dataset.key];
    // A picked device that is unplugged right now stays in the list.
    const all = !saved || options.some(([v]) => v === saved) ? options : [...options, [saved, settings.name && lists === "playlists" ? settings.name : saved]];
    f.replaceChildren(...[["", t("Not set")], ...all].map(([v, label, cover]) => { const o = new Option(label, v); if (cover) o.dataset.cover = cover; return o; }));
  }
  show();
}

function ask() {
  if (lists) send({ event: "sendToPlugin", action, context: uuid, payload: { what: lists } });
}

// Stream Deck calls this when the panel opens.
window.connectElgatoStreamDeckSocket = (port, id, register, info, actionInfo) => {
  uuid = id;
  lang = JSON.parse(info).application.language;
  ({ action } = JSON.parse(actionInfo));
  settings = JSON.parse(actionInfo).payload.settings ?? {};
  for (const e of document.querySelectorAll("[data-t]")) e.textContent = t(e.textContent);
  for (const f of fields()) f.addEventListener("change", () => save(f));
  fill([]);
  socket = new WebSocket(`ws://127.0.0.1:${port}`);
  socket.onopen = () => {
    send({ event: register, uuid });
    ask();
  };
  socket.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.event === "didReceiveSettings") {
      settings = m.payload.settings ?? {};
      show();
    }
    if (m.event !== "sendToPropertyInspector") return;
    const off = document.querySelector("#off");
    if (off) off.hidden = m.payload.connected;
    if (!m.payload.connected) setTimeout(ask, 3000);
    if (m.payload.outputs) fill([["@default", t("System default")], ...m.payload.outputs.outputs.map((o) => [o.name, o.name])]);
    if (m.payload.playlists) fill(m.payload.playlists.map((p) => [p.id, p.name, p.cover]));
  };
};
