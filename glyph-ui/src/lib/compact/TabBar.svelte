<script lang="ts">
  // compact.rs tab_bar: Home / Search / Library, h 50, 22 px icons, 10 px
  // labels; active in text colour (medium), the rest faint.
  import Icon from "../components/Icon.svelte";
  import { app, type View } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { press, holdMenu } from "../ui.svelte";
  import { arrange, layout } from "../layout.svelte";
  // vertical: the side rail of the landscape phone layout (big icon + label per row).
  let { vertical = false }: { vertical?: boolean } = $props();
  const ALL = {
    home: { view: "home" as View, icon: "house", label: "nav.home" },
    search: { view: "search" as View, icon: "search", label: "nav.search" },
    library: { view: "library" as View, icon: "library", label: "nav.library" },
  };
  // Plugin looks can put the tabs in order or hide some (never all).
  const tabs = $derived(arrange(["home", "search", "library"] as const, layout.areas.tabs, true).map((k) => ALL[k]));
  // Hold (or right-click) the Library tab: the same "create" menu as the + in the Library header.
  function createMenu(e: MouseEvent) { e.preventDefault(); app.closeMenus(); app.controlMenu = { menu: "create", x: e.clientX, y: e.clientY }; }
  const menuFor = (v: View) => (v === "library" ? createMenu : undefined);
  function go(v: View) { app.settingsOpen = false; if (app.view === v) { document.getElementById("main-scroll")?.scrollTo({ top: 0, behavior: "smooth" }); return; } app.navigate(v); }
</script>

<nav class="tabs" class:vertical data-no-longpress data-part="tab-bar">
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
</style>
