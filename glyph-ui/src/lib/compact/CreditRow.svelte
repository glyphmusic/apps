<script lang="ts">
  import type { Credit } from "../api/song-credits";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import { t } from "../i18n.svelte";
  import FollowButton from "../pages/lists/FollowButton.svelte";

  let { person, open, preview = false }: {
    person: Credit;
    open: (name: string) => void;
    preview?: boolean;
  } = $props();
  const artist = $derived(person.roles.includes("main") || person.roles.includes("featured"));
  const roles = $derived(person.roles.map(role => t(`np.role_${role}`)).join(" • "));
</script>

<div class="row" class:preview>
  {#snippet label()}
    <span class="portrait"><ArtistAvatar name={person.portraitName || person.name} size={42} initials /></span>
    <span class="text">
      <span class="name" class:trunc={preview}>{person.name}</span>
      <span class="roles" class:trunc={preview && person.roles.length > 1}>{roles}</span>
    </span>
  {/snippet}
  {#if artist}
    <button class="label" onclick={() => open(person.name)}>{@render label()}</button>
    <FollowButton name={person.name} h={32} />
  {:else}
    <div class="label">{@render label()}</div>
  {/if}
</div>

<style>
  .row { display: flex; align-items: center; gap: 10px; }
  .label { flex: 1; min-width: 0; display: flex; align-items: center; gap: 12px; padding: 10px 0; text-align: left; }
  .portrait { flex: none; display: grid; width: 42px; height: 42px; border-radius: 50%; overflow: hidden; }
  .text { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 3px; overflow-wrap: anywhere; }
  button.label:active { opacity: .7; }
  .name { font-size: calc(15px * var(--k)); font-weight: 500; color: var(--text); }
  .roles { font-size: calc(12.5px * var(--k)); line-height: 1.4; color: var(--dim); }
  .preview .name { color: #fff; }
  .preview .roles { color: rgba(255, 255, 255, .64); }
  @media (max-width: 360px) {
    .row, .label { gap: 8px; }
  }
</style>
