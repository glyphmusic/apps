<script lang="ts">
  // "Stats for nerds" (app.nerdStats), like YouTube's: a small window over
  // the page that shows what plays right now and where it comes from. It
  // blocks nothing and stays open across songs. Look: ControlMenu's panel
  // (#181818, no border), radius 14, 12 px rows, label white 50 %.
  // Desktop: bottom right, next to the player bar (above it, or below when the
  // bar is at the top); the title moves it. Phone: full width below the
  // header. Closes with x, Escape or the menu entry.
  // Data: `playback_stats` once a second, only while the window is visible.
  import { untrack } from "svelte";
  import { glassFly } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import IconButton from "../components/IconButton.svelte";
  import { liquid } from "../glass/glass.svelte";
  import { app } from "../state.svelte";
  import { backend } from "../api/backend";
  import { PROVIDER_NAME, type PlaybackStats } from "../api/types";
  import { t, tf } from "../i18n.svelte";
  import { fmtTime } from "../fmt";
  import { fadeEdges } from "../ui.svelte";
  import { activity } from "../window-activity.svelte";
  import { videoState } from "../pages/nowplaying/video-state.svelte";

  type Video = { w: number; h: number; dropped: number; total: number; mime: string | null };
  let stats = $state<PlaybackStats | null>(null);
  let video = $state<Video | null>(null);
  let copied = $state(false);

  const cur = $derived(app.player.current);
  const remote = $derived(app.devices.find((d) => d.active && d.kind !== "this"));

  async function read() {
    const el = app.videoMode ? document.querySelector<HTMLVideoElement>(".vmedia-host video") : null;
    const q = el?.getVideoPlaybackQuality?.();
    video = el?.videoWidth
      ? { w: el.videoWidth, h: el.videoHeight, dropped: q?.droppedVideoFrames ?? 0, total: q?.totalVideoFrames ?? 0, mime: videoState.stream?.mime ?? null }
      : null;
    try { return (await backend().call<PlaybackStats | null>("playback_stats")) ?? null; } catch { return null; }
  }
  $effect(() => {
    if (activity.hidden) return;
    void cur;
    let alive = true, timer = 0;
    const next = async () => {
      const s = await read();
      if (!alive) return;
      stats = s;
      timer = window.setTimeout(next, 1000);
    };
    untrack(() => void next());
    return () => { alive = false; clearTimeout(timer); };
  });

  // ---- values ----
  const num = (v: number, digits = 1) => v.toLocaleString(document.documentElement.lang || undefined, { maximumFractionDigits: digits });
  const khz = (hz: number) => `${num(hz / 1000)} kHz`;
  const mb = (b: number) => `${num(b / 1048576)} MB`;
  const db = (v: number) => `${v > 0 ? "+" : ""}${num(v)} dB`;
  const speakers = (n: number) => n === 1 ? t("sp.audio.channels.mono") : n === 2 ? t("sp.audio.channels.stereo") : n === 6 ? "5.1" : n === 8 ? "7.1" : String(n);
  const join = (...v: (string | null | undefined | false)[]) => v.filter(Boolean).join(" · ");
  const codecName = (c: string) => c.startsWith("pcm") ? "PCM" : c.startsWith("adpcm") ? "ADPCM" : c === "vorbis" ? "Vorbis" : c.toUpperCase();

  const rows = $derived.by(() => {
    const out: [string, string][] = [];
    const add = (key: string, v: string | null | undefined | false) => { if (v) out.push([t(`nerd.${key}`), v]); };
    if (!cur) return out;
    const s = remote ? null : stats, st = s?.stream, out_ = s?.output;
    const source = app.player.source ?? cur.source;
    add("id", `${cur.source}:${cur.id}`);
    add("source", join(PROVIDER_NAME[source] ?? source, app.player.preview && t("nerd.preview")));
    if (remote) add("device", remote.name);
    if (s?.player === "embed") add("from", tf("nerd.from.embed", { name: PROVIDER_NAME[source] ?? source }));
    else if (st) {
      add("from", join(st.delivery && t(`nerd.from.${st.delivery}`), st.host));
      add("file", st.path);
      const codec = st.codec ? codecName(st.codec) : null;
      // "FLAC · FLAC" and "MP3 · MPEG" say the same thing twice.
      add("format", join(codec, st.container !== codec && st.container !== "MPEG" && (st.container ?? st.mime)));
      add("audio", join(
        st.bitrate != null && `${Math.round(st.bitrate / 1000)} kbps`,
        st.sample_rate != null && khz(st.sample_rate),
        st.bits != null && `${st.bits} bit`,
        st.channels != null && speakers(st.channels),
      ));
      add("quality", st.quality);
      add("size", st.bytes != null && join(mb(st.bytes), st.loaded != null && tf("nerd.loaded", { n: Math.floor(Math.min(1, st.loaded / st.bytes) * 100) })));
    }
    if (video) {
      add("video", join(`${video.w} × ${video.h}`, video.mime));
      add("frames", tf("nerd.frames.value", { dropped: video.dropped, total: video.total }));
    }
    add("position", `${fmtTime(app.position)} / ${app.player.duration ? fmtTime(app.player.duration) : "-:--"}`);
    if (st) {
      add("buffer", st.buffer != null && `${num(st.buffer)} s`);
      add("stalls", st.stalls != null && String(st.stalls));
    }
    if (out_) add("output", join(out_.name, khz(out_.sample_rate), speakers(out_.channels)));
    if (st?.sample_rate && out_ && st.sample_rate !== out_.sample_rate) add("resampled", `${khz(st.sample_rate)} → ${khz(out_.sample_rate)}`);
    add("volume", `${Math.round(app.volume * 100)} %`);
    if (st) {
      add("loudness", st.lufs != null && join(`${num(st.lufs)} LUFS`, st.peak_db != null && tf("nerd.peak", { v: db(st.peak_db) })));
      add("gain", st.gain_db != null && db(st.gain_db));
    }
    add("app", `${app.version} · ${app.platform}`);
    return out;
  });

  async function copy() {
    try { await backend().call("copy_text", { text: rows.map(([k, v]) => `${k}: ${v}`).join("\n") }); } catch { return; }
    copied = true;
    setTimeout(() => (copied = false), 1600);
  }

  // ---- moving (desktop) ----
  let el: HTMLDivElement | undefined = $state();
  let pos = $state<{ x: number; y: number } | null>(null);
  function grab(e: PointerEvent) {
    if (app.compact || e.button !== 0 || !el || (e.target as HTMLElement).closest("button")) return;
    const r = el.getBoundingClientRect(), dx = e.clientX - r.left, dy = e.clientY - r.top;
    const head = e.currentTarget as HTMLElement;
    head.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      pos = {
        x: Math.max(8, Math.min(ev.clientX - dx, innerWidth - r.width - 8)),
        y: Math.max(8, Math.min(ev.clientY - dy, innerHeight - r.height - 8)),
      };
    };
    const end = () => {
      head.removeEventListener("pointermove", move);
      head.removeEventListener("pointerup", end);
      head.removeEventListener("pointercancel", end);
    };
    head.addEventListener("pointermove", move);
    head.addEventListener("pointerup", end);
    head.addEventListener("pointercancel", end);
  }
  // Resting place: lined up with the player bar's right edge. Pages without
  // the bar (Now Playing) get the window corner.
  let rest = $state<{ right: number; top?: number; bottom?: number }>({ right: 16, bottom: 16 });
  function place() {
    const bar = document.querySelector('[data-part="player-bar"]')?.getBoundingClientRect();
    if (!bar?.height) rest = { right: 16, bottom: 16 };
    else if (bar.top > innerHeight / 2) rest = { right: Math.max(8, innerWidth - bar.right), bottom: innerHeight - bar.top + 8 };
    else rest = { right: Math.max(8, innerWidth - bar.right), top: bar.bottom + 8 };
  }
  $effect.pre(() => {
    void app.view; void app.compact; void app.zen;
    place();
    // Once more after the bar slid in or out.
    const id = setTimeout(place, 400);
    return () => clearTimeout(id);
  });
  const px = (v: number | undefined) => v == null ? "auto" : `${v}px`;
  // A smaller window must never leave it out of reach.
  function keepInside() {
    place();
    if (!pos || !el) return;
    pos = { x: Math.max(8, Math.min(pos.x, innerWidth - el.offsetWidth - 8)), y: Math.max(8, Math.min(pos.y, innerHeight - el.offsetHeight - 8)) };
  }
