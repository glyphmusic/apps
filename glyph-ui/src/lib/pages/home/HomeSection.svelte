<script lang="ts">
  // views.rs section + section_head: the title (18 px icon, lg semibold)
  // sits close above its content (gap 10); "Show all" (text button, sm
  // medium) at the right end.
  import type { Snippet } from "svelte";
  import SectionTitle from "../../components/SectionTitle.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import Icon from "../../components/Icon.svelte";
  import Select from "../../settings/Select.svelte";
  import Button from "../../components/Button.svelte";
  import { t } from "../../i18n.svelte";
  type Picker = {
    value: string;
    options: { value: string; label: string; icon?: string }[];
    onpick: (key: string) => void;
  };
  let { section, icon, title, accent, picker, loadingPicker = false, more, moreLabel, actions, children }: {
    section?: string; icon: string; title: string; accent?: string; picker?: Picker; loadingPicker?: boolean;
    more?: () => void; moreLabel?: string; actions?: Snippet; children: Snippet;
  } = $props();
</script>

<section class="sec" data-part="home-section" data-section={section}>
  {#snippet choice()}
    {#if loadingPicker}
      <div class="placeholder"><Skeleton w="100%" h={16} id="choice-{section}" /></div>
    {:else if picker}
      <Select heading {...picker} />
    {/if}
  {/snippet}
  <SectionTitle {title} {accent} suffix={picker || loadingPicker ? choice : undefined}>
    {@render actions?.()}
    {#if more}
      <span class="all" class:compactable={!!picker}>
        <Button kind="text" onclick={more}>
          <span class="caption">{moreLabel ?? t("home.show_all")}</span>
          {#if picker}<span class="short"><Icon name={moreLabel ? "arrow-up" : "arrow-right"} size={16} color="currentColor" /></span>{/if}
        </Button>
      </span>
    {/if}
  </SectionTitle>
  {@render children()}
</section>

<style>
  /* The title comes in a moment before its cards (.rise-list). */
  .sec > :global(:first-child) { animation: rise-in .32s var(--ease) backwards; }
  .sec { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  /* No icon in front of the title, so the title is bigger (lg + 4 px). */
  .sec :global(h2.sec) { font-size: calc(var(--lg) + 4px * var(--k)); font-weight: 700; }
  .sec:is([data-section="people"], [data-section="community_played"]) > :global(.row) { min-height: 34px; }
  :global(html.compact) .sec:is([data-section="people"], [data-section="community_played"]) > :global(.row) { min-height: 40px; }
  .placeholder { display: flex; align-items: center; min-height: 34px; width: 120px; min-width: 0; }
  .short { display: none; }
  :global(html.compact) .sec :global(h2.selectable) { font-size: calc(19px * var(--k)); }
  @media (max-width: 355px) {
    :global(html.compact) .sec :global(h2.selectable) { font-size: calc(17px * var(--k)); }
  }
  @media (max-width: 460px) {
    .sec[data-section="people"] :global(h2.selectable) { flex-direction: column; align-items: flex-start; }
    .sec[data-section="people"] :global(h2.selectable > span) { max-width: 100%; }
  }
  :global(html.compact) .compactable .caption { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  :global(html.compact) .short { display: flex; }
  :global(html.compact) .compactable :global(.btn) { justify-content: center; width: 40px; height: 40px; }
  .all { display: contents; }
  .all :global(.btn) { font-size: var(--sm); font-weight: 500; }
</style>
