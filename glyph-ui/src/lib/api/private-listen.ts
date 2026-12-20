// app/private.rs for the web backend: private listening. For a while, or for
// the next song (a search and the song picked from it), nothing is
// remembered: no statistics, no taste learning, no "recently played", no
// search history, no community charts. Only in this tab and not saved.

let until = 0;
/** "armed": set, the private song has not started yet; a key: that song. */
let once: null | "armed" | { key: string } = null;
/** The private song that just ended (late search-pick feedback). */
let last: string | null = null;
let indefinite = false;

export function setPrivate(mins: number | null, nextSong: boolean, keepOn = false) {
  until = mins && mins > 0 ? Date.now() + mins * 60_000 : 0;
    indefinite = keepOn;
  once = nextSong ? "armed" : null;
  last = null;
}

/** Private listening is on right now (searches are not saved). */
export function privateActive(): boolean {
  return indefinite || until > Date.now() || once != null;
}

/** False while this song is played privately: it must not count anywhere. */
export function privateCounts(key: string): boolean {
  if (indefinite || until > Date.now()) return false;
  return !(once && once !== "armed" && once.key === key);
}

/** Like `privateCounts`, but also false for the private song that just ended. */
export function privateCountsLate(key: string): boolean {
  return privateCounts(key) && last !== key;
}

/** A song starts playing. True when private listening just ended. */
export function privateOnStart(key: string): boolean {
  if (once === "armed") { once = { key }; return false; }
  if (once && once.key !== key) {
    last = once.key;
    once = null;
    return until <= Date.now();
  }
  return false;
}

export function privateStatus() {
  const left = Math.max(0, Math.ceil((until - Date.now()) / 1000));
  return { active: indefinite || left > 0 || once != null, remaining_s: left > 0 ? left : null, next_song: once != null, indefinite };
}
