<script lang="ts">
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  import { importedSource, saveLabel, saves, updateSaves } from "../playlist-saves.svelte";
  import PlaylistDate from "../components/PlaylistDate.svelte";
  // views.rs search: column gap 18: heading (“query” / "Search"), filter
  // chips (gap 8), query completions as chips, the body, footer. Body: All /
  // Tracks = matching artists on top (Spotify-style, All only, max 3),
  // songs found through a line of their lyrics, then the song list (track
  // rows, "Song" chip, results decode in); Albums / Artists = one row per
  // album / artist (44 px cover). States: offline, search unavailable, type
  // to search, skeleton rows while loading, nothing found. Footer: spinner
  // line while more sources answer and a retry for failing sources. Near the
  // end of the page the next page is requested (app.searchMore).
  // A new search first shows only the best matches, without filters: enough
  // songs to fill the screen, one artist, mix and playlist. "Show all"
  // (app.searchAll) opens the full list with the filter chips. After the
  // first songs: a row of albums.
  import { fade, slide } from "svelte/transition";
  import SectionTitle from "../components/SectionTitle.svelte";
  import Spin from "../settings/Spin.svelte";
  import Chip from "../components/Chip.svelte";
  import Icon from "../components/Icon.svelte";
  import Cover from "../components/Cover.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import Button from "../components/Button.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Decode from "../components/Decode.svelte";
  import VirtualRows from "../components/VirtualRows.svelte";
  import SkeletonSwap from "../components/SkeletonSwap.svelte";
  import TrackRow from "./search/TrackRow.svelte";
  import FollowButton from "./search/FollowButton.svelte";
  import ArtistName from "./search/ArtistName.svelte";
  import Skeletons from "./search/Skeletons.svelte";
  import MixRow from "./search/MixRow.svelte";
  import HScroll from "./home/HScroll.svelte";
  import ReleaseCard from "./home/ReleaseCard.svelte";
  import PluginSlot from "../components/PluginSlot.svelte";
  import PhoneSearch from "../compact/PhoneSearch.svelte";
  import { matchPluginItems, partMenu, pluginSearchItems } from "../settings/plugin-parts.svelte";
  import { pl } from "../settings/plugins-state.svelte";
  import Avatar from "./profile/Avatar.svelte";
  import { imageOf, openPublicPlaylist } from "../collab.svelte";
  import { backend } from "../api/backend";
  import { openSearchProfile, pickHistory } from "./search/history-actions";
  import { filterSearchHistory, profileHandle } from "./search/history-filter";
  import { app, type SearchFilter } from "../state.svelte";
  import { registerListNav, scrollVirtualRowIntoView } from "../state/list-nav.svelte";
  import { t, tf } from "../i18n.svelte";
  import { fuzzyMatchText } from "../fuzzy";
  import { uniqBy } from "../fmt";
  import { PROVIDER_NAME, primaryArtist, type DeezerPlaylist, type PublicSearch, type PlaylistHit, type Playlist, type Profile, type Release, type SearchItem, type Track } from "../api/types";

  const s = $derived(app.search);
  const filter = $derived(app.searchFilter);
  const query = $derived(s.query);
  /** Only the best matches; picking a filter always means the full list. */
  const best = $derived(!!query.trim() && app.searchAll == null && filter === "all");
  const offline = $derived(app.backendState.kind === "offline");
  // Keep exact lookups for older servers and profiles visible only to their owner.
  const handleQ = $derived.by(() => {
    const h = query.trim().replace(/^@/, "").toLowerCase();
    return /^[a-z0-9_]{3,20}$/.test(h) && !/^_+$/.test(h) ? h : null;
  });
  const atQ = $derived(query.trim().startsWith("@"));
  let prof = $state<Profile | null>(null);
  let profBusy = $state(false);
  $effect(() => {
    void app.pageRefresh;
    const h = handleQ;
    prof = null;
    if (!h || !app.account || offline) { profBusy = false; return; }
    profBusy = true;
    let alive = true;
    const timer = setTimeout(() => {
      backend().call<Profile | null>("profile", { handle: h }).then(
        (p) => { if (alive) { prof = p ?? null; profBusy = false; } },
        () => { if (alive) { prof = null; profBusy = false; } },
      );
    }, 120);
    return () => { alive = false; clearTimeout(timer); };
  });
  let people = $state<PublicSearch["profiles"]>([]);
  const profRows = $derived.by(() => {
    if (filter !== "all" && filter !== "people") return [];
    // Below the songs in the short view: wait for them.
    if (best && !atQ && s.loading && !s.tracks.length) return [];
    const rows = (people ?? []).filter((p) => p.handle !== prof?.handle).slice(0, filter === "all" && !atQ ? 3 : 10)
      .map((p) => ({ handle: p.handle, name: p.handle, avatar: imageOf(p.handle, p.avatar) }));
    if (prof) rows.unshift({ handle: prof.handle, name: prof.name, avatar: prof.avatar ?? null });
    return rows.slice(0, best && !atQ ? 1 : filter === "all" && !atQ ? 3 : 10);
  });
  // Guests get public handles and avatars. Signed-in viewers also get playlist hits.
  let hits = $state<PlaylistHit[]>([]);
  let hitsBusy = $state(false);
  $effect(() => {
    void app.pageRefresh;
    const q = query.trim();
    hits = [];
    people = [];
    if (!q || q.length > 100 || (!app.account && !handleQ) || offline) { hitsBusy = false; return; }
    hitsBusy = true;
    let alive = true;
    const timer = setTimeout(() => {
      backend().call<PublicSearch>("playlist_search", { q }).then(
        (r) => { if (alive) { hits = r?.playlists ?? []; people = r?.profiles ?? []; hitsBusy = false; } },
        () => { if (alive) { hits = []; hitsBusy = false; } },
      );
    }, 200);
    return () => { alive = false; clearTimeout(timer); };
  });
  const deezerEnabled = $derived(!offline && !!app.config?.providers && !app.config.providers.local_search && !app.config.providers.youtube_only && app.config.providers.enabled.includes("deezer"));
  let deezer = $state<DeezerPlaylist[]>([]);
  let deezerBusy = $state(false);
  $effect(() => {
    void app.pageRefresh;
    const q = query.trim();
    deezer = [];
    deezerBusy = false;
    if (filter === "people" || !deezerEnabled || atQ || q.length < 3 || q.length > 100 || !/[\p{L}\p{N}]/u.test(q)) return;
    let alive = true;
    deezerBusy = true;
    const timer = setTimeout(async () => {
      try {
        const rows = await backend().call<DeezerPlaylist[]>("deezer_playlists", { query: q });
        if (alive && Array.isArray(rows)) {
          deezer = rows;
          void updateSaves(rows.map((p) => `deezer:${p.id}`));
        }
      } catch {
        // Older servers only offer Glyph playlists.
      } finally {
        if (alive) deezerBusy = false;
      }
    }, 200);
    return () => { alive = false; clearTimeout(timer); };
  });
  type ListHit = PlaylistHit | Playlist | DeezerPlaylist;
  function hitSaves(p: ListHit) {
    if ("platform" in p) return saves[`deezer:${p.id}`];
    if ("tracks" in p) {
      const own = hits.find(h => h.id === p.id && h.owner.handle === app.account?.handle);
      if (own) return own.saves;
      const source = importedSource(p.origin);
      return source ? saves[source] : undefined;
    }
    return p.saves;
  }
  const localMatches = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q || (filter !== "all" && filter !== "playlists")) return [];
    return app.library.playlists.filter(p => fuzzyMatchText(p.name, q));
  });
  $effect(() => {
    if (offline || !app.account) return;
    const keys = new Set<string>();
    for (const p of localMatches) {
      const key = !p.local_only && importedSource(p.origin);
      if (key) keys.add(key);
      if (keys.size === 50) break;
    }
    if (!keys.size) return;
    const timer = setTimeout(() => void updateSaves([...keys]), 200);
    return () => clearTimeout(timer);
  });
  const hitRows = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q || (filter !== "all" && filter !== "playlists")) return [];
    const local = localMatches;
    const ids = new Set(local.map((p) => p.id));
    const rows: ListHit[] = [...local, ...hits.filter((p) => p.owner.handle !== app.account?.handle || !ids.has(p.id))];
    rows.push(...deezer);
    const rank = (p: ListHit) => {
      const name = p.name.toLowerCase();
      return name === q ? 0 : name.startsWith(q) ? 1 : name.includes(q) ? 2 : 3;
    };
    rows.sort((a, b) => rank(a) - rank(b) || (hitSaves(b) ?? 0) - (hitSaves(a) ?? 0));
    // A best match is an own playlist or one people saved, not any with that name.
    // Without songs they are all there is to show, but only once that is sure.
    if (best && !s.tracks.length) return s.loading ? [] : rows.slice(0, 3);
    return best ? rows.filter((p) => rank(p) < 2 && ("tracks" in p || (hitSaves(p) ?? 0) > 0)).slice(0, 1) : filter === "all" ? rows.slice(0, 3) : rows;
  });
  const hitKey = (h: ListHit) => ("tracks" in h ? "local" : "platform" in h ? h.platform : h.owner.id) + ":" + h.id;
  function openHit(h: ListHit) {
    if ("tracks" in h) app.openListView({ kind: "playlist", id: h.id });
    else if ("platform" in h) app.openDeezerPlaylist(h);
    else openPublicPlaylist(h);
  }
  // Mixes made for the user that fit the query ("Today's Mix", "hip hop"), All only, max 3.
  const mixRows = $derived(filter === "all" ? (s.mixes ?? []).slice(0, best ? 1 : 3) : []);
  const any = $derived(filter === "people" ? profRows.length > 0 : filter === "playlists" ? hitRows.length > 0 : s.tracks.length > 0 || s.albums.length > 0 || s.artists.length > 0 || s.lyric_hits.length > 0 || mixRows.length > 0 || profRows.length > 0 || hitRows.length > 0);
  // The best matches do not depend on one silent source; the full list says what may be missing.
  const failing = $derived(filter !== "people" && !offline && (!!s.error || (s.errors.length > 0 && !(best && s.tracks.length))));
  // "Plugins" only while running plugins add pages or commands (plugin-parts.svelte.ts).
  const hasPlugins = $derived(pluginSearchItems().length > 0);
  const FILTERS = $derived<[SearchFilter, string][]>([["all", "search.filter.all"], ["tracks", "search.filter.tracks"], ["albums", "search.filter.albums"], ["artists", "search.filter.artists"], ["people", "discover.people"], ...(app.account || app.library.playlists.length || deezerEnabled ? [["playlists", "library.filter.playlists"] as [SearchFilter, string]] : []), ...(hasPlugins ? [["plugins", "search.filter.plugins"] as [SearchFilter, string]] : [])]);
  const pluginRows = $derived(filter === "plugins" ? matchPluginItems(query, 100, true) : []);
  // The last plugin with pages or commands went away: back to All.
  $effect(() => { if (filter === "plugins" && !hasPlugins && pl.loaded) app.searchFilter = "all"; });

  // Matching artists on top (search_artists), unless top song(s) outrank them.
  // When a song leads, its artist comes before one that is only named like it.
  const artists = $derived.by(() => {
    const all = uniqBy(s.artists, (a) => a.name);
    const lead = s.lead_tracks && s.tracks[0] ? primaryArtist(s.tracks[0].artist).trim().toLowerCase() : null;
    return lead ? [...all.filter((a) => a.name.toLowerCase() === lead), ...all.filter((a) => a.name.toLowerCase() !== lead)] : all;
  });
  const artistRows = $derived(filter === "all" ? artists.slice(0, best ? 1 : 3) : []);
  const mainArtist = $derived(artists[0]?.name ?? "");
  const normAmp = (v: string) => v.replace(/&/g, " and ").toLowerCase().replace(/[-–]/g, " ").replace(/\s+/g, " ").trim();
  /** The search names the main artist ("imagine dragons believer"). */
  const artistTyped = $derived(!!mainArtist && normAmp(query).includes(normAmp(mainArtist)));
  /** Albums of the first songs: the main artist's first, singles last. */
  const albumCards = $derived.by<Release[]>(() => {
    if (filter !== "all") return [];
    const name = (v: string) => normAmp(v.split(/[(\[]/)[0]) || normAmp(v);
    const lead = mainArtist.toLowerCase();
    const found = new Map<string, { release: Release; rank: number }>();
    for (const tr of s.tracks.slice(0, 30)) {
      if (!tr.album || /karaoke|tribute|made famous|workout/i.test(tr.album)) continue;
      const artist = primaryArtist(tr.artist).trim();
      const key = `${name(tr.album)}|${artist.toLowerCase()}`;
      if (found.has(key)) continue;
      const rank = (artist.toLowerCase() === lead ? 0 : 2) + (name(tr.album) === name(tr.title) ? 1 : 0);
      found.set(key, { rank, release: { id: key, title: tr.album, artist, kind: "album", cover_url: tr.cover_url } });
    }
    // Singles of other artists only fill a short row, and none of their
    // albums is meant when the search names the artist.
    const sorted = [...found.values()].sort((a, b) => a.rank - b.rank);
    const own = sorted.filter((x) => x.rank < 2);
    const kept = artistTyped && own.length > 1 ? own : sorted.filter((x, i) => x.rank < 3 || i < 4);
    return kept.slice(0, 12).map((x) => x.release);
  });
  let screen = $state(0);
  /** Songs listed: all, or the best matches and as many as fill the screen (58 px rows, an album row is about four). */
  const songCount = $derived(best ? Math.min(Math.max(s.top ?? 6, 10, Math.ceil(screen / 58) - (albumCards.length ? 8 : 4)), s.tracks.length) : s.tracks.length);
  const lyricHits = $derived(best ? s.lyric_hits.slice(0, 2) : s.lyric_hits);
  function pickFilter(f: SearchFilter) {
    app.searchFilter = f;
    app.searchAll = f === "all" && !query.trim() ? null : query.trim().toLowerCase();
  }
  function showAll() {
    pickFilter("all");
    scroller?.scrollTo({ top: 0 });
  }
  const leadCount = $derived(filter === "all" && artistRows.length > 0 ? Math.min(s.lead_tracks ?? 0, s.tracks.length, 3) : 0);
  const leadIndices = $derived(Array.from({ length: leadCount }, (_, i) => i));
  /** Songs above the albums (with the ones above the artist). */
  const firstCount = $derived(albumCards.length ? Math.max(leadCount, Math.min(s.top ?? 5, 5, songCount)) : leadCount);
  const firstIndices = $derived(Array.from({ length: firstCount - leadCount }, (_, i) => i + leadCount));
  /** Query completions from history, suggestions, artists, and tracks. */
  const cleanCompletion = (t: string) =>
    t.replace(/[\(\[]\s*(?:official|lyrics?|audio|video|visualizer|explicit|hd|4k|hq|mv)[^\)\]]*[\)\]]/gi, "")
      .replace(/[\(\[]\s*([^\)\]]+)\s*[\)\]]/g, " $1")
      .replace(/\s*[-–]\s*/g, " ")
      .replace(/\s+/g, " ")
      .trim();

  const completions = $derived.by(() => {
    const rawQ = query.trim();
    const q = normAmp(rawQ);
    if (q.length < 2) return [];
    const out: string[] = [];
    const seen = new Set<string>();
    // A few are enough: more push the results off the page.
    const max = app.compact ? 4 : 3;
    const add = (cand: string, related = false) => {
      const clean = cand.replace(/\s+/g, " ").trim();
      const norm = normAmp(clean);
      if (!norm || norm === q || [...clean].length > 48 || (!related && (norm.length <= q.length || !norm.includes(q)))) return;
      if (seen.has(norm)) return;
      seen.add(norm);
      out.push(clean);
    };
    for (const h of app.library.search_history) {
      if (h.kind === "query") add(h.text);
      if (out.length >= max) return out;
    }
    // From the best songs first: far down the list are uploads nobody means.
    for (const tr of s.tracks.slice(0, s.top ?? 6)) {
      const base = tr.title.split(/[(\[]/)[0].trim();
      const tidy = cleanCompletion(tr.title);
      const artist = primaryArtist(tr.artist).trim();
      const artistMatch = artist && !artistTyped && !q.includes(artist.toLowerCase()) && base.toLowerCase().includes(q) ? `${base} ${artist}` : "";
      for (const cand of [tidy, base, artist, artistMatch]) {
        if (cand) add(cand);
        if (out.length >= max) return out;
      }
    }
    for (const a of artists.slice(0, 3)) {
      add(a.name);
      if (out.length >= max) return out;
    }
    // An artist, or a song typed in full: more by the same artist.
    if (!artistTyped) return out;
    add(mainArtist, true);
    for (const tr of s.tracks.slice(0, 12)) {
      if (out.length >= max) break;
      const base = tr.title.split(/[(\[]| - /)[0].trim();
      if (primaryArtist(tr.artist).toLowerCase() === mainArtist.toLowerCase() && !q.includes(normAmp(base))) add(`${mainArtist} ${base}`, true);
    }
    for (const r of albumCards) {
      if (out.length >= max) break;
      const base = r.title.split(/[(\[]/)[0].trim();
      if (r.artist.toLowerCase() === mainArtist.toLowerCase() && !q.includes(normAmp(base))) add(normAmp(base).startsWith(normAmp(mainArtist)) ? base : `${mainArtist} ${base}`, true);
    }
    return out;
  });

  const asTrack = (r: Release): Track => ({ id: r.id, source: "deezer", title: r.title, artist: r.artist, album: r.title, cover_url: r.cover_url ?? undefined });
  const songsOf = (name: string) => s.tracks.filter((tr) => primaryArtist(tr.artist).toLowerCase() === name.toLowerCase()).length;
  function artistTrack(a: { name: string; track?: Track | null }): Track | null { return a.track ?? s.tracks.find((tr) => primaryArtist(tr.artist).toLowerCase() === a.name.toLowerCase()) ?? null; }

  function pickArtist(a: { name: string; track?: Track | null }) {
    app.pickSearch({ kind: "artist", name: a.name, track: artistTrack(a) });
    app.openArtistPage(a.name);
  }
  function artistMenu(name: string) { return (e: MouseEvent) => { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: null, artist: name }); }; }
  function albumMenu(r: Release) { return (e: MouseEvent) => { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: null, list: { kind: "album", title: r.title, artist: r.artist, tracks: [asTrack(r)] } }); }; }

  function historyMenu(e: MouseEvent, it: SearchItem) {
    if (it.kind === "song") {
      e.preventDefault();
      e.stopPropagation();
      app.openCtx({ x: e.clientX, y: e.clientY, track: it.track });
    } else if (it.kind === "artist") {
      e.preventDefault();
      e.stopPropagation();
      app.openCtx({ x: e.clientX, y: e.clientY, track: it.track ?? null, artist: it.name });
    }
  }

  // Near the end of the list: ask for the next page.
  let scroller: HTMLElement | null = null;
  let trackListEl: HTMLDivElement | undefined = $state();
  function near() {
    if (best || !scroller || !s.tracks.length || (filter !== "all" && filter !== "tracks")) return;
    if (scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 900) app.searchMore();
  }
  $effect(() => {
    scroller = document.getElementById("main-scroll");
    scroller?.addEventListener("scroll", near, { passive: true });
    return () => scroller?.removeEventListener("scroll", near);
  });
  $effect(() => { void s.tracks.length; void s.loading; void filter; void best; queueMicrotask(near); });

  $effect(() => {
    if (filter !== "all" && filter !== "tracks") return;
    return registerListNav({
      count: () => songCount,
      play: (i) => {
        const tr = s.tracks[i];
        if (!tr) return;
        if (!app.allowed(tr)) { app.toastProblem(t("toast.explicit_blocked")); return; }
        app.noteSearchPick(tr, s.query);
        app.play(s.tracks, i);
      },
      scrollTo: (i) => {
        if (i >= firstCount) scrollVirtualRowIntoView(trackListEl, i - firstCount, 58, 48, 32);
        else document.querySelector(`[data-part="search-results"] [data-nav-row="${i}"]`)?.scrollIntoView({ block: "nearest" });
      },
    });
  });

  const filteredHistory = $derived(filterSearchHistory(app.library.search_history, app.library.recent_lists, filter));
  const hasAnyHistory = $derived(app.library.search_history.length > 0 || app.library.recent_lists.some((l) => l.kind === "album"));

  const curly = (q: string) => `“${q}”`;
</script>

{#snippet hitRow(h: ListHit)}
  {@const count = hitSaves(h)}
  {@const cover = "tracks" in h || "platform" in h ? h.cover : imageOf(h.owner.handle, h.cover)}
  <div class="grow" onclick={() => openHit(h)} onkeydown={(e) => e.key === "Enter" && openHit(h)} role="button" tabindex="-1">
    <span class="pcov">{#if cover}<img src={cover} alt="" draggable="false" />{:else}<Icon name="list-music" size={20} color="var(--dim)" />{/if}</span>
    <div class="gt">
      <div class="g1 trunc">{h.name}</div>
      <div class="g2 trunc">
        {#if "platform" in h}
          {[h.platform, h.creator].filter(Boolean).join(" · ")}<PlaylistDate value={h.creation_date} />
        {:else}
          {[t("search.kind.playlist"), "tracks" in h ? null : "@" + h.owner.handle].filter(Boolean).join(" · ")}<PlaylistDate value={h.created_at} />
        {/if}
      </div>
    </div>
    <div class="gn">{#if count != null}{saveLabel(count)}{" · "}{/if}{tf("common.n_songs", { n: "tracks" in h ? h.tracks.length : h.songs })}</div>
  </div>
{/snippet}

{#snippet profRow(pr: (typeof profRows)[number], size: number)}
  <div class="arow" onclick={() => openSearchProfile(pr.handle)} onkeydown={(e) => e.key === "Enter" && openSearchProfile(pr.handle)} role="button" tabindex="-1">
    <Avatar src={pr.avatar} {size} flat />
    <span class="an pn"><span class="trunc">{pr.name || pr.handle}</span><span class="ph-h trunc">@{pr.handle}</span></span>
    <Chip kind="kind">{t("search.kind.profile")}</Chip>
  </div>
{/snippet}

<svelte:window bind:innerHeight={screen} />

<div class="search" data-part="search" data-filter={filter}>
  <!-- Phones (app.compact): the title sits in the compact header, filters only
       with a query, no completion chips, and an empty query shows nothing here
       (the phone draws its own recent searches). -->
  {#if !app.compact}<SectionTitle heading title={query.trim() ? curly(query) : t("nav.search")} />{/if}

  {#if !best && (!app.compact || query.trim())}
    <div data-part="search-filters" class="chips" transition:slide={{ duration: 160 }}>
      {#each FILTERS as [f, key]}
        <Chip on={filter === f} onclick={() => pickFilter(f)}>{t(key)}</Chip>
      {/each}
    </div>
  {/if}

  <!-- Phones: plugin pages and commands that match (desktop: the quick search). -->
  {#if app.compact && filter === "all" && matchPluginItems(query).length}<div><PhoneSearch part="plugins" /></div>{/if}

  {#if completions.length && filter !== "people"}
    {@const q = query.trim().toLowerCase()}
    <div data-part="search-suggestions" class="sugg-list" transition:slide={{ duration: 150 }}>
      {#each completions as c (c)}
        <div data-part="search-suggestion" class="sl-row" onclick={() => app.searchFor(c)} onkeydown={(e) => e.key === "Enter" && app.searchFor(c)} role="button" tabindex="-1">
          <Icon name="search" size={16} color="var(--dim)" />
          <span class="sl-tx trunc">
            {#if c.toLowerCase().startsWith(`${q} `)}
              <span class="sl-q">{c.slice(0, q.length)}</span><span class="sl-hi">{c.slice(q.length)}</span>
            {:else}
              <span class="sl-hi">{c}</span>
            {/if}
          </span>
          <button class="sl-fill" type="button" aria-label={c} onclick={(e) => { e.stopPropagation(); app.setQuery(c); }}>
            <Icon name="arrow-up" size={16} color="var(--dim)" style="transform: rotate(-45deg)" />
          </button>
        </div>
      {/each}
    </div>
  {/if}

  {#if filter === "plugins"}
    <!-- Only what plugins add: phones use their own rows, the computer the result rows. -->
    {#if !pluginRows.length}
      <EmptyState icon="search" title={t("search.none.title")} sub={query.trim() ? curly(query) : ""} />
    {:else if app.compact}
      <div><PhoneSearch part="plugins" /></div>
    {:else}
      <div class="list">
        {#each pluginRows as p (p.plugin + "/" + p.part)}
          <div class="grow" onclick={p.run} oncontextmenu={(e) => partMenu(e, p.plugin, p.part, p.label)} onkeydown={(e) => e.key === "Enter" && p.run()} role="button" tabindex="-1">
            <span class="ph"><Icon name={p.icon} size={20} color="rgba(255,255,255,.6)" /></span>
            <div class="gt"><div class="g1 trunc">{p.label}</div><div class="g2 trunc">{p.sub}</div></div>
          </div>
        {/each}
      </div>
    {/if}
  {:else if offline && !any}
    <EmptyState icon="refresh-cw" title={t("offline.title")} sub={t("offline.search")} />
  {:else if filter !== "people" && s.error && !any && !hitsBusy && !deezerBusy && !profBusy}
    <EmptyState icon="refresh-cw" title={t("search.unavailable")} sub={t("search.retry_sources")} />
  {:else if !query.trim() && app.compact}
    <!-- phone: compact.rs search_recent is drawn by the phone layout -->
  {:else if !query.trim()}
    <PluginSlot place="search" />
    {#if hasAnyHistory}
      <div data-part="search-history" class="hist">
        <div class="lh"><Icon name="clock" size={15} color="var(--dim)" /><span>{t("search.history")}</span></div>
        <div class="stage">
          {#key filter}
            <div
              class="slot"
              in:fade={{ duration: 150, delay: 95 }}
              out:fade={{ duration: 95 }}
              onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")}
            >
              {#if filteredHistory.length > 0}
                <div data-part="search-results" class="list">
                  {#each filteredHistory as entry}
                    {#if entry.kind === "album"}
                      {@const al = entry.list}
                      <div
                        data-part="search-recent" class="grow"
                        onclick={() => app.openAlbum(al.title, al.artist, al.tracks, entry.coverTrack ?? undefined)}
                        oncontextmenu={(e) => { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: entry.coverTrack, list: al }); }}
                        onkeydown={(e) => e.key === "Enter" && app.openAlbum(al.title, al.artist, al.tracks, entry.coverTrack ?? undefined)}
                        role="button"
                        tabindex="-1"
                      >
                        <Cover track={entry.coverTrack} size={44} radius={6} />
                        <div class="gt">
                          <div class="g1 trunc">{al.title}</div>
                          <div class="g2 trunc">{t("list.kind.album")} • {al.artist}</div>
                        </div>
                      </div>
                    {:else}
                      {@const it = entry.item}
                      <div
                        data-part="search-recent" class="grow"
                        onclick={() => pickHistory(it)}
                        oncontextmenu={(e) => historyMenu(e, it)}
                        onkeydown={(e) => e.key === "Enter" && pickHistory(it)}
                        role="button"
                        tabindex="-1"
                      >
                        {#if it.kind === "song"}
                          <Cover track={it.track} size={44} radius={6} />
                        {:else if it.kind === "artist"}
                          <ArtistAvatar name={it.name} track={it.track ?? null} size={44} iconSize={20} />
                        {:else}
                          <span class="ph"><Icon name={profileHandle(it) ? "user-round" : "search"} size={20} color="rgba(255,255,255,.6)" /></span>
                        {/if}
                        <div class="gt">
                          <div class="g1 trunc">
                            {#if it.kind === "artist"}<ArtistName name={it.name} badge={14} />{:else}{it.kind === "song" ? it.track.title : it.text}{/if}
                          </div>
                          <div class="g2 trunc" use:watchArtists={it.kind === "song" ? it.track : null}>{it.kind === "song" ? `${t("search.kind.song")} • ${artistLine(it.track)}` : it.kind === "artist" ? t("search.kind.artist") : profileHandle(it) ? t("search.kind.profile") : t("search.kind.query")}</div>
                        </div>
                        <button
                          class="x"
                          aria-label={t("tip.x")}
                          onclick={(e) => { e.stopPropagation(); app.removeSearchHistory(entry.origIndex); }}
                        >
                          <Icon name="x" size={16} color="var(--dim)" />
                        </button>
                      </div>
                    {/if}
                  {/each}
                </div>
              {:else}
                <EmptyState icon="search" title={t("search.none.title")}>
                  <Button onclick={() => pickFilter("all")}>{t("search.filter.all")}</Button>
                </EmptyState>
              {/if}
            </div>
          {/key}
        </div>
      </div>
    {:else}
      <EmptyState icon="search" title={t("search.empty.title")} sub={t("search.empty.sub")} />
    {/if}
  {:else}
    <SkeletonSwap loading={!any && (filter === "people" ? hitsBusy || profBusy : filter === "playlists" ? hitsBusy || deezerBusy : s.loading || (filter === "all" && deezerBusy) || (filter === "all" && (hitsBusy || profBusy)))}>
      {#snippet skeleton()}
        <div class="skel">
          {#if filter === "all"}
            <Skeletons kind="artists" n={best ? 1 : 2} prefix="search" />
            <Skeletons kind="rows" n={7} prefix="search" />
          {:else if filter === "artists"}
            <Skeletons kind="artists" n={6} prefix="search" />
          {:else}
            <Skeletons kind="rows" n={7} prefix="search" />
          {/if}
        </div>
      {/snippet}
      {#if !any && filter !== "people" && filter !== "playlists" && s.errors.length}
        <EmptyState icon="refresh-cw" title={t("search.unavailable")} sub={t("search.retry_sources")} />
      {:else if !any}
        <EmptyState title={t("search.none.title")} sub={atQ ? t("profile.not_found") : curly(query)} />
      {:else if filter === "all" || filter === "tracks"}
        <div data-part="search-results" class="list">
          {#if !best || atQ}{#each profRows as pr (pr.handle)}{@render profRow(pr, 48)}{/each}{/if}
          {#each leadIndices as i (s.tracks[i].source + ":" + s.tracks[i].id)}
            <div class="r"><TrackRow tracks={s.tracks} index={i} kind="search" /></div>
          {/each}
          {#each artistRows as a, i (a.name)}
            {@const tr = artistTrack(a)}
            <div data-part="search-artist" class="arow" onclick={() => pickArtist(a)} oncontextmenu={artistMenu(a.name)} onkeydown={(e) => e.key === "Enter" && pickArtist(a)} role="button" tabindex="-1">
              <ArtistAvatar name={a.name} track={tr} size={48} iconSize={20} />
              <span class="an"><ArtistName name={a.name} badge={15}><Decode text={a.name} key="search:artist:{a.name}" /></ArtistName></span>
              <Chip kind="kind">{t("search.kind.artist")}</Chip>
              <FollowButton name={a.name} />
            </div>
          {/each}
          {#each mixRows as m (m.id)}
            <MixRow mix={m} />
          {/each}
          {#if !best}{#each hitRows as h (hitKey(h))}{@render hitRow(h)}{/each}{/if}

          {#if lyricHits.length}
            {@const hits = lyricHits.map((h) => h.track)}
            <div data-part="search-lyrics" class="lyr">
              <div class="lh"><Icon name="mic-vocal" size={15} color="var(--dim)" /><span>{t("search.lyrics.title")}</span></div>
              {#each lyricHits as h, i (i)}
                <div class="r"><TrackRow tracks={hits} index={i} kind="search" lyric={h.line} chip={t("search.lyrics.in")} /></div>
              {/each}
            </div>
          {/if}

          {#each firstIndices as i (s.tracks[i].source + ":" + s.tracks[i].id)}
            <div class="r"><TrackRow tracks={s.tracks} index={i} kind="search" /></div>
          {/each}
          {#if albumCards.length}
            <div data-part="search-albums" class="albums">
              <SectionTitle title={t("search.filter.albums")} />
              <HScroll total={albumCards.length}>
                {#snippet children(n)}{#each albumCards.slice(0, n) as r (r.id)}<ReleaseCard release={r} kind={false} />{/each}{/snippet}
              </HScroll>
            </div>
          {/if}
          <div bind:this={trackListEl}>
            <VirtualRows count={Math.max(0, songCount - firstCount)} pitch={58}>
              {#snippet row(i)}<TrackRow tracks={s.tracks} index={i + firstCount} kind="search" />{/snippet}
            </VirtualRows>
          </div>
          {#if best}
            {#each hitRows as h (hitKey(h))}{@render hitRow(h)}{/each}
            {#if !atQ}{#each profRows as pr (pr.handle)}{@render profRow(pr, 48)}{/each}{/if}
            <div data-part="search-show-all" class="all"><Button onclick={showAll}>{t("home.show_all")}</Button></div>
          {/if}
        </div>
      {:else if filter === "playlists"}
        <div data-part="search-results" class="list">
          {#each hitRows as h (hitKey(h))}{@render hitRow(h)}{/each}
        </div>
      {:else if filter === "albums"}
        <div data-part="search-results" class="list">
          <VirtualRows count={s.albums.length} pitch={58}>
            {#snippet row(i)}
              {@const r = s.albums[i]}
              <div data-part="search-album" class="grow" onclick={() => app.openAlbum(r.title, r.artist, [], asTrack(r), { kind: r.kind, tracks: r.tracks })} oncontextmenu={albumMenu(r)} onkeydown={(e) => e.key === "Enter" && app.openAlbum(r.title, r.artist, [], asTrack(r), { kind: r.kind, tracks: r.tracks })} role="button" tabindex="-1">
                <Cover track={asTrack(r)} size={44} radius={6} />
                <div class="gt"><div class="g1 trunc">{r.title}</div><div class="g2 trunc">{r.artist}</div></div>
                {#if r.tracks}<div class="gn">{tf("common.n_songs", { n: r.tracks })}</div>{/if}
              </div>
            {/snippet}
          </VirtualRows>
        </div>
      {:else}
        <div data-part="search-results" class="list">
          {#each profRows as pr (pr.handle)}{@render profRow(pr, 44)}{/each}
          <VirtualRows count={filter === "people" ? 0 : s.artists.length} pitch={58}>
            {#snippet row(i)}
              {@const a = s.artists[i]}
              {@const n = songsOf(a.name)}
              <div data-part="search-artist" class="grow" onclick={() => pickArtist(a)} oncontextmenu={artistMenu(a.name)} onkeydown={(e) => e.key === "Enter" && pickArtist(a)} role="button" tabindex="-1">
                <ArtistAvatar name={a.name} track={artistTrack(a)} size={44} iconSize={18} />
                <div class="gt"><div class="g1"><ArtistName name={a.name} badge={14} /></div></div>
                {#if n}<div class="gn">{tf("common.n_songs", { n })}</div>{/if}
              </div>
            {/snippet}
          </VirtualRows>
        </div>
      {/if}
    </SkeletonSwap>
  {/if}

  <div class="foot">
    {#if s.loading && any && !best && filter !== "people"}
      <div transition:fade={{ duration: 140 }}><Spin dots label={t("search.more")} /></div>
    {/if}
    {#if failing}
      <div class="part" transition:slide={{ duration: 160 }}>
        <div class="pt">{s.errors.length ? tf("search.partial_sources", { names: s.errors.map((e) => PROVIDER_NAME[e.source]).join(", ") }) : t("search.retry_sources")}</div>
        <div><Button onclick={() => app.searchFor(query)}>{t("common.retry")}</Button></div>
      </div>
    {/if}
  </div>
</div>

<style>
  .search { display: flex; flex-direction: column; gap: 18px; min-width: 0; }
  .chips { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .sugg-list { display: flex; flex-direction: column; margin: -6px 0 -4px; }
  .sl-row { display: flex; align-items: center; gap: 14px; height: 42px; padding: 0 10px; border-radius: 8px; cursor: pointer; transition: background-color .16s ease-out; }
  .sl-row:hover { background: var(--card); }
  .sl-row:active:not(:has(.sl-fill:active)) { background: rgba(255, 255, 255, .08); }
  .sl-tx { flex: 1; min-width: 0; font-size: var(--md); }
  .sl-q { color: var(--dim); }
  .sl-hi { color: var(--text); font-weight: 500; }
  .sl-fill { flex: none; width: 34px; height: 34px; border-radius: 8px; display: grid; place-items: center; transition: background-color .12s; }
  .sl-fill:hover { background: rgba(255, 255, 255, .08); }
  .sl-fill:active { background: rgba(255, 255, 255, .14); }
  :global(html.compact) .sl-row { height: 44px; padding: 0 4px; }
  :global(html.compact) .sl-tx { font-size: calc(14.5px * var(--k)); }
  :global(html.compact) .sl-fill { width: 38px; height: 38px; }
  .list, .skel { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .skel { padding-top: 8px; }
  .r { content-visibility: auto; contain-intrinsic-size: auto 56px; }
  /* artist row: gap 14, py 6, pl 6, pr 10, radius 8, hover card colour */
  .arow, .grow { display: flex; align-items: center; gap: 14px; padding: 6px 10px 6px 6px; border-radius: 8px; cursor: pointer; transition: background-color .24s ease-out; }
  .arow:hover:not(:has(.fb:hover, .fb:active)), .grow:hover { background: var(--card); transition-duration: .12s; }
  .arow:active:not(:has(.fb:active)), .grow:active { background: rgba(255, 255, 255, .08); transition-duration: .08s; }
  :global(html.compact) .arow, :global(html.compact) .grow { padding: 6px 4px; }
  .an { flex: 1; min-width: 0; font-size: var(--md); font-weight: 500; color: var(--text); }
  .an.pn { display: flex; flex-direction: column; gap: 2px; }
  .ph-h { font-size: var(--sm); font-weight: 400; color: var(--dim); font-family: var(--mono); }
  .gt { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  .g1 { font-size: var(--md); }
  .g2 { font-size: var(--sm); color: var(--dim); }
  .gn { font-size: var(--sm); color: var(--dim); }
  .pcov { flex: none; width: 44px; height: 44px; border-radius: 6px; overflow: hidden; display: grid; place-items: center; background: rgba(255, 255, 255, .06); }
  .pcov img { width: 100%; height: 100%; object-fit: cover; animation: fade-in .3s var(--ease) both; }
  /* lyric hits */
  .lyr { display: flex; flex-direction: column; gap: 2px; padding-bottom: 10px; }
  .lh { display: flex; align-items: center; gap: 8px; padding: 2px 10px 6px; font-size: var(--md); font-weight: 600; }
  .hist { display: flex; flex-direction: column; gap: 4px; }
  .stage { display: grid; }
  .slot { grid-area: 1 / 1; min-width: 0; }
  .ph { flex: none; width: 44px; height: 44px; border-radius: 6px; background: rgba(255, 255, 255, .08); display: grid; place-items: center; }
  .x { flex: none; width: 32px; height: 32px; border-radius: 8px; display: grid; place-items: center; transition: background-color .12s; }
  .x:hover { background: rgba(255, 255, 255, .08); }
  .all { display: flex; justify-content: center; padding-top: 12px; }
  .albums { display: flex; flex-direction: column; gap: 8px; min-width: 0; padding: 16px 0 10px 6px; }
  .foot { display: flex; flex-direction: column; gap: 4px; }
  .part { display: flex; flex-direction: column; gap: 8px; }
  .pt { font-size: var(--sm); color: var(--dim); }
</style>
