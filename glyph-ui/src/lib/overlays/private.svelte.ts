// app/private.rs for the UI: private listening. For a while, or for the
// next song (a search and the song picked from it), nothing counts: no
// statistics, no taste, no "recently played", no search history. Only on
// this device and not saved: a restart forgets it. `app.privateListen` is
// what the menus show; the backend (`set_private`) does the real work and
// says through the `private` event when "next song" is over.
import { app } from "../state.svelte";
import { backend } from "../api/backend";
import { t, tf } from "../i18n.svelte";
import { sleepCountdown, sleepLabel } from "./sleep.svelte";

/** Lengths offered in the menu, in minutes. */
export const PRIVATE_MINUTES = [30, 60, 180];

let timer = 0;

/** The time ran out or the private song is over. */
export function privateFinished() {
  clearTimeout(timer);
  if (!app.privateListen) return;
  app.privateListen = null;
  app.toastInfo(t("private.toast.done"));
}

/** Caption for the menus: "Private for 42:10 more", "Private: next song". */
export function privateStatusText(): string {
  const p = app.privateListen;
  void app.secondClock;
  return p?.nextSong ? t("private.status.song") : p?.indefinite ? t("private.status.always") : p?.until ? tf("private.status.left", { time: sleepCountdown(p.until - Date.now()) }) : t("private.title");
}

/** `mins` minutes, "song" (the next song) or null (off). `quiet`: no toast
 *  (the search pill shows the change itself, and a toast would cover it). */
export function setPrivate(s: number | "song" | "always" | null, quiet = false) {
  clearTimeout(timer);
  if (s === null) {
    app.privateListen = null;
    if (!quiet) app.toastInfo(t("private.toast.off"));
  } else if (s === "song") {
    app.privateListen = { until: null, mins: null, nextSong: true };
    if (!quiet) app.toastInfo(t("private.toast.song"));
  } else if (s === "always") {
    app.privateListen = { until: null, mins: null, nextSong: false, indefinite: true };
    if (!quiet) app.toastInfo(t("private.toast.always"));
  } else {
    app.privateListen = { until: Date.now() + s * 60_000, mins: s, nextSong: false };
    app.toastInfo(tf("private.toast.set", { time: sleepLabel(s) }));
    timer = window.setTimeout(privateFinished, s * 60_000);
    app.pulseClock();
  }
  backend().call("set_private", { mins: typeof s === "number" ? s : null, next_song: s === "song", indefinite: s === "always" });
}
