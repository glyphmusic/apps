<script lang="ts">
  import { liquid } from "../glass/glass.svelte";
  import { fade } from "svelte/transition";
  import { sections, type SongCredits, type Role } from "../api/song-credits";
  import { PROVIDER_NAME, type Track } from "../api/types";
  import { dialogFocus } from "../dialog-focus";
  import { t } from "../i18n.svelte";
  import Icon from "../components/Icon.svelte";
  import { app } from "../state.svelte";
  import { fx } from "../ui.svelte";
  import { drag, phone, sheetIn, sheetOut, shouldClose } from "./cstate.svelte";
  import CreditRow from "./CreditRow.svelte";

  let { track, credits }: { track: Track; credits: SongCredits } = $props();
  let pull = $state(0);
  let list: HTMLDivElement;
  const groups = $derived(Object.entries(sections).map(([key, roles]) => ({
    key,
    people: credits.people.map(p => ({
      ...p, roles: p.roles.filter(r => (roles as readonly Role[]).includes(r)),
    })).filter(p => p.roles.length),
  })));
  const artists = $derived(groups.find(group => group.key === "artists")?.people.map(p => p.name).join(" • "));
  const close = () => { phone.songCredits = null; };
  function open(name: string) {
    close();
    phone.npOpen = false;
    app.openArtistPage(name);
  }
  const gesture = {
    axis: "y" as const,
    move: (_: number, dy: number) => { pull = Math.max(0, dy); },
    end: (_: number, dy: number, _vx: number, vy: number) => {
      if (shouldClose(dy, vy)) close();
      else pull = 0;
    },
  };
</script>

<div class="dim" transition:fade={{ duration: fx.reduce ? 0 : 180 }} onclick={close} role="presentation"></div>
<div class="sheet" role="dialog" use:liquid={"panel"} aria-modal="true" aria-label={t("np.song_info")} tabindex="-1" use:dialogFocus
  onkeydown={(e) => { if (e.key === "Escape") { e.preventDefault(); close(); } }}
  style:transform="translateY({pull}px)" class:settle={!pull && !fx.reduce}
  in:sheetIn|global out:sheetOut|global={{ radius: true }}>
  <div class="header" use:drag={gesture}>
    <b class="trunc">{track.title}</b>
    <span class="trunc">{artists || track.artist}</span>
    <button aria-label={t("common.close")} onclick={close}><Icon name="x" size={18} /></button>
  </div>
  <div class="scroll list" bind:this={list} use:drag={{ ...gesture, onlyAtTop: () => list.scrollTop <= 0 }}>
    {#each groups as group (group.key)}
      {#if group.people.length}
        <h3>{t(`np.credits_${group.key}`)}</h3>
        {#each group.people as person (person.name)}
          <CreditRow {person} {open} />
        {/each}
      {/if}
    {/each}
    {#if credits.musicBrainz}
      <h3>{t("settings.sources")}</h3>
      <span class="source">{PROVIDER_NAME.musicbrainz}</span>
    {/if}
  </div>
</div>

<style>
  .dim { position: fixed; inset: 0; z-index: 64; background: rgba(0, 0, 0, .62); }
  .sheet { position: fixed; inset: auto 0 0; z-index: 65; max-width: var(--sheet-max); margin: auto; max-height: 88%; display: flex; flex-direction: column; background: #171719; border-radius: var(--corner-lg) var(--corner-lg) 0 0; padding-bottom: var(--safe-bottom, env(safe-area-inset-bottom)); overflow: hidden; }
  .sheet.settle { transition: transform .22s var(--ease); }
  .header { position: relative; flex: none; padding: 20px 52px 6px; display: flex; flex-direction: column; text-align: center; gap: 4px; touch-action: none; font-size: var(--sm); color: var(--dim); }
  .header b { font-size: calc(16px * var(--k)); color: var(--text); }
  .header button { position: absolute; right: 8px; top: 18px; width: 40px; height: 40px; display: grid; place-items: center; }
  .header button:active { opacity: .6; }
  .list { min-height: 0; padding: 0 18px 24px; }
  h3 { margin: 20px 0 6px; font-size: calc(17px * var(--k)); }
  .source { color: var(--dim); font-size: var(--sm); }
</style>
