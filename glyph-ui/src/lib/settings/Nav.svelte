<script lang="ts">
  // settings/nav.rs nav: w 232, search on top (h 34, mx 6, px 10, radius 6,
  // white 6 %, 13 px, icon 14), then the list that scrolls: group labels
  // (12 px, white 45 %), pages (h 36, px 10, radius 6, icon 16, 14 px; the
  // open one white 8 % fill; the others white 75 % -> white on hover with a
  // 4 % fill), a chevron when the page has sub-tabs. Sub-tabs hang off a thin
  // line (ml 18, pl 8, border white 10 %), h 32, 13.5 px, and fold open /
  // shut over 180 ms. The search finds pages, sub-tabs and single options;
  // an option jumps to its page and its row lights up.
  import { fade, slide } from "svelte/transition";
  import { cubicInOut } from "svelte/easing";
  import { app, type SettingsPage } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import Icon from "../components/Icon.svelte";
  import { fuzzyMatchText } from "../fuzzy";
  import { GROUPS, PAGE_WORDS, pageInfo, pageShown, subtabs } from "./pages";
  import { crumb, findOptions, hiddenHits, pluginHint } from "./search";
  import { fadeEdges } from "../ui.svelte";
  import { clickPage, flashOption, setTab, sui } from "./settings.svelte";
  import Tog from "./Tog.svelte";
  import { adv, advGrow, revealOption, setAdvanced, subHidden } from "./advanced.svelte";
  import { migrateRunning } from "./migrate-state.svelte";

  const q = $derived(sui.query.trim().toLowerCase());
  const transferActive = $derived(migrateRunning() !== null);
  const hit = (text: string) => fuzzyMatchText(text, q);

  const hiddenCount = $derived(hiddenHits(q));
  const found = $derived(findOptions(q));
  const plugHint = $derived(pluginHint(q));

  // Sub-tabs unfolding near the bottom of the list: the list follows them
  // down frame by frame while they grow, so they end fully in view (the
  // page button above them stays on screen).
  function subsIn(node: HTMLElement) {
    const s = slide(node, { duration: 180, easing: cubicInOut });
    const list = node.closest(".list") as HTMLElement | null;
    const head = node.previousElementSibling as HTMLElement | null;
    return {
      ...s,
      tick: (_t: number) => {
        if (!list) return;
        const box = list.getBoundingClientRect();
        const over = node.getBoundingClientRect().bottom + 8 - box.bottom;
        const room = (head?.getBoundingClientRect().top ?? box.bottom) - box.top - 8;
        const d = Math.min(over, room);
        if (d > 0) list.scrollTop += d;
      },
    };
  }

  const groups = $derived(GROUPS.map((g) => ({
    label: t(g.label),
    items: g.pages.filter(pageShown).map((p) => {
      const subs = subtabs(p);
      const subHit = subs.map((k) => !!q && !subHidden(k) && hit(t(k)));
      const info = pageInfo(p);
      const page = hit(info.name) || hit(PAGE_WORDS[p]) || found.some((f) => f.page === p);
      return { p, info, subs, subHit, show: page || subHit.includes(true) };
    }).filter((x) => x.show),
  })).filter((g) => g.items.length));

</script>

