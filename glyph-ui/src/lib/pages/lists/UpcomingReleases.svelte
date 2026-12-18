<script lang="ts">
  import { fade } from "svelte/transition";
  import type { Release } from "../../api/types";
  import Cover from "../../components/Cover.svelte";
  import Icon from "../../components/Icon.svelte";
  import SectionTitle from "../../components/SectionTitle.svelte";
  import { t } from "../../i18n.svelte";
  import { hasReminder, releaseDate, toggleReminder } from "../../release-reminders.svelte";
  import { fx, press, tip } from "../../ui.svelte";

  let { releases, showArtist = false }: {
    releases: (Release & { date: string })[];
    showArtist?: boolean;
  } = $props();
</script>

{#if releases.length}
  <section class="upcoming" data-part="artist-upcoming" in:fade={{ duration: fx.reduce ? 0 : 180 }}>
    <SectionTitle title={t("artist.upcoming")} />
    {#each releases as r (r.id)}
      {@const on = hasReminder(r.id)}
      {@const action = t(on ? "artist.reminder_cancel" : "artist.remind")}
      <div class="release">
        {#if r.cover_url}
          <Cover size={60} radius={8} track={{ id: r.id, source: "deezer", title: r.title, artist: r.artist, album: r.title, cover_url: r.cover_url }} />
        {:else}
          <span class="calendar" aria-hidden="true"><Icon name="calendar" size={28} /></span>
        {/if}
        <div class="info">
          <time datetime={r.date}>{releaseDate(r.date)}</time>
          <span class="title" use:tip={r.title}>{r.title}</span>
          <span class="meta trunc">{showArtist ? r.artist : t(`album.kind.${r.kind}`)}</span>
        </div>
        <button type="button" class:on aria-pressed={on} aria-label="{action} · {r.title}"
          use:press use:tip={action} onclick={() => toggleReminder(r)}>
          <Icon name={on ? "check" : "bell"} size={17} />
          <span class="label" aria-hidden="true">
            <span class:hidden={on}>{t("artist.remind")}</span>
            <span class:hidden={!on}>{t("artist.reminder_on")}</span>
          </span>
        </button>
      </div>
    {/each}
  </section>
{/if}

<style>
  .upcoming { container-type: inline-size; display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .release { display: flex; align-items: center; gap: 12px; padding: 10px; border-radius: var(--corner-md, 12px); background: var(--hover); }
  .calendar { flex: none; width: 60px; height: 60px; display: grid; place-items: center; border-radius: var(--corner-control, 8px); background: var(--active); color: var(--dim); }
  .info { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  time { font-size: var(--sm); color: var(--accent); font-weight: 600; }
  .title { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; color: var(--text); font-size: var(--md); font-weight: 600; }
  .meta { font-size: var(--sm); color: var(--dim); }
  button { flex: none; display: inline-flex; gap: 7px; align-items: center; justify-content: center; height: 40px; padding: 0 14px; border-radius: var(--corner-control, 10px); background: var(--active); color: var(--text); font-size: var(--sm); font-weight: 600; transition: background-color .15s, color .15s, transform .2s var(--ease-spring); }
  button.on { color: var(--accent); }
  .label { display: grid; }
  .label span { grid-area: 1 / 1; transition: opacity .15s; }
  .hidden { opacity: 0; }
  button:hover { background: var(--ghost); }
  button:focus-visible { outline: 2px solid var(--text); outline-offset: 2px; }
  button:global(.pressing) { transform: scale(.94); }
  @container (max-width: 420px) {
    button { width: 40px; padding: 0; }
    .label { display: none; }
  }
  @media (prefers-reduced-motion: reduce) {
    button, .label span { transition: none; }
    button:global(.pressing) { transform: none; }
  }
</style>
