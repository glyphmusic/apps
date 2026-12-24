<script lang="ts">
  // compact.rs tab_bar: Home / Search / Library, h 50, 22 px icons, 10 px
  // labels; active in text colour (medium), the rest faint.
  import { dragThumb } from "../glass/drag";
  import { musicIcons, musicTabs } from "../glass/music";
  import { liquid } from "../glass/glass.svelte";
  import { rustWidget } from "../glass/widgets.svelte";
  import Icon from "../components/Icon.svelte";
  import { app, type View } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { press, holdMenu } from "../ui.svelte";
  import { arrange, layout } from "../layout.svelte";
  // The WebGPU bar draws its own icons, font and colour. They match the music
  // layout only, so the app's tabs keep their DOM labels on the glass.
  // vertical: the side rail of the landscape phone layout (big icon + label per row).
  let { vertical = false, music = false, onsearch }: { vertical?: boolean; music?: boolean; onsearch?: () => void } = $props();
  const ALL = {
    home: { view: "home" as View, icon: "house", label: "nav.home" },
    search: { view: "search" as View, icon: "search", label: "nav.search" },
    library: { view: "library" as View, icon: "library", label: "nav.library" },
  };
  // Plugin looks can put the tabs in order or hide some (never all).
  const tabs = $derived(music
    ? musicTabs.map(view => ({ view, icon: musicIcons[view], label: "nav." + view }))
    : arrange(["home", "search", "library"] as const, layout.areas.tabs, true).map((k) => ALL[k]));
  // Hold (or right-click) the Library tab: the same "create" menu as the + in the Library header.
  function createMenu(e: MouseEvent) { e.preventDefault(); app.closeMenus(); app.controlMenu = { menu: "create", x: e.clientX, y: e.clientY }; }
  const menuFor = (v: View) => (v === "library" ? createMenu : undefined);
  function go(v: View) { app.settingsOpen = false; if (v === "search") onsearch?.(); if (app.view === v) { document.getElementById("main-scroll")?.scrollTo({ top: 0, behavior: "smooth" }); return; } app.navigate(v); }
</script>

<nav class="tabs" class:music class:vertical data-no-longpress data-part="tab-bar" style:--count={tabs.length} use:liquid use:dragThumb
  use:rustWidget={() => music && !vertical && !app.settingsOpen && tabs.some(tab => tab.view === app.view)
    && { kind: "tabs", value: tabs.findIndex(tab => tab.view === app.view), labels: tabs.map(tab => t(tab.label)), views: tabs.map(tab => tab.view) }}>
  {#if !vertical && !app.settingsOpen && tabs.some(tab => tab.view === app.view)}
    <span class="drop" aria-hidden="true" style:--index={tabs.findIndex(tab => tab.view === app.view)}></span>
  {/if}
  {#each tabs as tb}
    {@const on = app.view === tb.view && !app.settingsOpen}
    <button class="tab" data-item={tb.view} aria-current={on ? "page" : undefined} class:on use:press use:holdMenu={menuFor(tb.view)} oncontextmenu={menuFor(tb.view)} onclick={() => go(tb.view)}>
      <span class="ic"><Icon name={tb.icon} size={vertical ? 26 : 22} /></span>
      <span>{t(tb.label)}</span>
    </button>
  {/each}
</nav>

<style>
  .tabs { display: flex; align-items: center; height: 46px; }
  .tab { flex: 1; height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 2px; color: rgba(242, 242, 242, .56); font-size: calc(10px * var(--k)); line-height: 1.1; transition: color .14s var(--ease), transform .16s var(--ease); }
  .tab.on { color: rgba(242, 242, 242, 1); font-weight: 500; }
  .tab:active { transform: scale(.94); }
  .tab .ic { display: grid; place-items: center; transition: transform .26s var(--ease-spring); }
  .tab:global(.pressing) .ic { transform: scale(.84); transition-duration: .09s; transition-timing-function: var(--ease); }
  .tabs.vertical { flex-direction: column; align-items: stretch; height: auto; gap: 2px; }
  .vertical .tab { flex: none; height: 52px; flex-direction: row; justify-content: flex-start; gap: 16px; padding: 0 14px; border-radius: 10px; font-size: calc(16px * var(--k)); font-weight: 500; }
  .vertical .tab:active { transform: scale(.97); background: rgba(255, 255, 255, .06); }
  .vertical .tab.on { font-weight: 600; }
  .drop { display: none; }
  :global(.liquid-glass) .tabs:not(.vertical) {
    width: 100%; max-width: calc(77px * var(--count) + 17px); margin-inline: auto;
    height: 62px; padding: 4px 8.5px; touch-action: pan-y;
  }
  :global(.liquid-glass) .tabs:not(.vertical) .tab { min-width: 0; border-radius: 99px; }
  :global(.liquid-glass) .tabs:not(.vertical) .tab.on { color: color-mix(in srgb, var(--accent) 85%, white); font-weight: 600; }
  :global(.liquid-glass) .tabs:not(.vertical) .tab:active,
  :global(.liquid-glass) .tabs:not(.vertical) .tab:global(.pressing) .ic { transform: none; }
  :global(.liquid-glass) .tabs.music:not(.vertical) .tab.on { color: #359dff; }
  :global(.liquid-glass) .tab > span { max-width: 100%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  :global(.liquid-glass) .tab { position: relative; }
  :global(.liquid-glass) .tabs.vertical { border-radius: 28px; }
  :global(.liquid-glass) .vertical .tab.on { border-radius: 99px; background: var(--rg-fill); }
  :global(.liquid-glass) .drop {
    display: block; position: absolute; left: 0; top: 4px; height: 54px;
    width: calc((100% - 17px) / var(--count) + 9px); border-radius: 99px; pointer-events: none;
    translate: var(--thumb-x, calc(4px + (100% - 9px) * var(--index)));
    background: rgb(0 0 0 / .5);
    transition: translate .3s var(--ease), scale var(--rg-settle), background-color var(--rg-snap), box-shadow var(--rg-snap);
  }
  /* tab_bar.rs lifts an 86 x 54 pill into a 112 x 77 lens. Keep the
     overhang small on narrow phones and the hit areas in place. */
  :global(.liquid-glass.full-motion) .tabs:is(:has(.tab:active), :global(.sliding)) .drop {
    scale: calc(1 + .24 * var(--rg-flex)) calc(1 + .426 * var(--rg-flex));
    background: rgb(120 124 134 / calc(.1 + .4 * var(--glass-tint)));
    backdrop-filter: saturate(1.05) var(--lens, saturate(1));
    box-shadow: var(--rg-edge), 0 5px 11px rgb(0 0 0 / .13);
  }
  :global(.liquid-glass) .tabs:global(.sliding) .drop {
    transition-property: scale, background-color, box-shadow;
  }
</style>