<div class="nav">
  <label class="search">
    <Icon name="search" size={14} color="rgba(255,255,255,.5)" />
    <input bind:value={sui.query} placeholder={t("settings.search")} spellcheck="false" autocomplete="off" aria-label={t("settings.search")} />
  </label>
  <div class="list scroll" use:fadeEdges={{ top: 18, bottom: 18, minOverflow: 12 }}>
    {#each groups as g (g.label)}
      {#if g.label}<div class="gl">{g.label}</div>{/if}
      {#each g.items as { p, info, subs, subHit } (p)}
        {@const on = p === app.settingsPage}
        {@const hasSubs = subs.length > 0}
        {@const open = hasSubs && !sui.collapsed[p] && (on || subHit.includes(true))}
        <button class="pg" class:on onclick={() => clickPage(p, hasSubs)} transition:advGrow>
          <Icon name={info.icon} size={16} color={on ? "#fff" : "rgba(255,255,255,.7)"} />
          <span class="nm">{info.name}</span>
          {#if p === "migrate" && transferActive}<span class="trdot" transition:fade={{ duration: 150 }} aria-hidden="true"></span>{/if}
          {#if hasSubs}<span class="chev" class:open><Icon name="chevron-right" size={14} color="rgba(255,255,255,.45)" /></span>{/if}
        </button>
        {#if open}
          <div class="subs" in:subsIn out:slide={{ duration: 180, easing: cubicInOut }}>
            {#each subs as key, i (key)}
              {#if !subHidden(key)}<button class="sub" class:sel={on && sui.sub === i} onclick={() => setTab(p, i)} transition:advGrow>{t(key)}</button>{/if}
            {/each}
          </div>
        {/if}
      {/each}
    {/each}
    {#if found.length}
      <div transition:slide={{ duration: 160 }}>
        <div class="gl found">{t("sp.group.options")}</div>
        {#each found as f (f.page + f.sub + f.label)}
          <button class="opt" onclick={() => { revealOption(f.page, f.key); flashOption(f.label); setTab(f.page, f.sub); }}>
            <span class="ol">{f.label}</span>
            <span class="oc">{crumb(f.page, f.sub)}</span>
          </button>
        {/each}
      </div>
    {/if}
    {#if hiddenCount}
      <button class="more" transition:slide={{ duration: 160 }} onclick={() => setAdvanced(true)}>{t("settings.advanced.more")}</button>
    {/if}
    {#if plugHint}
      <button class="more" transition:slide={{ duration: 160 }} onclick={() => setTab("plugins", 1)}>{t("settings.plugin_hint")}</button>
    {/if}
  </div>
  <div class="advrow">
    <span class="al">{t("settings.advanced")}</span>
    <Tog on={adv.on} label={t("settings.advanced")} onchange={setAdvanced} />
  </div>
</div>

<style>
  .nav { flex: none; width: 232px; height: 100%; display: flex; flex-direction: column; }
  .search { flex: none; height: 34px; margin: 6px; padding: 0 10px; display: flex; align-items: center; gap: 8px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .06); font-size: calc(13px * var(--k)); cursor: text; }
  .search:focus-within { outline: 2px solid var(--accent); outline-offset: -2px; }
  .search input { flex: 1; min-width: 0; border: 0; outline: 0; background: none; font-size: calc(13px * var(--k)); color: #fff; }
  .search input::placeholder { color: rgba(255, 255, 255, .35); }
  .list { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 2px; padding: 0 6px 6px; }
  .gl { flex: none; padding: 10px 10px 4px; font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .45); }
  .gl.found { padding-top: 14px; }
  .pg { flex: none; height: 36px; padding: 0 10px; display: flex; align-items: center; gap: 10px; border-radius: var(--corner-control); font-size: calc(14px * var(--k)); color: rgba(255, 255, 255, .75); transition: background-color .15s ease-out, color .15s ease-out; }
  .pg:hover { background: rgba(255, 255, 255, .04); color: #fff; }
  .pg.on { background: rgba(255, 255, 255, .08); color: #fff; }
  .nm { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: left; }
  .trdot { flex: none; width: 7px; height: 7px; border-radius: 50%; background: var(--accent); animation: trpulse 1.6s ease-in-out infinite; }
  @keyframes trpulse { 0%, 100% { opacity: 1; transform: scale(1); } 50% { opacity: .45; transform: scale(.82); } }
  .chev { display: flex; transition: transform .18s var(--ease); }
  .chev.open { transform: rotate(90deg); }
  .subs { flex: none; margin: 2px 0 2px 18px; padding-left: 8px; border-left: 1px solid rgba(255, 255, 255, .10); display: flex; flex-direction: column; gap: 2px; overflow: hidden; }
  .sub { flex: none; height: 32px; padding: 0 10px; display: flex; align-items: center; border-radius: var(--corner-control); font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .6); transition: background-color .15s ease-out, color .15s ease-out; }
  .sub:hover { background: rgba(255, 255, 255, .04); color: #fff; }
  .sub.sel { background: rgba(255, 255, 255, .08); color: #fff; font-weight: 500; }
  .more { flex: none; margin-top: 6px; padding: 8px 10px; border-radius: var(--corner-control); text-align: left; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); transition: background-color .12s, color .12s; }
  .more:hover { background: rgba(255, 255, 255, .05); color: #fff; }
  .advrow { flex: none; height: 44px; margin: 0 6px 6px; padding: 0 10px; display: flex; align-items: center; gap: 10px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .04); }
  .al { flex: 1; min-width: 0; font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .75); }
  .opt { flex: none; padding: 6px 10px; display: flex; flex-direction: column; justify-content: center; gap: 1px; border-radius: var(--corner-control); text-align: left; transition: background-color .12s; }
  .opt:hover { background: rgba(255, 255, 255, .05); }
  .ol { font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .9); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .oc { font-size: calc(11.5px * var(--k)); color: rgba(255, 255, 255, .45); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
