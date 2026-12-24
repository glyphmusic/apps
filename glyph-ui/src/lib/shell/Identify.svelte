<script lang="ts">
  import ArtistLinks from "../components/ArtistLinks.svelte";
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  import { onMount, untrack } from "svelte";
  import { backend } from "../api/backend";
  import type { Track } from "../api/types";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import ToggleButton from "../components/ToggleButton.svelte";
  import { fmtTotal } from "../fmt";
  import { t, tf } from "../i18n.svelte";
  import { openNameDialog } from "../pages/lists/actions";
  import { app } from "../state.svelte";
  import { capture, stageFile } from "./identify";

  import { scale } from "svelte/transition";
  import { scrim } from "../glass/transitions";
  import { cubicOut } from "svelte/easing";
  import { dialogFocus } from "../dialog-focus";
  import { drag, sheetIn, sheetOut, shouldClose } from "../compact/cstate.svelte";
  import { eatTap, fadeEdges, fx, press } from "../ui.svelte";
  import { smoothSize } from "../motion";
  import Segmented from "../settings/Segmented.svelte";
  import Cover from "../components/Cover.svelte";
  import IconButton from "../components/IconButton.svelte";
  import PlayingBars from "../components/PlayingBars.svelte";

  let pull = $state(0);
  let remoteHits = $state(false);
  function close() { stop(); app.identifyOpen = false; }
  function outside(e: PointerEvent) {
    if (e.target === e.currentTarget) { eatTap(); close(); }
  }
  $effect(() => { if (!app.identifyOpen) stop(); });
  let picker = $state<HTMLInputElement>();
  let link = $state(untrack(() => /^https?:\/\//i.test(app.searchQuery.trim()) ? app.searchQuery.trim() : ""));
  let online = $state(false);
  let dragging = $state(false);
  let hits = $state.raw<[number, Track][]>([]);
  let message = $state("");
  let phase = $state("");
  let fraction = $state(0);
  let active = $state.raw<{ id: number; controller: AbortController } | null>(null);
  const mobile = $derived(app.platform === "android" || app.platform === "ios");
  const recording = $derived(!mobile && typeof MediaRecorder !== "undefined" && !!navigator.mediaDevices?.getUserMedia);
  // Windows records its own output, without a screen picker.
  const loopback = $derived(app.platform === "windows");
  const tracks = $derived(hits.map(([, track]) => track));

  onMount(() => {
    const off = backend().on("identify", e => {
      if (e.job !== active?.id) return;
      if ("hit" in e) hits = [...hits, e.hit];
      else {
        phase = e.phase;
        fraction = e.total ? Math.min(1, e.done / e.total) : 0;
      }
    });
    return () => { off(); stop(); };
  });

  function stop() {
    if (!active) return;
    const { id, controller } = active;
    active = null;
    controller.abort();
    void backend().call("identify_cancel", { job: id }).catch(() => {});
  }

  type Kind = "picker" | "video" | "file" | "mic" | "system";
  /** The last search, so another try (or Shazam) can use the same audio. */
  let last: { kind: Kind; file?: File; pcm?: string } | null = null;

  function again(shazam: boolean) {
    if (!last) return;
    online = shazam;
    // Silence stays silence: record again instead of sending it once more.
    void start(last.kind, last.file, message === "silent" ? undefined : last.pcm);
  }

  async function start(kind: Kind, file?: File, recorded?: string) {
    if (active) return;
    last = { kind, file, pcm: recorded };
    const id = Date.now();
    const controller = new AbortController();
    const signal = controller.signal;
    active = { id, controller };
    hits = [];
    remoteHits = online;
    message = "";
    fraction = 0;
    phase = "decode";
    const progress = (value: number) => { if (!signal.aborted) fraction = value; };
    try {
      let source: Record<string, string> = kind === "video" ? { kind, link: link.trim() } : { kind };
      if (file) {
        await stageFile(file, id, signal, progress);
        source = { kind: "file" };
      } else if (recorded) {
        source = { kind: "recording", pcm: recorded };
      } else if (kind === "mic" || (kind === "system" && !loopback)) {
        phase = "listening";
        const pcm = await capture(kind === "system", signal, progress);
        last = { kind, pcm };
        source = { kind: "recording", pcm };
      }
      signal.throwIfAborted();
      phase = kind === "system" && loopback ? "listening" : "decode";
      fraction = 0;
      const result = await backend().call<[number, Track][]>("identify", { job: id, online, source });
      if (signal.aborted) return;
      hits = result;
      if (!hits.length) message = "empty";
    } catch (e) {
      if (signal.aborted || e === "cancelled") return;
      message = ["library", "link", "network", "size", "silent"].includes(String(e)) ? String(e)
        : phase === "listening" ? "capture" : "media";
    } finally {
      if (active?.id === id) active = null;
      if (file) void backend().call("identify_cancel", { job: id }).catch(() => {});
    }
  }

  function search(track: Track) {
    close();
    app.setQuery(`${track.artist} ${track.title}`);
    app.runSearch();
  }
</script>

{#snippet content()}
  <div class="head">
    <h2>{t("identify.title")}</h2>
    <IconButton name="x" size={16} box={30} label={t("common.close")} onclick={close} />
  </div>
  <div class="body scroll" use:fadeEdges={{ top: 10, bottom: 10, minOverflow: 8 }} role="presentation"
    ondragover={e => { e.preventDefault(); dragging = !active; }}
    ondragleave={e => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) dragging = false; }}
    ondrop={e => {
      e.preventDefault();
      dragging = false;
      const file = e.dataTransfer?.files[0];
      if (file && !active) void start("file", file);
    }}>
    {#if !active && message}
      <div class="outcome" role="status">
        <strong>{t(message === "empty" ? "identify.none" : "identify.failed")}</strong>
        <p>{t(`identify.${message}`)}</p>
        <div class="choices">
          <Button onclick={() => (message = "")}>{t("common.back")}</Button>
          {#if !online && (message === "empty" || message === "library")}
            <Button kind="primary" onclick={() => again(true)}>{t("identify.try_shazam")}</Button>
          {:else}
            <Button kind="primary" onclick={() => again(online)}>{t("common.retry")}</Button>
          {/if}
        </div>
      </div>
    {:else if !active}
      <Segmented fill value={online} options={[{ value: false, label: t("identify.local") }, { value: true, label: "Shazam" }]}
        onpick={v => (online = v)} />
      <p class="hint">{t(online ? "identify.privacy" : "identify.hint")}</p>
      <form class="search" onsubmit={e => { e.preventDefault(); if (link.trim()) void start("video"); }}>
        <Icon name="link-2" size={15} color="var(--faint)" />
        <input type="url" required bind:value={link} placeholder="YouTube, TikTok, Instagram" aria-label={t("identify.url")} />
        <button class="go" use:press type="submit" disabled={!link.trim()} aria-label={t("identify.title")}><Icon name="arrow-right" size={16}/></button>
      </form>
      <input hidden type="file" accept="audio/*,video/*" bind:this={picker} onchange={() => {
        const file = picker?.files?.[0];
        if (picker) picker.value = "";
        if (file) void start("file", file);
      }} />
      <div class="sources">
        <button class="row file" class:dragging use:press onclick={() => mobile ? picker?.click() : start("picker")}>
          <Icon name="folder" size={17} color="var(--dim)" />
          <span>{t(mobile ? "migrate.file.button" : "identify.file")}</span>
          <Icon name="chevron-right" size={14} color="var(--faint)" />
        </button>
        {#if recording || loopback}
          {#if recording}<button class="row mic" use:press onclick={() => start("mic")}>
            <Icon name="mic-vocal" size={17} color="var(--dim)" /><span>{t("identify.mic")}</span>
            <span class="mono">0:12</span>
          </button>{/if}
          {#if loopback || typeof navigator.mediaDevices.getDisplayMedia === "function"}
            <button class="row" use:press onclick={() => start("system")}>
              <Icon name="monitor" size={17} color="var(--dim)" /><span>{t("identify.system")}</span>
              <span class="mono">0:12</span>
            </button>
          {/if}
        {/if}
      </div>
    {:else}
      <div class="progress">
        <div class="status">
          <PlayingBars active={!fx.reduce} />
          <span role="status">{t(`identify.${phase === "library" ? "index" : phase}`)}</span>
          <span class="mono">{Math.floor(fraction * 100)}%</span>
          <Button onclick={stop}>{t("migrate.stop")}</Button>
        </div>
        <div class="line"><i style:width={`${fraction * 100}%`}></i></div>
      </div>
    {/if}
    {#if hits.length}
      <div class="results">
        {#each hits as [at, track], i}
          {@const current = app.isCurrent(track)}
          <div class="hit" data-part="song-row">
            <button class="play" class:current disabled={!app.allowed(track)} onclick={() => app.play(tracks, i)} title={t("common.play")}>
              <span class="art">
                <Cover {track} size={44} radius={6} localOnly={!remoteHits} />
                <span class="scrim" class:current>
                  {#if current}<PlayingBars size={14} active={!fx.reduce && app.playing} />{:else}<Icon name="play" size={14} />{/if}
                </span>
              </span>
              <span class="meta"><strong class="trunc">{track.title}</strong><ArtistLinks track={track} /></span>
              <span class="mono">{fmtTotal(at * 1000)}</span>
            </button>
            <IconButton name="search" size={15} label={t("nav.search")} onclick={() => search(track)} />
            <ToggleButton name="heart" size={16} on={app.isLiked(track)} accent="var(--accent)" onclick={() => app.toggleLike(track)} />
          </div>
        {/each}
      </div>
    {/if}
  </div>
  {#if hits.length}
    <footer>
      <span>{tf("common.n_songs", { n: hits.length })}</span>
      <Button kind="primary" icon="list-plus" onclick={() => { close(); openNameDialog(tracks); }}>{t("identify.save")}</Button>
    </footer>
  {/if}
{/snippet}

{#if app.compact}
  <div class="dim phone" transition:scrim|global={{ duration: fx.reduce ? 0 : 180 }} onpointerdown={outside} role="presentation">
    <div class="sheet" data-part="dialog" style:transform="translateY({pull}px)" class:settle={pull === 0}
      in:sheetIn|global out:sheetOut|global role="dialog" aria-modal="true" aria-label={t("identify.title")} tabindex="-1" use:dialogFocus>
      <div class="grab" role="presentation" onpointerdown={e => { if (e.button === 0) e.currentTarget.setPointerCapture(e.pointerId); }}
        use:drag={{ axis: "y", move: (_, dy) => pull = Math.max(0, dy),
        end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) close(); else pull = 0; } }}>
        <span></span>
      </div>
      {@render content()}
    </div>
  </div>
{:else}
  <div class="dim" transition:scrim|global={{ duration: fx.reduce ? 0 : 160 }} onpointerdown={outside} role="presentation">
    <div class="panel" data-part="dialog" use:smoothSize={{ axis: "y" }}
      transition:scale|global={{ start: .97, duration: fx.reduce ? 0 : 180, easing: cubicOut }}
      role="dialog" aria-modal="true" aria-label={t("identify.title")} tabindex="-1" use:dialogFocus>
      {@render content()}
    </div>
  </div>
{/if}

<style>
  .dim { position: fixed; inset: 0; z-index: 90; display: grid; place-items: center; background: rgb(0 0 0 / 45%); }
  .dim.phone { align-items: end; background: rgb(0 0 0 / 55%); }
  .panel, .sheet { display: flex; flex-direction: column; gap: 12px; color: var(--text); font-size: var(--sm); outline: none; }
  .panel { width: min(460px, calc(100vw - 32px)); max-height: min(660px, calc(100dvh - 2 * var(--titlebar-h) - 32px)); padding: 20px; border-radius: 12px; background: #161616; }
  .sheet { width: 100%; max-width: var(--sheet-max); max-height: min(88dvh, calc(100dvh - var(--safe-top, 0px) - 16px)); border-radius: 16px 16px 0 0; background: #141414; padding: 0 16px max(16px, var(--safe-bottom, env(safe-area-inset-bottom)), var(--ime-bottom, 0px)); }
  .sheet.settle { transition: transform .24s var(--ease); }
  .grab { flex: none; touch-action: none; padding: 10px 0; margin-bottom: -12px; }
  .grab span { display: block; width: 36px; height: 4px; margin: auto; border-radius: 2px; background: rgb(255 255 255 / 25%); }
  .head, .search, .row, .hit, .play, .status, footer, .choices { display: flex; align-items: center; gap: 10px; }
  .head, footer { flex: none; justify-content: space-between; }
  .head { margin: -4px -5px 0 0; }
  h2 { margin: 0; font-size: calc(16px * var(--k)); font-weight: 600; }
  .body { min-height: 0; overflow-y: auto; margin: 0 -6px; padding: 0 6px; }
  .hint, .outcome p, footer span { color: var(--dim); font-size: calc(12.5px * var(--k)); line-height: 1.45; }
  .hint { margin: 10px 0 14px; }
  .search { height: 36px; padding: 0 5px 0 10px; border-radius: 8px; background: rgb(255 255 255 / 5.5%); transition: background .15s; }
  .search:focus-within { background: var(--active); }
  .search input { flex: 1; min-width: 0; height: 100%; background: none; color: var(--text); border: 0; outline: 0; font-size: var(--sm); }
  .search input::placeholder { color: var(--faint); }
  .go { flex: none; display: grid; place-items: center; width: 26px; height: 26px; border-radius: 6px; background: var(--text); color: #141414; }
  .go:disabled { background: var(--hover); color: var(--faint); }
  .sources { margin: 8px -4px 0; }
  .row, .play { min-width: 0; text-align: left; color: var(--text); }
  .row, .hit { border-radius: 8px; transition: background .14s var(--ease); }
  .row { width: 100%; gap: 12px; min-height: 38px; padding: 8px 10px; }
  .status [role=status], .row > span:not(.mono) { flex: 1; }
  .row:hover, .hit:hover { background: var(--hover); }
  .row:active, .row.dragging { background: var(--active); }
  .sheet .row { min-height: 46px; }
  .sheet .search { height: 42px; border-radius: 10px; }
  .sheet .go { width: 32px; height: 32px; border-radius: 8px; }
  .outcome { display: grid; justify-items: center; gap: 6px; padding: 20px 12px 8px; text-align: center; }
  .outcome strong { font-size: calc(15px * var(--k)); font-weight: 600; }
  .outcome p { margin: 0; max-width: 320px; text-wrap: balance; }
  .choices { flex-wrap: wrap; justify-content: center; gap: 8px; margin-top: 14px; }
  .line { height: 4px; margin-top: 12px; border-radius: 2px; background: var(--active); overflow: hidden; }
  .line i { display: block; height: 100%; background: var(--accent); transition: width .18s var(--ease); }
  .results { margin: 12px -6px 0; padding-top: 8px; border-top: 1px solid var(--hover); }
  .hit { gap: 4px; padding: 6px; }
  .play { flex: 1; gap: 12px; }
  .play:disabled { opacity: .5; }
  .art { flex: none; position: relative; display: grid; }
  .scrim { position: absolute; inset: 0; display: grid; place-items: center; background: rgb(0 0 0 / 52%); opacity: 0; border-radius: 6px; transition: opacity .15s; }
  .play:hover .scrim, .scrim.current { opacity: 1; }
  .meta { display: grid; flex: 1; gap: 3px; min-width: 0; }
  .meta span, .mono { color: var(--dim); font-size: calc(12px * var(--k)); }
  strong { font-weight: 500; }
  .current strong { color: var(--accent); font-weight: 600; }
  footer { flex-wrap: wrap; }
  .sheet footer :global(button) { height: 40px; border-radius: 10px; flex: 1; }
  :global(.reduce-motion) .sheet.settle, :global(.reduce-motion) .line i { transition: none; }
</style>