</script>

<svelte:window onresize={keepInside} />

<div class="ns ink-light" class:compact={app.compact} bind:this={el} use:liquid={"panel"} role="region" aria-label={t("nerd.title")}
  style:left={app.compact ? undefined : px(pos?.x)} style:top={app.compact ? undefined : px(pos ? pos.y : rest.top)}
  style:right={app.compact ? undefined : pos ? "auto" : px(rest.right)} style:bottom={app.compact ? undefined : pos ? "auto" : px(rest.bottom)}
  transition:glassFly|global={{ y: app.compact ? -6 : 6, duration: 160, easing: cubicOut }}>
  <div class="hd" onpointerdown={grab} role="presentation">
    <span class="tt trunc">{t("nerd.title")}</span>
    <IconButton name={copied ? "check" : "copy"} size={14} box={app.compact ? 40 : 28} label={t(copied ? "error.copied" : "nerd.copy")} disabled={!rows.length} onclick={copy} />
    <IconButton name="x" size={14} box={app.compact ? 40 : 28} onclick={() => (app.nerdStats = false)} />
  </div>
  <div class="rows scroll" use:fadeEdges={{ top: 10, bottom: 10, minOverflow: 8 }}>
    {#each rows as [label, value] (label)}
      <span class="k">{label}</span><span class="v">{value}</span>
    {:else}
      <span class="none">{t("nerd.empty")}</span>
    {/each}
  </div>
</div>

<style>
  .ns { position: fixed; z-index: 58; width: 380px; max-width: calc(100vw - 16px); max-height: calc(100vh - var(--titlebar-h) - 120px); border-radius: 14px; background: #181818; overflow: hidden; display: flex; flex-direction: column; font-family: var(--font); }
  .ns.compact { left: 8px; right: 8px; top: calc(var(--safe-top, env(safe-area-inset-top)) + 56px); width: auto; max-height: 60vh; }
  .hd { flex: none; display: flex; align-items: center; gap: 2px; padding: 6px 6px 0 14px; cursor: grab; touch-action: none; user-select: none; }
  .hd:active { cursor: grabbing; }
  .compact .hd { cursor: default; padding: 4px 4px 0 14px; }
  .tt { flex: 1; min-width: 0; font-size: calc(13px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .rows { min-height: 0; padding: 6px 14px 14px; display: grid; grid-template-columns: minmax(84px, auto) minmax(0, 1fr); gap: 5px 14px; font-size: calc(12px * var(--k)); line-height: 1.4; overflow-y: auto; }
  .k { color: rgba(255, 255, 255, .5); }
  .v { color: rgba(255, 255, 255, .88); overflow-wrap: anywhere; font-variant-numeric: tabular-nums; user-select: text; }
  .none { grid-column: 1 / -1; color: rgba(255, 255, 255, .5); }
</style>
