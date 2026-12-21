<script lang="ts">
  import { backend } from "../../api/backend";
  import ArtistAvatar from "../../components/ArtistAvatar.svelte";
  import Icon from "../../components/Icon.svelte";
  import { t, tf } from "../../i18n.svelte";
  import { app } from "../../state.svelte";
  import DetailDialog from "./DetailDialog.svelte";

  let { details: initial }: { details: NonNullable<typeof app.artistAbout> } = $props();
  // A user can open the dialog from cached links before the bio arrives.
  const details = $derived.by(() => {
    const info = app.artists[initial.name.toLowerCase()]?.info;
    return {
      name: initial.name,
      bio: info?.bio?.trim() || initial.bio,
      tags: info?.tags?.filter(tag => tag.trim()).slice(0, 5) ?? initial.tags,
      links: info?.links?.filter(link => link.url?.trim()) ?? initial.links,
    };
  });
  const title = $derived(tf("artist.about_name", { name: details.name }));
  function close() { app.artistAbout = null; }
</script>

<DetailDialog {title} {close} initial=".content">
  {#snippet leading()}<ArtistAvatar name={details.name} size={40} />{/snippet}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (the scroll region needs keyboard focus even without links) -->
  <div class="content scroll" role="region" aria-label={t("artist.about")} tabindex="0">
    {#if details.tags.length}
      <div class="tags">
        {#each details.tags as tag}<span>{tag}</span>{/each}
      </div>
    {/if}
    {#if details.bio}<p>{details.bio}</p>{/if}
    {#if details.links.length}
      <div class="links">
        {#each details.links as link}
          <button onclick={() => backend().call("open_url", { url: link.url }).catch(() => {})}>
            {link.label || link.url}<Icon name="external-link" size={14} />
          </button>
        {/each}
      </div>
    {/if}
  </div>
</DetailDialog>

<style>
  .content { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 0 20px 20px; }
  .content > * + * { margin-top: 16px; }
  p { margin: 0; font-size: var(--md); line-height: 1.6; color: rgba(255,255,255,.85); white-space: pre-line; user-select: text; }
  .tags, .links { display: flex; flex-wrap: wrap; gap: 6px; }
  .tags span { padding: 4px 9px; border-radius: 6px; background: var(--hover); font-size: var(--xs); color: var(--dim); }
  .links button { display: inline-flex; align-items: center; gap: 6px; padding: 0 12px; min-height: 34px; border-radius: 8px; background: var(--hover); color: var(--text); font-size: var(--sm); font-weight: 550; transition: background-color .12s, transform .14s var(--ease); }
  .links button:hover { background: var(--active); }
  .links button:active { transform: scale(.96); }
  :global(.mobile) .links button { min-height: 42px; }
</style>
