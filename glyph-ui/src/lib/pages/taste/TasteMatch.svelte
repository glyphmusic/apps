<script lang="ts">
  import { app } from "../../state.svelte";
  import { getLang, t, tf } from "../../i18n.svelte";
  import { splitArtists, trackKey, type Profile, type TasteProfile, type Track } from "../../api/types";
  import { isUnavailable } from "../../unavailable.svelte";
  import { openInvite } from "../../collab.svelte";
  import { uniqBy } from "../../fmt";
  import Icon from "../../components/Icon.svelte";
  import { tip } from "../../ui.svelte";
  import ShareMatch from "./ShareMatch.svelte";
  import Button from "../../components/Button.svelte";
  import SectionTitle from "../../components/SectionTitle.svelte";
  import { backend } from "../../api/backend";
  import type { StatsSummary } from "../stats/types";
  import { matchTracks } from "../../taste-match";

  let { profile }: { profile: Profile } = $props();
  const hidden = $derived(new Set((app.library.hidden_artists ?? []).map((a) => a.trim().toLowerCase())));
  const allowed = (track: Track) => app.allowed(track) && !app.isSnoozed(track) && !app.isDislikedTrack(track)
    && !isUnavailable(track) && !splitArtists(track.artist).some((a) => hidden.has(a.toLowerCase()));
  const theirs = $derived(uniqBy(profile.top_tracks.filter(allowed), trackKey).slice(0, 20));
  let stats = $state.raw<StatsSummary | null>(null);
  let taste = $state.raw<TasteProfile | null>(null);
  const listening = $derived(uniqBy([
    ...(stats?.top_tracks ?? []).map((s) => s.track),
    ...(app.library.home_top?.songs ?? []).map((s) => s.track),
    ...app.library.liked,
    ...app.library.recent.flatMap((item) => item.kind === "song" ? [item.track] : []),
  ].filter(allowed), trackKey));
  const artists = $derived([
    ...(stats?.top_artists ?? []),
    ...(app.library.home_top?.artists ?? []),
    ...(taste?.liked_artists ?? []),
  ].map((a) => a.name).filter((name) => !hidden.has(name.trim().toLowerCase())));
  let ready = $state(false);
  $effect(() => {
    let active = true;
    Promise.all([
      backend().call<TasteProfile>("taste_profile").catch(() => null),
      backend().call<StatsSummary | null>("stats_summary", { range: "all" }).catch(() => null),
    ]).then(([value, summary]) => {
      if (!active) return;
      taste = value;
      stats = summary;
      ready = true;
    });
    return () => { active = false; };
  });
  const known = $derived.by(() => {
    const keys = new Set([...listening, ...app.library.downloads].map(trackKey));
    for (const list of app.library.playlists) for (const track of list.tracks) keys.add(trackKey(track));
    return keys;
  });
  // Use public songs as a local fallback when no shared taste summary is available.
  const selection = $derived(matchTracks(listening, artists, theirs, taste, known));
  const percent = $derived(profile.match_percent ?? selection.percent);
  const canMix = $derived(ready && listening.length > 0 && theirs.length > 0);
  const score = $derived(new Intl.NumberFormat(getLang(), { style: "percent" }).format(percent / 100));
  const tracks = $derived(selection.tracks);
  const title = $derived(t("match.title") + " · @" + profile.handle);
  const discover = $derived(tf("match.discover", { handle: profile.handle }));
  const saved = $derived(app.savedMixPlaylist(title, tracks));
  let saving = $state(false);
  let share = $state<ShareMatch>();
  const more = $derived([
    ...(app.account?.handle ? [{ icon: "share-2", label: t("share.title"), run: () => share?.preview() }] : []),
    ...(canMix && selection.discoveries.length ? [{ icon: "sparkles", label: discover,
      run: () => app.openSection({ title: discover, icon: "sparkles", tracks: selection.discoveries }) }] : []),
  ]);
  const actions = $derived(!canMix ? [] : [
    { icon: "list-music", label: t("match.listen"), run: () => app.openSection({ title, icon: "heart", tracks }) },
    saved
      ? { icon: "users", label: t("collab.invite_short"), run: () => openInvite(saved!.id) }
      : { icon: "list-plus", label: t("taste.mix.save_playlist"), run: save },
  ]);
  async function save() {
    if (saving || saved) return;
    saving = true;
    try {
      await app.createPlaylist(title, tracks);
      app.toast(t("taste.mix.saved_playlist"), "ok");
    } catch { app.toast(t("collab.failed"), "info"); }
    finally { saving = false; }
  }
</script>

{#if profile.match_percent != null || canMix}
  <section class="match">
    <div class="measure">
      <SectionTitle icon="heart" title={t("match.title")} />
      {#if !app.compact}<strong>{score}</strong>{/if}
      {#key profile.handle + ":" + percent}
        <ShareMatch bind:this={share} {profile} {score} {percent} />
      {/key}
    </div>
    <div class="actions" class:mobile={app.compact}>
      {#if app.compact}
        <strong>{score}</strong>
        {#if actions.length || more.length}
          <Button icon="chevron-down" disabled={saving} onclick={(e) => app.openActions(e, title, [...actions, ...more])}>{t("sp.group.options")}</Button>
        {/if}
      {:else}
        {#each actions as action}
          <Button icon={action.icon} disabled={saving && action.run === save} onclick={action.run}>{action.label}</Button>
        {/each}
        {#if more.length}
          <button class="more" aria-label={t("ctl.more") + " · " + title} use:tip={t("ctl.more")}
            aria-haspopup="menu" onclick={(e) => app.openActions(e, title, more)}>
            <Icon name="ellipsis-vertical" size={18} />
          </button>
        {/if}
      {/if}
    </div>
  </section>
{/if}

<style>
  .match, .measure, .actions { display: flex; align-items: center; gap: 12px; }
  .match { justify-content: space-between; flex-wrap: wrap; border-radius: var(--corner-md); background: var(--hover); padding: 14px 16px; }
  .more { flex: none; display: grid; place-items: center; width: 32px; height: 32px; border-radius: var(--corner-control); }
  .more:hover, .more:focus-visible { background: var(--active); }
  strong { color: var(--accent); font-size: calc(23px * var(--k)); white-space: nowrap; letter-spacing: -.03em; }
  .actions { margin-inline-start: auto; justify-content: flex-end; flex-wrap: wrap; gap: 8px; max-width: 100%; }
  .actions.mobile { width: 100%; justify-content: space-between; }
  .actions :global(.btn) { white-space: normal; max-width: 100%; overflow-wrap: anywhere; min-height: 32px; height: auto; padding-block: 6px; }
</style>
