import { untrack } from "svelte";
import { backend } from "./api/backend";
import type { Track, ProviderId } from "./api/types";
import { acousticScore, analyse, type Frame, type AcousticProfile } from "./acoustics";
import { webFrames } from "./api/web-sound";

type Recording = AcousticProfile & { source: ProviderId; id: string };
const key = (t: Pick<Track, "source" | "id">) => t.source + ":" + t.id;
let storage = "";
let revision = 0;
let profiles = $state.raw(new Map<string, Recording>());
export const sound = $state({ enabled: false, collecting: false });

export function soundProfile(t: Track | null) { return t ? profiles.get(key(t)) : undefined; }
export function audioSimilarity(a: Track, b: Track) {
  const x = soundProfile(a), y = soundProfile(b);
  return x && y ? acousticScore(x.vector, y.vector) : undefined;
}

function publish(rows: Recording[], reset: boolean) {
  if (backend().kind === "tauri") {
    void backend().call("sound_profiles", { reset, rows: rows.map((r) => [r.source, r.id, r.vector]) }).catch(() => {});
  }
}

export function loadSound(scope: string, enabled: boolean) {
  revision++;
  storage = "glyph.acoustic.v1." + scope;
  sound.enabled = enabled;
  let rows: Recording[] = [];
  if (enabled) {
    try {
      const data = JSON.parse(localStorage.getItem(storage) ?? "[]") as Recording[];
      rows = data.slice(-1200).filter((r) => r.id && r.vector.length === 20 && r.vector.every(Number.isFinite));
    } catch { /* private browsing or incompatible cache */ }
  }
  profiles = new Map(rows.map((r) => [key(r), r]));
  publish(rows, true);
}

export function clearSound() {
  revision++;
  profiles = new Map();
  publish([], true);
  try { localStorage.removeItem(storage); } catch { /* session only */ }
}

// Only collect while playing an unanalysed recording. Stop after one short
// window, including on unsupported embeds and inaccessible web audio.
export function listenForSound(track: Track) {
  if (!track.id || backend().kind === "demo" || untrack(() => soundProfile(track))) return;
  const { source, id } = track;
  const started = revision;
  let frames: Frame[] = [];
  let done = false;
  const start = performance.now();
  function add(frame: Frame) {
    const gap = frame[0] - (frames.at(-1)?.[0] ?? frame[0]);
    if (gap < 0 || gap > 500) frames = [];
    if (!frames.length || gap > 0) frames.push(frame);
  }
  const web = backend().kind === "web";
  const disconnect = web ? webFrames(add) : undefined;
  let timer: ReturnType<typeof setTimeout>;
  function stop() {
    if (done) return;
    done = true;
    clearTimeout(timer);
    disconnect?.();
    sound.collecting = false;
  }
  async function collect() {
    try {
      if (started !== revision) return stop();
      if (!web) {
        const batch = await backend().call<Frame[]>("sound_frames", { source, id });
        if (done || started !== revision) return stop();
        batch?.forEach(add);
      }
      const elapsed = performance.now() - start;
      if (elapsed < 25000 && (!frames.length || frames.at(-1)![0] - frames[0][0] < 16000)) {
        timer = setTimeout(collect, 2200);
        return;
      }
      const result = analyse(frames);
      if (result) {
        const record = { source, id, ...result };
        const next = new Map(profiles);
        next.set(key(record), record);
        const trim = next.size > 1200;
        if (trim) next.delete(next.keys().next().value!);
        profiles = next;
        const rows = [...next.values()];
        publish(trim ? rows : [record], trim);
        try { localStorage.setItem(storage, JSON.stringify(rows)); } catch { /* cache is optional */ }
      }
    } catch { /* old native backend */ }
    stop();
  }
  sound.collecting = true;
  void collect();
  return stop;
}
