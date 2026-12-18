<script lang="ts">
  import SwapText from "../components/SwapText.svelte";
  import { fuzzyMatchText } from "../fuzzy";
  // compact.rs settings: a full screen list (quick tiles for data saver,
  // equalizer, hide explicit; then one row per page with its icon and a
  // sub line). A page opens full screen with its sub-pages as chips on top
  // (icon + name, like the library filters; the row scrolls sideways).
  // The page bodies come from the desktop settings (lib/settings/pages.ts).
  import { fade, fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "../components/Icon.svelte";
  import { app, type SettingsPage } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import { phone, settingsBack } from "./cstate.svelte";
  import { fadeEdges, fx } from "../ui.svelte";
  import { onWeb } from "../web";
  import Tog from "../settings/Tog.svelte";
  import Chip from "../components/Chip.svelte";
  import { adv, advGrow, revealOption, setAdvanced, subHidden } from "../settings/advanced.svelte";
  import Lazy from "../components/Lazy.svelte";
  import { GROUPS, PAGE_WORDS, pageInfo, pageLoader, pageShown, subtabIcon, subtabs } from "../settings/pages";
  import { crumb, findOptions, hiddenHits, pluginHint } from "../settings/search";
  import { flashOption } from "../settings/settings.svelte";
  import { closeDetail, pl } from "../settings/plugins-state.svelte";
  import { onDestroy, tick } from "svelte";

  const order = $derived<SettingsPage[]>((onWeb() ? [
    "overview", "account",
    "playback", "appearance", "integrations", "transfer", "status", "about",
  ] : [
    "overview",
    "playback", "audio", "appearance", "notifications",
    "account", "server", "integrations",
    "migrate", "transfer", "storage",
    "plugins", "status", "about",
  ]).filter((p) => pageShown(p as SettingsPage)) as SettingsPage[]);
  // The rows in cards by group (like the desktop nav: overview, preferences,
  // account & connections, library & data, then the app).
  const grouped = $derived(
    GROUPS.map((g) => ({ label: g.label, pages: order.filter((p) => g.pages.includes(p)) }))
      .concat([{ label: "", pages: order.filter((p) => !GROUPS.some((g) => g.pages.includes(p))) }])
      .filter((g) => g.pages.length),
  );
  const page = $derived(app.settingsPage);
  const bodyLoader = $derived(pageLoader(page));
  let pageEl: HTMLElement | undefined = $state();
  const tabs = $derived(subtabs(page));
  // Sub-tabs keep their index (the page body maps it), Advanced ones just hide.
  const shownTabs = $derived(tabs.map((k, i) => ({ k, i })).filter((x) => !subHidden(x.k)));
  const sub = $derived.by(() => {
    const s = Math.min(phone.settingsSub, Math.max(0, tabs.length - 1));
    return tabs[s] && subHidden(tabs[s]) ? 0 : s;
  });
  function open(p: SettingsPage) { rememberList(); if (p !== app.settingsPage) { phone.settingsSub = 0; closeDetail(); } app.settingsPage = p; phone.settingsInPage = true; }
  // A chip tap leaves a plugin's detail view, like a tab click on the computer.
  function pickSub(i: number) { closeDetail(); phone.settingsSub = i; pageEl?.scrollTo(0, 0); }
  // A plugin's full "What it does" list opens and closes at the top.
  $effect(() => { void pl.detailPage; pageEl?.scrollTo(0, 0); });
  // Opened for one page (a tapped notification): straight into it.
  $effect(() => { const d = app.settingsDirect; if (d) { app.settingsDirect = null; open(d); } });
  // Search: a round button top right that grows into a bar over the title.
  // It finds pages and single options (like the desktop nav search); an
  // option opens its page + sub-tab and its row lights up.
  let searchEl: HTMLInputElement | undefined = $state();
  const q = $derived(phone.settingsQuery.trim().toLowerCase());
  const searching = $derived(phone.settingsSearch && !phone.settingsInPage);
  const foundPages = $derived(!q ? [] : order.filter((p) => fuzzyMatchText(pageInfo(p).name, q) || fuzzyMatchText(PAGE_WORDS[p], q)));
  const found = $derived(findOptions(q, 30));
  const hiddenCount = $derived(hiddenHits(q));
  const plugHint = $derived(pluginHint(q));
  async function openSearch() {
    phone.settingsSearch = true;
    await tick();
    searchEl?.focus();
  }
  function closeSearch() { phone.settingsSearch = false; phone.settingsQuery = ""; }
  function pick(f: { page: SettingsPage; sub: number; label: string; key: string }) {
    searchEl?.blur();
    revealOption(f.page, f.key);
    flashOption(f.label);
    app.settingsPage = f.page;
    phone.settingsSub = f.sub;
    phone.settingsInPage = true;
  }
  onDestroy(closeSearch);
  // The list of pages keeps its place when you come back from a page (it is
  // built anew each time). Forgotten when Settings closes.
  let listScroll = 0;
  let listEl: HTMLElement | null = null;
  function keepScroll(el: HTMLElement) {
    listEl = el;
    const put = () => { if (listScroll && el.scrollTop !== listScroll) el.scrollTop = listScroll; };
    put();
    requestAnimationFrame(put);
    return { destroy: () => { if (listEl === el) listEl = null; } };
  }
  /** Read when a page opens from the list (its rows are gone right after). */
  const rememberList = () => { if (listEl) listScroll = listEl.scrollTop; };
  const quick = $derived([
    ...(onWeb() ? [
      { icon: "chart-column", label: t("sp.stats"), on: app.config.stats.enabled, run: () => app.setConfig((c) => (c.stats.enabled = !c.stats.enabled)) },
      { icon: "sparkles", label: t("sp.appearance.ascii_fx"), on: fx.ascii, run: () => app.setAsciiFx(!fx.ascii) },
    ] : [
      { icon: "chart-column", label: t("sp.storage.saver"), on: app.config.storage.data_saver, run: () => app.setConfig((c) => (c.storage.data_saver = !c.storage.data_saver)) },
      { icon: "sliders-horizontal", label: t("sp.eq"), on: app.config.audio.eq_enabled, run: () => app.setConfig((c) => (c.audio.eq_enabled = !c.audio.eq_enabled)) },
    ]),
    { icon: "eye-off", label: t("sp.explicit"), on: app.config.audio.hide_explicit, run: () => app.setConfig((c) => (c.audio.hide_explicit = !c.audio.hide_explicit)) },
  ]);
</script>

<div class="screen" data-part="settings-screen" transition:fly|global={{ x: 24, duration: 200, easing: cubicOut }} onoutrostart={(e) => ((e.currentTarget as HTMLElement).style.pointerEvents = "none")}>
  <div class="head">
    <button class="bk" onclick={settingsBack} aria-label={t("tip.chevron-left")}><Icon name="arrow-left" size={22} color="#fff" /></button>
    <h1 class:gone={searching}>{phone.settingsInPage ? pageInfo(page).name : t("nav.settings")}</h1>
    <span class="sp"></span>
    {#if !phone.settingsInPage}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="sbar" class:open={searching} transition:fade={{ duration: 150 }} onclick={() => { if (!searching) openSearch(); }}>
        <span class="si"><Icon name="search" size={20} color={searching ? "rgba(255,255,255,.55)" : "#fff"} /></span>
        <input bind:this={searchEl} bind:value={phone.settingsQuery} tabindex={searching ? 0 : -1} placeholder={t("settings.search")} spellcheck="false" autocomplete="off" aria-label={t("settings.search")} enterkeyhint="search" onkeydown={(e) => { if (e.key === "Enter") searchEl?.blur(); }} />
        {#if searching}<button class="sx" transition:fade={{ duration: 140 }} onclick={(e) => { e.stopPropagation(); closeSearch(); }} aria-label={t("share_in.close")}><Icon name="x" size={18} color="rgba(255,255,255,.7)" /></button>{/if}
      </div>
    {/if}
  </div>
  {#if phone.settingsInPage}
    {#if shownTabs.length}
      <!-- Sub-pages as chips under the title (they stay put while the page
           scrolls), the same chips as the library filters with an icon each. -->
      <div class="chipbar" role="tablist" use:fadeEdges={{ axis: "x", size: 24, minOverflow: 8 }}>
        {#each shownTabs as { k, i } (k)}
          {@const pid = k.startsWith("plugin-page.") ? k.slice("plugin-page.".length) : null}
          {@const pin = pid ? pl.installed.find((m) => m.id === pid) : null}
          {@const picon = pid ? (pin?.icon ?? pin?.look?.preview?.app_icon ?? pl.ui.icons?.[pid] ?? null) : null}
          <span class="cw" transition:advGrow={{ axis: "x" }}>
            <Chip on={i === sub} onclick={() => pickSub(i)}>
              {#if picon}<img class="pimg" src={picon} alt="" width="15" height="15" />{:else}<Icon name={subtabIcon(k)} size={15} color={i === sub ? "#000" : "rgba(255,255,255,.75)"} />{/if}
              <span>{t(k)}</span>
            </Chip>
          </span>
        {/each}
      </div>
    {/if}
    <div class="scroll body page" class:tabbed={shownTabs.length > 0} bind:this={pageEl} use:fadeEdges={{ top: 18, bottom: 18 }}>
      <Lazy load={bodyLoader} props={{ sub }} />
    </div>
  {:else if searching && q}
    <div class="scroll body" use:fadeEdges={{ top: 18, bottom: 18 }}>
      {#if foundPages.length}
        <div class="gl">{t("nav.settings")}</div>
        <div class="grp">
          {#each foundPages as p (p)}
            {@const info = pageInfo(p)}
            <button class="mr" onclick={() => open(p)}>
              <span class="mi"><Icon name={info.icon} size={20} color="rgba(255,255,255,.9)" /></span>
              <span class="mt"><span class="trunc">{info.name}</span>{#if info.sub}<span class="ms">{info.sub}</span>{/if}</span>
              <Icon name="chevron-right" size={18} color="rgba(255,255,255,.35)" />
            </button>
          {/each}
        </div>
      {/if}
      {#if found.length}
        <div class="gl">{t("sp.group.options")}</div>
        <div class="grp">
          {#each found as f (f.page + f.sub + f.label)}
            <button class="mr" onclick={() => pick(f)}>
              <span class="mt"><span class="trunc">{f.label}</span><span class="ms trunc">{crumb(f.page, f.sub)}</span></span>
              <Icon name="chevron-right" size={18} color="rgba(255,255,255,.35)" />
            </button>
          {/each}
        </div>
      {/if}
      {#if !foundPages.length && !found.length && !plugHint}
        <div class="none">{t("search.none.title")}</div>
      {/if}
      {#if hiddenCount}
        <button class="more" onclick={() => setAdvanced(true)}>{t("settings.advanced.more")}</button>
      {/if}
      {#if plugHint}
        <button class="more" onclick={() => { searchEl?.blur(); open("plugins"); phone.settingsSub = 1; }}>{t("settings.plugin_hint")}</button>
      {/if}
    </div>
  {:else}
    <div class="scroll body with-dock" use:keepScroll use:fadeEdges={{ top: 18, bottom: 18 }}>
      <div class="quick">
        {#each quick as q}
          <button class="qt" class:on={q.on} onclick={q.run}>
            <Icon name={q.icon} size={22} color={q.on ? "var(--accent)" : "rgba(255,255,255,.8)"} />
            <span class="ql">{q.label}</span>
            <span class="qs"><SwapText text={q.on ? t("common.on") : t("common.off")} /></span>
          </button>
        {/each}
      </div>
      {#each grouped as g (g.label)}
        {#if g.label}<div class="gl">{t(g.label)}</div>{/if}
        <div class="grp">
          {#each g.pages as p (p)}
            {@const info = pageInfo(p)}
            <button class="mr" onclick={() => open(p)} transition:advGrow>
              <span class="mi"><Icon name={info.icon} size={20} color="rgba(255,255,255,.9)" /></span>
              <span class="mt"><span class="trunc">{info.name}</span>{#if info.sub}<span class="ms">{info.sub}</span>{/if}</span>
              <Icon name="chevron-right" size={18} color="rgba(255,255,255,.35)" />
            </button>
          {/each}
        </div>
      {/each}
    </div>
    <div class="adv-dock">
      <div class="adv">
        <span class="mt"><span class="trunc">{t("settings.advanced")}</span><span class="ms">{t("settings.advanced.sub")}</span></span>
        <Tog on={adv.on} label={t("settings.advanced")} onchange={setAdvanced} />
      </div>
    </div>
  {/if}
</div>

<style>
  .screen { position: fixed; inset: 0; z-index: 50; background: hsl(0 0% 7%); padding-top: var(--safe-top, env(safe-area-inset-top)); display: flex; flex-direction: column; --ink: 242, 242, 242; }
  .head { position: relative; flex: none; height: 60px; padding: 0 6px; display: flex; align-items: center; }
  h1.gone { opacity: 0; }
  h1 { transition: opacity .18s ease-out; }
  /* The search button grows from the right into a bar up to the back button. */
  .sbar { position: absolute; top: 8px; right: 6px; width: 44px; height: 44px; border-radius: var(--corner-control); display: flex; align-items: center; overflow: hidden; background: rgba(255, 255, 255, 0); transition: width .28s cubic-bezier(.2, .8, .2, 1), background-color .2s ease-out; }
  .sbar:not(.open):active { background: rgba(255, 255, 255, .08); }
  .sbar.open { width: calc(100% - 62px); background: rgba(255, 255, 255, .08); }
  .si { flex: none; width: 44px; height: 44px; display: grid; place-items: center; }
  .sbar input { flex: 1; min-width: 0; height: 100%; border: 0; outline: 0; background: none; font-size: calc(15px * var(--k)); color: #fff; opacity: 0; pointer-events: none; transition: opacity .16s ease-out; }
  .sbar.open input { opacity: 1; pointer-events: auto; transition-delay: .1s; }
  .sbar input::placeholder { color: rgba(255, 255, 255, .4); }
  .sx { flex: none; width: 40px; height: 40px; margin-right: 2px; border-radius: var(--corner-control); display: grid; place-items: center; }
  .sx:active { background: rgba(255, 255, 255, .08); }
  .none { padding: 28px 16px; text-align: center; font-size: calc(14px * var(--k)); color: rgba(255, 255, 255, .5); }
  .more { display: block; margin: 12px 12px 0; padding: 12px; width: calc(100% - 24px); border-radius: var(--corner-control); background: rgba(255, 255, 255, .04); font-size: calc(13.5px * var(--k)); color: rgba(255, 255, 255, .7); text-align: left; }
  .more:active { background: rgba(255, 255, 255, .08); }
  .bk, .sp { flex: none; width: 44px; height: 44px; border-radius: var(--corner-md); display: grid; place-items: center; }
  .bk:active { background: rgba(255, 255, 255, .08); }
  h1 { flex: 1; margin: 0; text-align: center; font-size: calc(17px * var(--k)); font-weight: 700; color: #fff; }
  .body { flex: 1; min-height: 0; padding-bottom: calc(max(var(--safe-bottom, env(safe-area-inset-bottom)), var(--ime-bottom, 0px)) + 24px); }
  .body.with-dock { padding-bottom: 16px; }
  .page { padding-left: 16px; padding-right: 16px; }
  .page.tabbed { padding-top: 14px; }
  .chipbar { flex: none; display: flex; gap: 8px; padding: 2px 16px 0; overflow-x: auto; scrollbar-width: none; }
  .chipbar::-webkit-scrollbar { display: none; }
  .cw { flex: none; display: flex; }
  .pimg { flex: none; border-radius: var(--corner-sm); object-fit: cover; }
  .chipbar :global(.chip) { height: 34px; padding: 0 14px 0 11px; gap: 7px; font-size: calc(14px * var(--k)); font-weight: 500; white-space: nowrap; background: rgba(255, 255, 255, .08); }
  .chipbar :global(.chip.on) { background: #fff; }
  .quick { display: flex; gap: 8px; padding: 0 16px 10px; }
  .qt { flex: 1; min-width: 0; height: 84px; padding: 0 6px; border-radius: var(--corner-control); background: rgba(255, 255, 255, .07); display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 4px; }
  .qt.on { background: rgba(255, 255, 255, .14); }
  .qt:active { background: rgba(255, 255, 255, .18); }
  .ql { max-width: 100%; font-size: calc(12px * var(--k)); line-height: 14px; color: #fff; text-align: center; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; }
  .qs { font-size: calc(11px * var(--k)); color: rgba(255, 255, 255, .55); }
  .gl { padding: 14px 28px 6px; font-size: calc(12px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .45); }
  .grp { margin: 0 12px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .04); overflow: hidden; }
  .grp + .grp { margin-top: 10px; }
  .mi { flex: none; width: 34px; height: 34px; border-radius: var(--corner-control); display: grid; place-items: center; background: rgba(255, 255, 255, .07); }
  .mr { width: 100%; display: flex; align-items: center; gap: 14px; min-height: 56px; padding: 10px 12px 10px 12px; text-align: left; }
  .mr + .mr { border-top: 1px solid rgba(255, 255, 255, .05); }
  .mr:active { background: rgba(255, 255, 255, .06); }
  .mt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; font-size: calc(15px * var(--k)); color: #fff; }
  .adv-dock { flex: none; padding: 10px 12px calc(max(var(--safe-bottom, env(safe-area-inset-bottom)), 0px) + 10px); background: hsl(0 0% 7%); border-top: 1px solid rgba(255, 255, 255, .06); }
  .adv { display: flex; align-items: center; gap: 16px; min-height: 50px; padding: 8px 14px; border-radius: var(--corner-md); background: rgba(255, 255, 255, .05); }
  .ms { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); }
</style>
