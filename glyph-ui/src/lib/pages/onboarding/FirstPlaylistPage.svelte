<script lang="ts">
  // The "first playlist" step of the onboarding: the user names a playlist
  // and ticks songs for it. Suggestions come from the step before (picked
  // songs, songs of picked artists) and the starter catalog; a search adds
  // anything else. The playlist is made when the tour ends (Onboarding.svelte),
  // so going back and forth never makes two. Looks like the taste step: the
  // cover is a mosaic of the first four picked songs (like playlists in the
  // library), the name shows a pencil so it reads as editable, ticks are
  // filled circles (no outlines), and the list fades out at the bottom.
  import { onMount } from "svelte";
  import { backend } from "../../api/backend";
  import { t, tf } from "../../i18n.svelte";
  import { primaryArtist, trackKey, type OnboardingCatalogResponse, type SearchResults, type Track } from "../../api/types";
  import Icon from "../../components/Icon.svelte";
  import Cover from "../../components/Cover.svelte";

  let {
    name = $bindable(""),
    picked = $bindable<Track[]>([]),
    artists = [],
    tracks = [],
    touch = false,
  }: {
    name: string;
    picked: Track[];
    artists?: string[];
    tracks?: Track[];
    touch?: boolean;
  } = $props();

  let catalog = $state<OnboardingCatalogResponse | null>(null);
  let query = $state("");
  let found = $state<Track[]>([]);
  let searching = $state(false);
  let timer = 0;
  let active = "";

  const norm = (s: string) => s.trim().toLowerCase();
  const pickedKeys = $derived(new Set(picked.map(trackKey)));
  const CS = $derived(touch ? 52 : 48);

  /** Picked songs first, then songs of picked artists, then the rest of the catalog. */
  const suggestions = $derived.by(() => {
    const out: Track[] = [];
    const seen = new Set<string>();
    const add = (tr: Track | null | undefined) => {
      if (!tr) return;
      const k = trackKey(tr);
      if (seen.has(k)) return;
      seen.add(k);
      out.push(tr);
    };
    const liked = new Set(artists.map(norm));
    tracks.forEach(add);
    catalog?.artists.filter((a) => liked.has(norm(a.name))).forEach((a) => add(a.sample_track));
    catalog?.tracks.filter((tr) => liked.has(norm(primaryArtist(tr.artist)))).forEach(add);
    catalog?.tracks.forEach(add);
    return out.slice(0, 24);
  });
  const rows = $derived(query.trim().length >= 2 ? found : suggestions);

  onMount(() => {
    let alive = true;
    backend().call<OnboardingCatalogResponse>("taste_onboarding_catalog").then((c) => { if (alive && c) catalog = c; }).catch(() => {});
    // Songs picked on the taste step start out ticked.
    if (!picked.length && tracks.length) picked = tracks.slice(0, 12);
    const off = backend().on("search", (res: SearchResults) => {
      if (!alive || !active || norm(res.query) !== norm(active)) return;
      found = (res.tracks ?? []).slice(0, 24);
      if (!res.loading) searching = false;
    });
    return () => { alive = false; clearTimeout(timer); off(); };
  });

  function onInput() {
    const q = query.trim();
    clearTimeout(timer);
    if (q.length < 2) { active = ""; found = []; searching = false; return; }
    searching = true;
    timer = window.setTimeout(() => {
      active = q;
      backend().call<SearchResults>("search", { query: q, page: 0 })
        .then((res) => {
          if (norm(active) !== norm(q)) return;
          if (res?.tracks) found = res.tracks.slice(0, 24);
          if (!res?.loading) searching = false;
        })
        .catch(() => { if (norm(active) === norm(q)) searching = false; });
    }, 280);
  }

  function toggle(tr: Track) {
    const k = trackKey(tr);
    picked = pickedKeys.has(k) ? picked.filter((x) => trackKey(x) !== k) : [...picked, tr];
  }
</script>

