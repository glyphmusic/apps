<script lang="ts">
  import { tick } from "svelte";
  import { app } from "../state.svelte";
  import { getLang, t } from "../i18n.svelte";
  import { homeSections as home } from "../pages/home/sections.svelte";
  import { hasHiddenHomeReleases, restoreHomeReleases } from "../notifications.svelte";
  import HomePreview from "./HomePreview.svelte";
  import Icon from "../components/Icon.svelte";
  import Button from "../components/Button.svelte";
  import DragList from "./DragList.svelte";
  import Tog from "./Tog.svelte";

  const labels: Record<string, [string, string]> = {
    greeting: ["house", "home.greeting_label"],
    cards: ["library", "home.quick_access"],
    new_releases: ["disc-3", "sp.notify.releases"],
    mixes: ["sparkles", "taste.home.mixes"],
    personalized: ["repeat", "shelf.title"],
    recs: ["heart", "home.recs"],
    recent: ["history", "home.recent"],
    charts: ["chart-column", "discover.charts"],
    people: ["users", "discover.find"],
    trending: ["headphones", "home.trending"],
  };
  function title(id: string) {
    const block = home.blocks.get(id);
    if (!block) return t(labels[id][1]);
    const name = block.title;
    return (typeof name === "string" ? name : name?.[getLang()] ?? name?.en ?? Object.values(name ?? {})[0]) || block.id;
  }
  // On phones the greeting belongs to the fixed navigation header.
  const pinned = $derived(app.compact && home.order.includes("greeting"));
  const items = $derived(home.order.filter((id) => !pinned || id !== "greeting"));
  let width = $state(0);
  const narrow = $derived(width > 0 ? width < 470 : app.compact);
  const pitch = $derived(narrow ? 112 : 80);
  function move(from: number, to: number) {
    home.move(items[from], items[to]);
  }
  async function onkey(e: KeyboardEvent, i: number) {
    const next = e.key === "ArrowUp" ? i - 1 : e.key === "ArrowDown" ? i + 1
      : e.key === "Home" ? 0 : e.key === "End" ? items.length - 1 : null;
    if (next == null) return;
    e.preventDefault();
    e.stopPropagation();
    if (next < 0 || next >= items.length) return;
    const handle = e.currentTarget as HTMLElement;
    move(i, next);
    await tick();
    handle.focus({ preventScroll: true });
    handle.scrollIntoView({ block: "nearest" });
  }
</script>

{#snippet entry(id: string, i?: number)}
  {@const name = title(id)}
  {@const on = home.visible.includes(id)}
  <div class="entry" class:muted={!on} data-home-item={id}>
    {#if i != null}
      <span class="grip" data-drag-handle role="slider" tabindex="0" aria-label={name}
        aria-orientation="vertical" aria-valuenow={i + 1} aria-valuemin={1} aria-valuemax={items.length}
        onkeydown={(e) => onkey(e, i)}>
        <Icon name="grip-vertical" size={20} color="currentColor" />
      </span>
    {:else}
      <span class="fixed"></span>
    {/if}
    <div class="content">
      <div class="caption">
        <Icon name={labels[id]?.[0] ?? "puzzle"} size={19} color="currentColor" />
        <span class="label" title={name}>{name}</span>
      </div>
      <HomePreview {id} />
    </div>
    <span class="toggle" data-nodrag>
      <Tog {on} label={name} onchange={(value) => home.toggle(id, value)} />
    </span>
  </div>
{/snippet}

<div class="editor" class:narrow bind:clientWidth={width} data-part="home-settings">
  <div class="head">
    <h2>{t("home.customize")}</h2>
    <Button kind="text" disabled={!home.customized} onclick={() => home.reset()}>{t("profile.crop.reset")}</Button>
  </div>
  {#if app.compact}<p>{t("home.customize_hint")}</p>{/if}
  {#if pinned}<div style:height="{pitch}px">{@render entry("greeting")}</div>{/if}
  <DragList {items} {pitch} key={(id) => id} onmove={move} handleOnly={app.compact}>
    {#snippet row(id, i)}{@render entry(id, i)}{/snippet}
  </DragList>
  {#if home.order.includes("new_releases") && hasHiddenHomeReleases()}
    <div class="restore">
      <Button onclick={() => { home.toggle("new_releases", true); restoreHomeReleases(); }}>{t("home.restore_releases")}</Button>
    </div>
  {/if}
</div>

<style>
  .head, .entry, .grip, .toggle { display: flex; align-items: center; }
  .head { justify-content: space-between; gap: 8px; margin-bottom: 10px; }
  h2 { margin: 0; font-size: var(--md); font-weight: 600; }
  .head :global(.btn) { color: var(--dim); font-size: var(--sm); }
  .head :global(.btn:enabled) { color: var(--accent); }
  p { color: var(--dim); font-size: var(--sm); margin: 0 0 14px; line-height: 1.45; }
  .editor :global(.dl > .r) { background: transparent; }
  .entry { height: calc(100% - 6px); background: rgba(255,255,255,.045); border-radius: 10px; user-select: none; transition: background-color .15s; }
  @media (hover: hover) {
    .entry:hover { background: rgba(255,255,255,.075); }
  }
  :global(.r.lift) .entry { background: #303034; transition: none; }
  .grip, .fixed { flex: 0 0 36px; height: 100%; }
  :global(html.compact) .grip, :global(html.compact) .fixed { flex-basis: 44px; margin-left: -4px; }
  .grip { touch-action: none; justify-content: center; color: var(--dim); cursor: grab; border-radius: 8px; }
  .grip:active { cursor: grabbing; }
  .grip:hover, .grip:focus-visible { color: var(--accent); }
  .content, .caption { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; }
  .narrow .content { flex-direction: column; align-items: stretch; justify-content: center; gap: 7px; }
  .narrow .caption { flex: none; }
  .label { font-size: var(--sm); font-weight: 600; overflow-wrap: anywhere;
    display: -webkit-box; line-clamp: 2; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .muted .content { opacity: .58; }
  .muted .caption { color: var(--dim); }
  .toggle { padding: 0 14px 0 10px; }
  .toggle :global(.tog) { position: relative; }
  .toggle :global(.tog)::after { content: ""; position: absolute; inset: -12px -8px; }
  .restore { margin-top: 12px; }
  .restore :global(.btn) { white-space: normal; height: auto; min-height: 40px; }
</style>
