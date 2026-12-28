<script lang="ts">
  import { artistLine, watchArtists } from "../../state/track-artists.svelte";
  import { app } from "../../state.svelte";
  import { t } from "../../i18n.svelte";
  import { sound, soundProfile, clearSound, audioSimilarity } from "../../audio-intelligence.svelte";
  import { eligible, libraryPool } from "../../smart-library.svelte";
  import Button from "../../components/Button.svelte";
  import SectionTitle from "../../components/SectionTitle.svelte";
  import ChartButton from "../share/ChartButton.svelte";
  import type { ChartCard } from "../share/chart-card";

  const pool = $derived(libraryPool().filter(eligible()).filter((tr) => soundProfile(tr)));
  const current = $derived(app.player.current);
  const recent = $derived(app.library.recent.flatMap((r) => r.kind === "song" ? [r.track] : []).find((tr) => soundProfile(tr) && app.allowed(tr)));
  const song = $derived(current && soundProfile(current) && app.allowed(current) ? current : recent ?? pool[0]);
  const data = $derived(soundProfile(song));
  const similar = $derived(song ? pool.filter((tr) => tr.id !== song.id || tr.source !== song.source)
    .map((tr) => ({ tr, score: audioSimilarity(song, tr) ?? 0 })).sort((a, b) => b.score - a.score)
    .slice(0, 25).map((r) => r.tr) : []);
  const metrics = $derived(data ? [
    [t("taste.intent.energy"), data.vector[16]], [t("sound.dynamics"), data.vector[17]],
    [t("sound.bass"), data.bass], [t("sound.percussion"), data.percussion],
    [t("sound.voice"), data.vocal],
  ] as const : []);
  function card(): ChartCard {
    return { title: song.title, sub: artistLine(song), chart: { kind: "bars", rows: metrics.map(([name, share]) => ({ name, share })) } };
  }
</script>

{#if sound.enabled}
  <section>
    <SectionTitle icon="activity" title={t("sound.title")}>
      {#if song && data}<ChartButton {card} />{/if}
    </SectionTitle>
    <div class="sound">
      {#if song && data}
        <div class="row"><strong class="trunc" use:watchArtists={song}>{song.title} · {artistLine(song)}</strong>
          {#if data.vector[19]}<b>≈ {Math.round(data.vector[19] * 200)} BPM</b>{/if}
        </div>
        <div class="bars" aria-hidden="true">
          {#each data.vector.slice(0, 16) as band}
            <i style:height={Math.max(3, band * 100) + "%"}></i>
          {/each}
        </div>
        <div class="metrics">
          {#each metrics as [label, value]}
            <span>{label} <strong>{Math.round(value * 100)}%</strong></span>
          {/each}
        </div>
      {/if}
      <p>{t("sound.info")}</p>
      <div class="actions">
        {#if sound.collecting}<span>{t("sound.collecting")}</span>{/if}
        {#if similar.length}
          <Button icon="music-2" onclick={() => app.openSection({ title: t("sound.similar"), icon: "activity", subtitle: song.title, tracks: similar, canSavePlaylist: true })}>{t("sound.similar")}</Button>
        {/if}
        {#if data}
          <Button kind="text" onclick={() => app.ask({ title: t("sound.clear"), body: t("sound.info"), danger: true, ok: t("list.delete.confirm.ok"), run: clearSound })}>{t("sound.clear")}</Button>
        {/if}
      </div>
    </div>
  </section>
{/if}

<style>
  .sound { padding: 16px; border-radius: 14px; background: var(--surface, #ffffff08); color: var(--dim); font-size: var(--sm); }
  .row, .metrics, .actions, .bars { display: flex; align-items: center; gap: 12px; }
  .metrics, .actions { flex-wrap: wrap; }
  .metrics { gap: 6px 20px; }
  .row { justify-content: space-between; font-size: var(--md); }
  .bars { height: 56px; gap: 4px; align-items: flex-end; margin: 8px 0 12px; }
  i { flex: 1; background: var(--accent); opacity: .8; border-radius: 3px; }
  strong { color: var(--text); }
  b { color: var(--accent); white-space: nowrap; }
  p { line-height: 1.5; margin: 8px 0 0; }
  .actions:not(:empty) { margin-top: 12px; }
</style>
