<script lang="ts">
  // views.rs section + section_head: the title (18 px icon, lg semibold)
  // sits close above its content (gap 10); "Show all" (text button, sm
  // medium) at the right end.
  import type { Snippet } from "svelte";
  import SectionTitle from "../../components/SectionTitle.svelte";
  import Button from "../../components/Button.svelte";
  import { t } from "../../i18n.svelte";
  let { section, icon, title, accent, more, moreLabel, children }: { section?: string; icon: string; title: string; accent?: string; more?: () => void; moreLabel?: string; children: Snippet } = $props();
</script>

<section class="sec" data-part="home-section" data-section={section}>
  <SectionTitle {title} {accent}>
    {#if more}<span class="all"><Button kind="text" onclick={more}>{moreLabel ?? t("home.show_all")}</Button></span>{/if}
  </SectionTitle>
  {@render children()}
</section>

<style>
  /* The title comes in a moment before its cards (.rise-list). */
  .sec > :global(:first-child) { animation: rise-in .32s var(--ease) backwards; }
  .sec { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  /* No icon in front of the title, so the title is bigger (lg + 4 px). */
  .sec :global(h2.sec) { font-size: calc(var(--lg) + 4px * var(--k)); font-weight: 700; }
  .all { display: contents; }
  .all :global(.btn) { font-size: var(--sm); font-weight: 500; }
</style>
