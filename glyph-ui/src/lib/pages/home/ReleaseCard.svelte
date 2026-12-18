<script lang="ts">
  // views.rs new_releases_row: release card (cover 176 radius 8, title md
  // medium, artist link, mono 11 faint "SINGLE · 2026-10-12"); click opens
  // the release's song list, right click = album menu. On hover, left of the
  // play button: save to / remove from the library (heart, as on the album page).
  import ArtistHoverLink from "../../components/ArtistHoverLink.svelte";
  import Cover from "../../components/Cover.svelte";
  import CardPlay from "./CardPlay.svelte";
  import CardSave from "./CardSave.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { primaryArtist, type ListKey, type Release, type Track } from "../../api/types";
  let { release }: { release: Release } = $props();
  /** `Release::cover_track`: a stand-in song that carries the cover. */
  const seed = $derived<Track>({ id: release.id, source: "deezer", title: release.title, artist: release.artist, album: release.title, cover_url: release.cover_url ?? undefined });
  const label = $derived.by(() => {
    const kind = t(`album.kind.${release.kind}`);
    return release.date ? `${kind} · ${release.date}` : kind;
  });
  const here = $derived.by(() => {
    const cur = app.player.current;
    return !!cur && primaryArtist(cur.artist) === primaryArtist(release.artist) && (cur.album === release.title || app.queue.context === release.title);
  });
  const open = () => app.openAlbum(release.title, release.artist, [], seed, { kind: release.kind, tracks: release.tracks });
  const list = $derived<ListKey>({ kind: "album", title: release.title, artist: release.artist, tracks: [seed] });
  const saved = $derived(app.isSavedAlbum(list));
  function menu(e: MouseEvent) {
    e.preventDefault(); e.stopPropagation();
    app.openCtx({ x: e.clientX, y: e.clientY, track: null, list, release: { artist: release.artist, title: release.title } });
  }
  function artistMenu(e: MouseEvent) { e.preventDefault(); e.stopPropagation(); app.openCtx({ x: e.clientX, y: e.clientY, track: null, artist: primaryArtist(release.artist) }); }
</script>

<div data-part="release-card" class="card" onclick={open} oncontextmenu={menu} onkeydown={(e) => e.key === "Enter" && open()} role="button" tabindex="-1">
  <div data-part="card-art" class="art">
    <Cover track={seed} size={176} radius={8} />
    <CardSave on={saved} onclick={() => app.toggleSaveAlbum(list)} label={t(saved ? "ctx.unsave" : "ctx.save")} />
    <CardPlay {here} onplay={() => app.playAlbum(release.title, release.artist)} />
  </div>
  <div data-part="card-title" class="t trunc">{release.title}</div>
  <div data-part="card-subtitle" class="a">
    <ArtistHoverLink name={release.artist} track={seed} trunc delay={300} oncontextmenu={artistMenu} />
  </div>
  <div class="k mono">{label}</div>
</div>

<style>
  .card { flex: none; width: 192px; padding: 8px; border-radius: var(--corner-md); display: flex; flex-direction: column; gap: 2px; cursor: pointer; transition: background-color .24s ease-out; }
  .card:hover { background: rgba(255, 255, 255, .05); transition-duration: .12s; }
  .art { position: relative; width: 176px; height: 176px; }
  .t { padding-top: 3px; font-size: var(--md); font-weight: 500; color: var(--text); }
  .a { display: flex; min-width: 0; font-size: var(--sm); color: var(--dim); }
  .k { font-size: calc(11.5px * var(--k)); color: var(--faint); }
</style>
