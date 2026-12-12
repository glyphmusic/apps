<script lang="ts">
  import { app } from "../../state.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { splitArtists, trackKey, type Profile, type Track } from "../../api/types";
  import { isUnavailable } from "../../unavailable.svelte";
  import { openInvite } from "../../collab.svelte";
  import { uniqBy } from "../../fmt";
  import Button from "../../components/Button.svelte";
  import SectionTitle from "../../components/SectionTitle.svelte";
  import { artistKey } from "../home/shelves";

  let { profile }: { profile: Profile } = $props();
  const hidden = $derived(new Set((app.library.hidden_artists ?? []).map((a) => a.trim().toLowerCase())));
  const allowed = (track: Track) => app.allowed(track) && !app.isSnoozed(track) && !app.isDislikedTrack(track)
    && !isUnavailable(track) && !splitArtists(track.artist).some((a) => hidden.has(a.toLowerCase()));
  const theirs = $derived(uniqBy(profile.top_tracks.filter(allowed), trackKey).slice(0, 20));
  const mine = $derived(uniqBy([
    ...(app.library.home_top?.songs ?? []).map((s) => s.track),
    ...app.library.liked.slice(0, 60),
  ].filter(allowed), trackKey).slice(0, 20));
  const artist = (track: Track) => artistKey(track.artist);
  const a = $derived(new Set(mine.map(artist)));
  const b = $derived(new Set(theirs.map(artist)));
  const common = $derived([...a].filter((key) => b.has(key)));
  const overlap = $derived(Math.round(100 * common.length / Math.max(1, new Set([...a, ...b]).size)));
  const title = $derived(t("match.title") + " · @" + profile.handle);
  const tracks = $derived.by(() => {
    const rank = (tracks: Track[]) => tracks.slice().sort((x, y) => Number(common.includes(artist(y))) - Number(common.includes(artist(x))));
    const left = rank(mine), right = rank(theirs);
    const mix: Track[] = [];
    for (let i = 0; i < Math.max(left.length, right.length); i++) {
      if (right[i]) mix.push(right[i]);
      if (left[i]) mix.push(left[i]);
    }
    return uniqBy(mix, trackKey);
  });
  const saved = $derived(app.savedMixPlaylist(title, tracks));
  let saving = $state(false);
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

{#if mine.length && theirs.length}
  <section>
    <SectionTitle icon="heart" title={t("match.title")} />
    <div class="match">
      <div class="measure">
        <strong>{overlap}%</strong>
        <div>
          <div>{tf("match.common", { n: common.length })}</div>
          <div class="detail">{t("match.method")}</div>
        </div>
      </div>
      <div class="actions">
        <Button icon="list-music" onclick={() => app.openSection({ title, icon: "heart", tracks })}>{t("match.listen")}</Button>
        {#if saved}
          <Button icon="user-plus" onclick={() => openInvite(saved!.id)}>{t("collab.invite_short")}</Button>
        {:else}
          <Button icon="list-plus" disabled={saving} onclick={save}>{t("taste.mix.save_playlist")}</Button>
        {/if}
      </div>
    </div>
  </section>
{/if}

<style>
  .match, .measure, .actions { display: flex; align-items: center; gap: 12px; }
  .match { justify-content: space-between; flex-wrap: wrap; border-radius: 12px; padding: 14px; margin-top: 10px;
    background: var(--hover); font-size: var(--sm); }
  strong { color: var(--accent); font-size: calc(26px * var(--k)); }
  .detail { color: var(--dim); font-size: var(--xs); margin-top: 3px; }
  .actions { flex-wrap: wrap; gap: 8px; }
</style>
