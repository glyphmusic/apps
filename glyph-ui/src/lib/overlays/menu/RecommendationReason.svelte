<script lang="ts">
  import { backend } from "../../api/backend";
  import { trackKey, type Track } from "../../api/types";
  import { t, tf } from "../../i18n.svelte";
  import { shelfReason } from "../../pages/home/shelves";
  import { app } from "../../state.svelte";

  type Detail = { reason: string; because_of?: string[] };
  let { song }: { song: Track } = $props();
  let detail = $state<Detail | null>(null);
  $effect(() => {
    let closed = false;
    detail = null;
    backend().call<Detail | null>("taste_reason", { track: song })
      .then(data => { if (!closed) detail = data; }).catch(() => {});
    return () => { closed = true; };
  });

  const text = $derived.by(() => {
    const key = trackKey(song);
    const matches = (track: Track) => trackKey(track) === key;
    const until = app.library.snoozed_tracks?.[key];
    if (until && until * 1000 > Date.now()) {
      return tf("taste.break.until", { date: new Date(until * 1000).toLocaleDateString() });
    }
    const shelf = shelfReason(song);

    const reason = detail?.reason;
    const artists = [...new Set(detail?.because_of ?? [])].slice(0, 2).join(", ");
    const lead = reason === "collab" ? t("taste.why.collab")
      : reason === "genre_bridge" ? t("taste.why.genre")
      : reason === "session_vibe" || reason === "mood_match" ? t("taste.mix.intent_pill")
      : reason === "comfort" ? t("taste.intent.mode.comfort")
      : reason === "discovery" ? t("taste.intent.mode.discovery")
      : reason === "vibe_reset" ? t("taste.intent.mode.vibe_reset")
      : "";
    if (artists) {
      const via = reason === "collab" || reason === "comfort" || reason === "vibe_reset"
        ? tf("taste.collab.because", { artists })
        : tf("taste.why.similar", { artists });
      return [lead, via].filter(Boolean).join(" · ");
    }
    if (shelf) return t(shelf);
    if (lead) return lead;
    if (reason === "drift") return t("taste.why.drift");
    const mix = app.home.mixes?.find(m => m.tracks.some(matches)) ?? app.search.mixes?.find(m => m.tracks.some(matches));
    if (mix) return mix.title;
    if (app.home.recs.some(matches)) return t("taste.why.home");
    return "";
  });
</script>

{#if text}
  <div class="explanation" role="note">
    <strong>{app.isSnoozed(song) ? t("ctx.recommend") : t("taste.why.title")}</strong>
    <div>{text}</div>
  </div>
{/if}

<style>
  .explanation { color: var(--dim); padding: 6px var(--mi-px, 10px) 9px; font-size: var(--sm); line-height: 1.4; overflow-wrap: anywhere; }
  strong { display: block; color: var(--text); font-weight: 600; margin-bottom: 2px; }
</style>