<div class="fp" class:touch>
  <label class="name">
    <span class="cover" style:width="{CS}px" style:height="{CS}px" aria-hidden="true">
      {#if picked.length >= 4}
        <span class="mosaic">{#each picked.slice(0, 4) as tr (trackKey(tr))}<Cover track={tr} size={CS / 2} radius={0} />{/each}</span>
      {:else if picked[0]}<Cover track={picked[0]} size={CS} radius={8} />
      {:else}<Icon name="list-music" size={20} color="rgba(255,255,255,.6)" />{/if}
    </span>
    <span class="nm">
      <span class="nline">
        <input bind:value={name} placeholder={t("onboarding.playlist.name_ph")} maxlength="80" aria-label={t("onboarding.playlist.name_ph")} />
        <Icon name="pencil" size={13} color="rgba(255,255,255,.4)" />
      </span>
      <span class="ct" class:on={picked.length > 0}>{tf("common.n_songs", { n: picked.length })}</span>
    </span>
  </label>

  <div class="search">
    <Icon name="search" size={14} color="var(--dim)" />
    <input bind:value={query} oninput={onInput} placeholder={t("onboarding.playlist.search")} aria-label={t("onboarding.playlist.search")} />
    {#if searching}<span class="spin" aria-hidden="true"></span>{/if}
  </div>

  <div class="list">
    {#each rows as tr (trackKey(tr))}
      {@const on = pickedKeys.has(trackKey(tr))}
      <button class="row" class:on aria-pressed={on} onclick={() => toggle(tr)}>
        <Cover track={tr} size={touch ? 42 : 38} />
        <span class="tx">
          <span class="t trunc">{tr.title}</span>
          <span class="a trunc">{tr.artist}</span>
        </span>
        <span class="mark" class:on aria-hidden="true">{#if on}<Icon name="check" size={13} color="#000" />{:else}<Icon name="plus" size={14} color="rgba(255,255,255,.7)" />{/if}</span>
      </button>
    {:else}
      <div class="empty">{searching ? "" : t("onboarding.playlist.empty")}</div>
    {/each}
  </div>
</div>

<style>
  .fp { width: 100%; height: 100%; padding: 12px; display: flex; flex-direction: column; gap: 10px; font-family: var(--font); }
  .name { flex: none; display: flex; align-items: center; gap: 12px; padding: 8px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .045); cursor: text; transition: background-color .14s ease-out; }
  .name:hover, .name:focus-within { background: rgba(255, 255, 255, .07); }
  .cover { flex: none; border-radius: var(--corner-md); display: grid; place-items: center; background: rgba(255, 255, 255, .06); overflow: hidden; }
  .mosaic { display: grid; grid-template-columns: 1fr 1fr; width: 100%; height: 100%; }
  .nm { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .nline { display: flex; align-items: center; gap: 8px; }
  .nm input { flex: 1; min-width: 0; font: 600 calc(16px * var(--k)) var(--font); color: #fff; background: none; border: 0; outline: 0; padding: 0; }
  .nm input::placeholder { color: rgba(255, 255, 255, .45); }
  .ct { font-size: calc(11.5px * var(--k)); color: var(--dim); transition: color .15s; }
  .ct.on { color: var(--accent); font-weight: 500; }
  .search { flex: none; height: 34px; padding: 0 10px; display: flex; align-items: center; gap: 7px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .07); }
  .touch .search { height: 42px; }
  .search input { flex: 1; min-width: 0; font: 400 calc(13px * var(--k)) var(--font); color: var(--text); background: none; border: 0; outline: 0; }
  .search input::placeholder { color: var(--faint); }
  .spin { width: 12px; height: 12px; border-radius: 50%; border: 2px solid rgba(255, 255, 255, .2); border-top-color: var(--accent); animation: spin .8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .list {
    flex: 1; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 2px;
    margin: 0 -4px; padding: 0 4px 18px; scrollbar-width: none;
    mask-image: linear-gradient(180deg, #000 calc(100% - 28px), transparent);
  }
  .list::-webkit-scrollbar { display: none; }
  .row { flex: none; display: flex; align-items: center; gap: 11px; padding: 5px 8px 5px 5px; border-radius: var(--corner-control); text-align: left; transition: background-color .14s ease-out; }
  .row:hover { background: rgba(255, 255, 255, .05); }
  .row.on { background: color-mix(in srgb, var(--accent) 14%, transparent); }
  .row:active { transform: scale(.99); }
  .tx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .t { font-size: calc(13px * var(--k)); font-weight: 500; color: rgba(255, 255, 255, .86); }
  .row.on .t { color: #fff; font-weight: 600; }
  .a { font-size: calc(11.5px * var(--k)); color: var(--dim); }
  .touch .t { font-size: calc(15px * var(--k)); }
  .touch .a { font-size: calc(13px * var(--k)); }
  .mark { flex: none; width: 24px; height: 24px; border-radius: var(--corner-sm); display: grid; place-items: center; background: rgba(255, 255, 255, .08); transition: background-color .15s; }
  .row:hover .mark:not(.on) { background: rgba(255, 255, 255, .14); }
  .mark.on { background: var(--accent); animation: pop .22s var(--ease); }
  @keyframes pop { from { transform: scale(.7); } 60% { transform: scale(1.15); } to { transform: none; } }
  .empty { padding: 18px 8px; font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .5); text-align: center; }
</style>
