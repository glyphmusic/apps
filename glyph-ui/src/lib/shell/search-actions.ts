import { deviceIcon, isGlyphApp, kindLabel, selectDevice, thisName, type DeviceX } from "../connect";
import { tokenize } from "../fuzzy";
import { t, tf } from "../i18n.svelte";
import { copy, jam, jamAvailable, start, type JamPage } from "../jam.svelte";
import { app } from "../state.svelte";
import { onWeb } from "../web";

export type SearchAction = {
  kind: "action";
  id: string;
  label: string;
  sub: string;
  icon: string;
  run: () => void;
};

function showJam(page: JamPage = "main") {
  jam.page = page;
  app.jamOpen = true;
}

function showDevices() {
  app.jamOpen = false;
  app.showQueue = false;
  app.showDevices = true;
}

async function connect(d: DeviceX) {
  showDevices();
  try {
    await selectDevice(d);
  } catch (e) {
    app.toastProblem(e instanceof Error ? e.message : String(e));
  }
}

export function searchActions(query: string): SearchAction[] {
  const terms = tokenize(query);
  if (!terms.length || query.length < 2) return [];
  const rows: SearchAction[] = [];
  function add(label: string, sub: string, icon: string, run: () => void, keywords = "", id = label) {
    const words = tokenize(label + " " + sub + " " + keywords);
    if (terms.every(term => words.some(word => word.startsWith(term)))) {
      rows.push({ kind: "action", id, label, sub, icon, run });
    }
  }

  const title = t("jam.title");
  if (jam.state && !onWeb()) {
    add(title, t("ctx.open"), "users", () => showJam());
    add(t("jam.invite"), title, "user-round", () => showJam("invite"), t("share.title") + " QR Code invite share");
    add(t("jam.copy_link"), title, "link-2", () => { showJam("invite"); void copy(true); }, "copy link");
    add(t("jam.copy"), title, "copy", () => { showJam("invite"); void copy(false); }, "copy code");
    if (jam.state.host && terms.some(term => term.startsWith("jam"))) {
      add(t("jam.settings"), title, "settings", () => showJam("settings"), "settings");
    }
  } else if (jamAvailable()) {
    if (jam.waiting || jam.busy) {
      add(title, t(jam.waiting ? "jam.waiting" : "jam.working"), "users", () => showJam());
    } else {
      add(t("jam.start"), title, "users", () => { showJam(); void start(); }, "start");
      add(t("jam.join"), title, "users", () => showJam(), t("jam.code.placeholder") + " join");
    }
  }

  const devices: DeviceX[] = app.devices;
  if (devices.some(d => d.active && d.kind !== "this")) {
    const local: DeviceX = { id: "this", name: thisName(), kind: "this", active: false };
    add(tf("connect.connect_to", { name: local.name }), t("connect.devices"), deviceIcon(local),
      () => void connect(local), "connect local", local.id);
  }
  for (const d of devices) {
    if (d.kind === "this" || d.active || d.offline || d.busy || d.connecting || d.unreachable) continue;
    if (!isGlyphApp(d) && (onWeb() || app.config?.devices.discovery === false)) continue;
    add(tf("connect.connect_to", { name: d.name }), kindLabel(d), deviceIcon(d),
      () => void connect(d), "connect " + t("connect.devices"), d.id);
  }
  add(t("connect.devices"), t("connect.title"), "speaker", showDevices, "connect devices");
  return rows.slice(0, 5);
}
