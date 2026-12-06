<script lang="ts">
  // plugins.rs detail + warning: one plugin with preview, description,
  // actions and every manifest field. Opened by a click on a name (or
  // glyph://plugin/<id>). Before a first install (and an update that asks
  // for more) the warning replaces the actions: who made the plugin, that
  // Glyph cannot vouch for it, what its code may do, and that installing is
  // at the user's own risk (the plugin own-risk disclaimer always shows).
  import { slide } from "svelte/transition";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { keyLabel, keyOf } from "../keys";
  import { css } from "../theme";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import Chip from "../components/Chip.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import { compact } from "../fmt";
  import Rows from "./Rows.svelte";
  import RowBase from "./RowBase.svelte";
  import SectionLabel from "./SectionLabel.svelte";
  import Surface from "./Surface.svelte";
  import Spin from "./Spin.svelte";
  import Tog from "./Tog.svelte";
  import PluginPreview from "./PluginPreview.svelte";
  import RiskNote from "./RiskNote.svelte";
  import PluginHiddenParts from "./PluginHiddenParts.svelte";
  import { overrideParts, ownParts, pinPluginIcon, pluginConflicts, pluginOverrides, preferPlugin, setLocalOnly, setOwnPart } from "./plugins-state.svelte";
  import { openPlugin } from "./settings.svelte";
  import { acceptWarning, allPermissions, hasCode, atVersion, cancelWarning, closeDetail, findInstalled, findListing, installPlugin, isHeld, pl, refreshCatalog, setEnabled, setHeld, uninstallPlugin, themeId } from "./plugins-state.svelte";
  import type { PluginVersion } from "./types";
  import { openUrl } from "./util";
  import { onWeb } from "../web";
  import { codeOnly } from "../api/plugin-load";
  import { setTab } from "./settings.svelte";
  let { id }: { id: string } = $props();

  const listing = $derived(findListing(id));
  const installed = $derived(findInstalled(id));
  /** Installed, but this Glyph's version does not fit it. */
  const paused = $derived(!!installed && !pl.installed.some((p) => p.id === id));
  const held = $derived(isHeld(id));
  const sameRepo = $derived(!listing || !installed || installed.repo.toLowerCase() === listing.repo.toLowerCase());
  /** The newest version, then the earlier ones the index keeps. */
  const versions = $derived.by(() => {
    if (!listing || !sameRepo) return [] as PluginVersion[];
    const top: PluginVersion = { version: listing.version, rev: listing.rev, min_app: listing.min_app, max_app: listing.max_app ?? null, changes: listing.changes ?? "", code: listing.code, permissions: listing.permissions, fits: listing.installable === "ok" };
    return [top, ...(listing.versions ?? [])];
  });
  const fit = $derived(!installed && listing?.fitting ? listing.versions?.find((v) => v.version === listing!.fitting) : undefined);
  const update = $derived(installed?.update && !held ? installed.update : null);
  function versionStatus(v: PluginVersion) {
    const p: string[] = [];
    if (installed?.version === v.version) p.push(t("plugins.version.current"));
    else if (v.version === listing?.version) p.push(t("plugins.version.newest"));
    if (!v.fits) p.push(t("plugins.version.no_fit"));
    if (v.changes.trim()) p.push(v.changes);
    return p.join(" · ");
  }
  /** Picks a version from the list; an earlier one is kept afterwards. */
  function pickVersion(v: PluginVersion) {
    if (!listing) return;
    const isTop = v.version === listing.version;
    installPlugin(isTop ? listing : atVersion(listing, v), !isTop);
  }
  const m = $derived(listing ?? installed);
  const confirming = $derived(pl.confirm?.id === id);
  const busy = $derived(!!pl.busy[id]);
  const stars = $derived(listing?.stars ?? null);
  const checked = $derived(m?.checked ?? false);
  // Made by Glyph (repo in the glyphmusic org, decided in Rust).
  const official = $derived(m?.official ?? false);
  const curTheme = $derived(app.config.visuals.theme);
  const asks = $derived.by(() => {
    if (!m) return [] as string[];
    if (!installed) return allPermissions(m);
    const had = new Set(allPermissions(installed));
    return allPermissions(m).filter((p) => !had.has(p));
  });
  const permLabel = (p: string) => (p.startsWith("network:") ? tf("plugins.perm.network", { host: p.slice(8) }) : t(`plugins.perm.${p}`));
  const dash = (s: string | null | undefined) => (s && s.trim() ? s : "–");
  const source = $derived(m ? (m.path ? `${m.repo}/${m.path}` : m.repo) : "");
  const pinned = $derived(m && m.rev.length === 40 ? `${source} @ ${m.rev.slice(0, 7)}` : source);
  const canSkip = $derived(!!m && !hasCode(m) && !installed);
  const newer = $derived(!!update);
  const ownPage = $derived(pl.ui.pages.findIndex((p) => p.id === id));
  const ICON = "rgba(255,255,255,.7)";
  const sub = $derived(m ? [`v${m.version}`, ...(m.author.trim() ? [m.author] : []), ...(stars != null ? [`★ ${compact(stars)}`] : [])].join(" · ") : "");
  const overrides = $derived(m ? pluginOverrides(m) : []);
  /** The parts you can take back one by one, and the ones you already did. */
  const parts = $derived(m ? overrideParts(m) : []);
  const own = $derived(app.config ? ownParts(id) : []);
  async function resetAll() { for (const p of parts) if (!own.includes(p.part)) await setOwnPart(id, p.part, true); }
  const conflicts = $derived(m ? pluginConflicts(m) : []);
  const preview = $derived(m?.look?.preview ?? null);
  const previewIcons = $derived(Object.entries(preview?.icons ?? {}));
  const splashArt = $derived(m?.look?.splash_art ?? null);
  const hasPreview = $derived(!!preview?.app_icon || previewIcons.length > 0 || !!preview?.backgrounds.length || !!splashArt?.length);
  const what = (parts: string[]) => parts.map((p) => t(p)).join(", ");

  // "What it does": the first rows here, all of them (grouped, searchable) on a sub-page.
  const DOES_SHOWN = 5;
  const DOES_GROUPS = ["may", "adds", "look"] as const;
  type Does = { id: string; group: (typeof DOES_GROUPS)[number]; label: string; info?: string; value?: string; appIcon?: boolean };
  const does = $derived.by((): Does[] => {
    if (!m) return [];
    const pct = (k: number) => tf("plugins.corners.value", { p: Math.round(k * 100) });
    const out: Does[] = allPermissions(m).map((p) => ({ id: `p:${p}`, group: "may", label: permLabel(p) }));
    const add = (d: Does) => out.push(d);
    // One row per thing it adds, its kind on the right (like the look's parts).
    if (m.page) add({ id: "page", group: "adds", label: m.page, value: t("plugins.does.kind.page") });
    if (m.topbar) add({ id: "topbar", group: "adds", label: t("plugins.does.topbar") });
    // Its own content in a locked box (manifest slots): where, and what it is.
    (m.slots ?? []).forEach((s) => add({ id: `slot:${s.place}`, group: "adds", label: s.title || t(`plugins.slot.place.${s.place}`), info: tf("plugins.does.slot.desc", { place: t(`plugins.slot.place.${s.place}`) }), value: t("plugins.does.kind.slot") }));
    m.sections.forEach((s, i) => add({ id: `set:${i}`, group: "adds", label: s, value: t("plugins.does.kind.settings") }));
    m.menus.forEach((s, i) => add({ id: `menu:${i}`, group: "adds", label: s, value: t("plugins.does.kind.menu") }));
    (m.commands ?? []).forEach((s, i) => add({ id: `cmd:${i}`, group: "adds", label: s, info: t("plugins.does.commands.desc"), value: t("plugins.does.kind.command") }));
    m.hide.forEach((k) => add({ id: `hide:${k}`, group: "adds", label: t(k), value: t("plugins.does.kind.hidden") }));
    if (m.strings) add({ id: "strings", group: "adds", label: t("plugins.does.strings"), value: String(m.strings) });
    const l = m.look;
    if (l?.font) add({ id: "font", group: "look", label: t("plugins.does.font"), value: t(`plugins.font.${l.font}`) });
    if (l?.mono) add({ id: "mono", group: "look", label: t("plugins.does.mono"), value: t(`plugins.font.${l.mono}`) });
    if (l?.layout) add({ id: "layout", group: "look", label: t("plugins.does.layout") });
    if (l?.splash) add({ id: "splash", group: "look", label: t("plugins.does.splash"), info: t("plugins.does.splash.desc") });
    if (l?.app_icon) add({ id: "app_icon", group: "look", label: t("plugins.does.app_icon"), info: t("plugins.does.app_icon.desc"), appIcon: true });
    if (l?.radius != null) add({ id: "corners", group: "look", label: t("plugins.does.corners"), value: pct(l.radius) });
    if (l?.spacing != null) add({ id: "spacing", group: "look", label: t("plugins.does.spacing"), value: pct(l.spacing) });
    for (const [part, k] of Object.entries(l?.spacings ?? {})) add({ id: `sp:${part}`, group: "look", label: t(`plugins.spacing.part.${part}`), value: pct(k) });
    for (const [part, k] of Object.entries(l?.radii ?? {})) add({ id: `r:${part}`, group: "look", label: t(`plugins.corners.part.${part}`), value: pct(k) });
    if (l?.backgrounds) add({ id: "backgrounds", group: "look", label: t("plugins.does.backgrounds"), value: String(l.backgrounds) });
    if (l?.icons) add({ id: "icons", group: "look", label: t("plugins.does.icons"), value: String(l.icons) });
    if (l?.css) add({ id: "css", group: "look", label: t("plugins.does.css"), info: tf("plugins.does.css.desc", { key: keyLabel(keyOf("plugins")) }) });
    return out;
  });
  let doesQuery = $state("");
  const doesFound = $derived.by(() => {
    const q = doesQuery.trim().toLowerCase();
    return q ? does.filter((d) => `${d.label} ${d.value ?? ""} ${d.info ?? ""}`.toLowerCase().includes(q)) : does;
  });
  function openDoesAll() { doesQuery = ""; pl.doesAll = true; }
</script>

{#snippet doesRow(d: Does)}
  <div class="srow"><RowBase label={d.label} info={d.info}>
    {#if d.appIcon}
      {#if m?.kind === "theme" && curTheme !== themeId(id)}<span class="v">{t("plugins.app_icon.pick_theme")}</span>{:else if pl.canPinIcon && installed?.enabled}<Button onclick={() => pinPluginIcon(id)}>{t("plugins.pin_icon")}</Button>{/if}
    {:else if d.value}<span class="v">{d.value}</span>{/if}
  </RowBase></div>
{/snippet}

{#snippet sw(hex: number)}<span class="sws"><span class="dot" style:background={css(hex)}></span><span class="mono v2">{css(hex)}</span></span>{/snippet}

<div class="col">
  {#if !m}
    {#if pl.loading || !pl.catalog}
      <div class="sk"><Skeleton w="100%" h={44} radius={6} id="pd1" /><Skeleton w="70%" h={44} radius={6} id="pd2" /><Skeleton w="85%" h={44} radius={6} id="pd3" /></div>
    {:else}
      <div class="nf">
        <Icon name="puzzle" size={28} color="rgba(255,255,255,.35)" />
        <div class="nft">{t("plugins.not_found")}</div>
        <div class="nfd">{tf("plugins.not_found.desc", { id })}</div>
        <Button onclick={() => refreshCatalog(true)}>{t("plugins.refresh")}</Button>
      </div>
    {/if}
  {:else if pl.doesAll}
    <!-- Sub-page: everything the plugin does, grouped and searchable. -->
    <div class="bar"><label class="srch"><Icon name="search" size={14} color="rgba(255,255,255,.5)" /><input bind:value={doesQuery} placeholder={t("plugins.does.search")} spellcheck="false" autocomplete="off" /></label></div>
    {#each DOES_GROUPS as g (g)}
      {@const rows = doesFound.filter((d) => d.group === g)}
      {#if rows.length}
        <SectionLabel text={t(`plugins.does.group.${g}`)} />
        <Rows>{#each rows as d (d.id)}{@render doesRow(d)}{/each}</Rows>
      {/if}
    {/each}
    {#if !doesFound.length}<div class="none">{t("plugins.does.none")}</div>{/if}
  {:else}
    <div class="head">
      <PluginPreview theme={m.theme} size={64} icon={m.icon ?? m.look?.preview?.app_icon} />
      <div class="hx">
        <div class="hn">{m.name}</div>
        <div class="hs">{sub}</div>
        <div class="chips">
          <Chip kind="kind">{official ? t("plugins.official") : checked ? t("plugins.checked") : t("plugins.community")}</Chip>
          <Chip kind="kind">{t(`plugins.kind.${["theme", "plugin", "bundle"].includes(m.kind) ? m.kind : "extension"}`)}</Chip>
          {#if m.code}<Chip kind="kind">{t("plugins.kind.code")}</Chip>{/if}
        </div>
      </div>
      {#if !confirming}
        <div class="hact">
          {#if busy}
            <Spin />
          {:else}
            {#if update}<Button kind="primary" onclick={() => installPlugin(update!)}>{tf("plugins.update_to", { v: update.version })}</Button>
            {:else if fit}<Button kind="primary" onclick={() => installPlugin(atVersion(listing!, fit!))}>{tf("plugins.install_version", { v: fit.version })}</Button>
            {:else if listing}
              {#if !sameRepo}<Chip kind="kind">{t("plugins.id_taken")}</Chip>
              {:else if listing.installable === "needs_newer_app" && !installed}<Chip kind="kind">{t("plugins.needs_update")}</Chip>
              {:else if listing.installable === "needs_older_app" && !installed}<Chip kind="kind">{t("plugins.needs_older")}</Chip>
              {:else if listing.installable === "broken"}<Chip kind="kind">{t("plugins.broken")}</Chip>
              {:else if !installed && onWeb() && codeOnly(listing)}<Chip kind="kind">{t("plugins.web.app_only")}</Chip>
              {:else if !installed}<Button kind="primary" onclick={() => installPlugin(listing!)}>{t("plugins.install")}</Button>{/if}
            {/if}
            {#if paused}<Chip kind="kind">{t("plugins.paused")}</Chip>{/if}
            {#if installed && !paused}
              {#if installed.theme}
                {#if curTheme === themeId(id)}<Chip kind="kind">{t("plugins.in_use")}</Chip>{:else}<Button kind="primary" onclick={() => app.setConfig((c) => { c.visuals.theme = themeId(id); })}>{t("plugins.use")}</Button>{/if}
              {/if}
              {#if ownPage >= 0}<IconButton name="sliders-horizontal" size={15} color={ICON} label={t("plugins.settings")} onclick={() => setTab("plugins", 2 + ownPage)} />{/if}
              {#if installed.kind !== "theme"}<Tog on={installed.enabled} onchange={(v) => setEnabled(id, v)} label={installed.enabled ? t("plugins.turn_off") : t("plugins.turn_on")} />{/if}
            {/if}
            {#if installed}<IconButton name="trash-2" size={15} color={ICON} label={t("plugins.remove")} onclick={() => uninstallPlugin(id)} />{/if}
            <IconButton name="github" size={15} color={ICON} label={t("plugins.repo")} onclick={() => openUrl(`https://github.com/${m.repo}`)} />
          {/if}
        </div>
      {/if}
    </div>
    {#if m.description.trim()}<div class="desc">{m.description}</div>{/if}
    {#if m.setup.length}<div class="req">{tf("plugins.setup.requires", { items: m.setup.join(", ") })}</div>{/if}
    {#if installed?.missing_credentials}<div class="wn">{t("plugins.setup.missing")}</div>{/if}
    {#if paused}<div class="wn">{t("plugins.paused.desc")}</div>{/if}
    {#if update?.changes?.trim()}<div class="req"><b>{t("plugins.changes")} ({update.version}):</b> {update.changes}</div>{/if}

    {#if confirming && pl.confirm}
      <!-- Shown before a first install (and an update that asks for more). -->
      <div class="warn" transition:slide={{ duration: 200 }}>
        <div class="wh"><Icon name="info" size={16} color="var(--warn)" /><span>{t("plugins.warn.title")}</span></div>
        <div class="wb">{tf("plugins.warn.body", { author: m.author.trim() ? m.author : t("plugins.warn.someone") })}</div>
        <div class="wb">{checked ? t("plugins.warn.listed") : t("plugins.warn.community")}</div>
        {#if asks.length}
          <div class="pm">
            <div class="pt">{installed ? t("plugins.warn.more") : t("plugins.warn.may")}</div>
            {#each asks as p (p)}<div class="pi"><Icon name="check" size={13} color="rgba(255,255,255,.6)" /><span>{permLabel(p)}</span></div>{/each}
          </div>
        {/if}
        {#if overrides.length}
          <div class="pm">
            <div class="pt">{t("plugins.overrides.title")}</div>
            {#each overrides as o (o)}<div class="pi"><Icon name="check" size={13} color="rgba(255,255,255,.6)" /><span>{t(o)}</span></div>{/each}
          </div>
        {/if}
        {#each conflicts as c (c.other.id)}<div class="wb cf">{tf(c.wins ? "plugins.conflict.wins" : "plugins.conflict.loses", { name: c.other.name, what: what(c.parts) })}</div>{/each}
        {#if canSkip}
          <button class="skip" onclick={() => (pl.confirmSkip = !pl.confirmSkip)}><Tog on={pl.confirmSkip} label={t("plugins.warn.skip")} /><span>{t("plugins.warn.skip")}</span></button>
        {/if}
        <div class="wa"><Button kind="primary" onclick={acceptWarning}>{t("plugins.warn.accept")}</Button><Button onclick={cancelWarning}>{t("plugins.warn.cancel")}</Button></div>
      </div>
    {:else}
      <div class="rn-wrap"><RiskNote {official} /></div>
    {/if}
    {#if !confirming && conflicts.length}
      <div class="box" transition:slide={{ duration: 180 }}>
        <div class="wh"><Icon name="info" size={15} color="var(--warn)" /><span>{t("plugins.conflict")}</span></div>
        {#each conflicts as c (c.other.id)}
          <div class="cr">
            <div class="wb">{tf(c.wins ? "plugins.conflict.wins" : "plugins.conflict.loses", { name: c.other.name, what: what(c.parts) })}</div>
            {#if installed?.enabled}
              <Button onclick={() => (c.wins ? preferPlugin(c.other.id, m.id) : preferPlugin(m.id, c.other.id))}>{c.wins ? tf("plugins.conflict.use_other", { name: c.other.name }) : t("plugins.conflict.use_this")}</Button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
    {#if !confirming && overrides.length}
      <div class="box" transition:slide={{ duration: 180 }}>
        <div class="wh"><Icon name="info" size={15} color="rgba(255,255,255,.6)" /><span>{t("plugins.overrides.title")}</span></div>
        <div class="wb">{t("plugins.overrides.desc")}</div>
        {#if installed && parts.length}
          <!-- Each part on its own: take your setting back, the plugin stays on. -->
          {#each parts as p (p.part)}
            {@const mine = own.includes(p.part)}
            <div class="cr">
              <div class="wb" class:ol={!mine}>{t(p.label)}{#if mine}&nbsp;<span class="ownv">· {t("plugins.overrides.own")}</span>{/if}</div>
              <Button onclick={() => setOwnPart(id, p.part, !mine)}>{mine ? t("plugins.overrides.use_plugin") : t("plugins.overrides.reset")}</Button>
            </div>
          {/each}
          {#if parts.filter((p) => !own.includes(p.part)).length > 1}
            <div class="cr"><span></span><Button onclick={resetAll}>{t("plugins.overrides.reset_all")}</Button></div>
          {/if}
        {:else}
          <div class="wb ol">{what(overrides)}</div>
        {/if}
      </div>
    {/if}
    {#if installed?.look_problems?.length}
      <div class="box">
        <div class="wh"><Icon name="info" size={15} color="var(--warn)" /><span>{t("plugins.look_problems")}</span></div>
        {#each installed.look_problems as e (e)}<div class="wb mono">{e}</div>{/each}
      </div>
    {/if}
    {#if pl.failed[id]}<div class="wn" transition:slide={{ duration: 160 }}>{pl.failed[id]}</div>{/if}
    {#if installed?.stopped && installed.enabled}<div class="wn" transition:slide={{ duration: 160 }}>{tf("plugins.stopped", { e: installed.stopped })}</div>{/if}

    {#if hasPreview}
      <SectionLabel text={t("plugins.preview")} />
      <div class="pv">
        {#if preview?.app_icon}
          <div class="pvi"><img class="appicon" src={preview.app_icon} alt="" loading="lazy" /><span class="pvl">{t("plugins.part.app_icon")}</span></div>
        {/if}
        {#if previewIcons.length}
          <div class="pvi">
            <div class="icons">{#each previewIcons as [name, url] (name)}<span class="ic" title={name} style:mask-image={`url("${url}")`} style:-webkit-mask-image={`url("${url}")`}></span>{/each}</div>
            <span class="pvl">{t("plugins.part.icons")}</span>
          </div>
        {/if}
        {#if preview?.backgrounds.length}
          <div class="pvi"><div class="bgs">{#each preview.backgrounds.slice(0, 4) as b (b)}{#if /\.(mp4|webm)(\?|#|$)/i.test(b)}<video class="bg" src={b} muted loop playsinline preload="metadata"></video>{:else}<img class="bg" src={b} alt="" loading="lazy" />{/if}{/each}</div><span class="pvl">{t("plugins.does.backgrounds")}</span></div>
        {/if}
      </div>
      {#if splashArt?.length}
        <div class="pvi wide"><pre class="mono splash">{splashArt.join("\n")}</pre><span class="pvl">{t("plugins.part.splash")}</span></div>
      {/if}
    {/if}

    {#if installed}<PluginHiddenParts {id} />{/if}
    <SectionLabel text={t("plugins.details")} />
    <Rows>
      {#if installed && app.account}
        <div class="srow">
          <RowBase label={t("plugins.sync")} info={t("plugins.sync.desc")}>
            <Tog on={!installed.local_only} onchange={(v) => setLocalOnly(id, !v)} label={t("plugins.sync")} />
          </RowBase>
        </div>
      {/if}
      <div class="srow"><RowBase label={t("plugins.version")}><span class="v">{m.version}</span></RowBase></div>
      {#if installed && installed.version !== m.version}<div class="srow"><RowBase label={t("plugins.installed_version")}><span class="v">{installed.version}</span></RowBase></div>{/if}
      <div class="srow"><RowBase label={t("plugins.author")}><span class="v">{dash(m.author)}</span></RowBase></div>
      <div class="srow"><RowBase label={t("plugins.license")}><span class="v">{dash(m.license)}</span></RowBase></div>
      <div class="srow"><RowBase label={t("plugins.min_app")}><span class="v">{dash(m.min_app)}</span></RowBase></div>
      {#if m.max_app}<div class="srow"><RowBase label={t("plugins.max_app")}><span class="v">{m.max_app}</span></RowBase></div>{/if}
      {#if m.changes?.trim()}<div class="srow"><RowBase label={t("plugins.changes")}><span class="v">{m.changes}</span></RowBase></div>{/if}
      {#if installed?.installed_at}<div class="srow"><RowBase label={t("plugins.installed_on")}><span class="v">{new Date(installed.installed_at * 1000).toLocaleDateString()}</span></RowBase></div>{/if}
      <div class="srow"><RowBase label={t("plugins.repo_source")}><button class="repo-link mono v2" onclick={() => openUrl(`https://github.com/${m.repo}`)}><span>{pinned}</span><Icon name="external-link" size={12} color="rgba(255,255,255,.45)" /></button></RowBase></div>
      {#if stars != null}<div class="srow"><RowBase label={t("plugins.stars")} info={t("plugins.stars.desc")}><span class="v">{stars}</span></RowBase></div>{/if}
      {#if listing?.updated}<div class="srow"><RowBase label={t("plugins.updated")}><span class="v">{listing.updated.slice(0, 10)}</span></RowBase></div>{/if}
    </Rows>

    {#if installed && !installed.local && (versions.length > 1 || held)}
      <SectionLabel text={t("plugins.versions")} />
      <Rows>
        <div class="srow"><RowBase label={t("plugins.held")} info={t("plugins.held.desc")}><Tog on={held} onchange={(v) => setHeld(id, v)} label={t("plugins.held")} /></RowBase></div>
        {#each versions as v (v.rev)}
          <div class="srow"><RowBase label={`v${v.version}`} status={versionStatus(v)}>
            {#if busy}<Spin />
            {:else if installed.version !== v.version && v.fits}<Button onclick={() => pickVersion(v)}>{t("plugins.install")}</Button>{/if}
          </RowBase></div>
        {/each}
      </Rows>
    {/if}

    {#if m.bundle?.length}
      <SectionLabel text={t("plugins.bundle.title")} />
      <Rows>
        {#each m.bundle as b (b.id)}
          <div class="srow"><RowBase label={b.name ?? b.id} status={!b.found ? t("plugins.bundle.missing") : b.installed ? t("plugins.bundle.installed") : b.code ? t("plugins.kind.code") : undefined}>
            {#if b.found}<Button onclick={() => openPlugin(b.id)}>{t("plugins.bundle.open")}</Button>{/if}
          </RowBase></div>
        {/each}
      </Rows>
    {/if}

    {#if does.length}
      <SectionLabel text={t("plugins.does")} />
      <Rows>
        {#each does.slice(0, DOES_SHOWN) as d (d.id)}{@render doesRow(d)}{/each}
        {#if does.length > DOES_SHOWN}
          <!-- The next row faded, the button on it: like the artist page's popular songs (MoreRows.svelte). -->
          <div class="srow peek">
            <div class="peek-row" aria-hidden="true" inert>{@render doesRow(does[DOES_SHOWN])}</div>
            <div class="peek-btn"><Button onclick={openDoesAll}>{tf("plugins.does.all", { n: does.length })}</Button></div>
          </div>
        {/if}
      </Rows>
    {/if}
    {#if onWeb() && m.code}<div class="req">{t(codeOnly(m) ? "plugins.web.app_only.desc" : "plugins.web.code_off")}</div>{/if}

    {#if installed?.local && installed.log.length}
      <SectionLabel text={t("plugins.log")} />
      <Surface><div class="mono log">{#each installed.log.slice(-14) as l}<div>{l}</div>{/each}</div></Surface>
    {/if}

    {#if m.theme}
      <SectionLabel text={t("plugins.colours")} />
      <Rows>
        <div class="srow"><RowBase label={t("plugins.accent")}>{@render sw(m.theme.accent)}</RowBase></div>
        {#if m.theme.glow}<div class="srow"><RowBase label={t("plugins.glow")} info={t("plugins.glow.desc")}><span class="gl">{#each m.theme.glow as g}{@render sw(g)}{/each}</span></RowBase></div>{/if}
        <div class="srow"><RowBase label={t("plugins.base")}>{@render sw(m.theme.base)}</RowBase></div>
      </Rows>
    {/if}
  {/if}
</div>

<style>
  .col { display: flex; flex-direction: column; }
  .sk { padding-top: 14px; display: flex; flex-direction: column; gap: 10px; }
  .nf { padding: 36px 0; display: flex; flex-direction: column; align-items: center; gap: 10px; }
  .nft { font-size: calc(14px * var(--k)); font-weight: 500; color: #fff; }
  .nfd { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); }
  .head { padding-top: 6px; display: flex; flex-wrap: wrap; align-items: center; gap: 14px 16px; }
  .hx { flex: 1 1 200px; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .hact { flex: none; display: flex; align-items: center; gap: 6px; margin-left: auto; }
  .hn { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: calc(20px * var(--k)); font-weight: 600; color: #fff; }
  .hs { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .55); }
  .chips { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .desc { padding-top: 14px; font-size: calc(13.5px * var(--k)); line-height: 20px; color: rgba(255, 255, 255, .72); }
  .req { padding-top: 10px; font-size: calc(12.5px * var(--k)); line-height: 18px; color: rgba(255, 255, 255, .62); }
  .wn { padding-top: 10px; font-size: calc(12.5px * var(--k)); color: var(--warn); }
  .rn-wrap { padding-top: 10px; }
  .box { margin-top: 12px; padding: 12px 14px; border-radius: 10px; background: rgba(255, 255, 255, .035); display: flex; flex-direction: column; gap: 6px; }
  .ol { color: #fff; }
  .ownv { color: rgba(255, 255, 255, .5); }
  .cf { color: var(--warn); }
  .cr { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
  .pv { display: flex; flex-wrap: wrap; gap: 18px; padding: 4px 0 10px; }
  .pvi { display: flex; flex-direction: column; gap: 8px; align-items: flex-start; }
  .pvi.wide { padding-bottom: 6px; max-width: 100%; }
  .pvl { font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .55); }
  .appicon { width: 64px; height: 64px; border-radius: 14px; object-fit: cover; background: rgba(255, 255, 255, .04); }
  .icons { display: flex; flex-wrap: wrap; gap: 10px; min-height: 64px; align-items: center; max-width: 320px; }
  .ic { width: 24px; height: 24px; background: #fff; mask-size: contain; mask-repeat: no-repeat; mask-position: center; -webkit-mask-size: contain; -webkit-mask-repeat: no-repeat; -webkit-mask-position: center; }
  .bgs { display: flex; gap: 8px; }
  .bg { width: 96px; height: 64px; border-radius: 8px; object-fit: cover; background: rgba(255, 255, 255, .04); }
  .splash { margin: 0; padding: 12px 14px; border-radius: 10px; background: rgba(255, 255, 255, .035); font-size: calc(10px * var(--k)); line-height: 12px; color: var(--accent, #fff); overflow-x: auto; max-width: 100%; }
  .repo-link { display: inline-flex; align-items: center; gap: 6px; text-align: right; transition: color .12s; }
  .repo-link:hover { color: #fff; }
  .warn { margin-top: 16px; padding: 18px; border-radius: 10px; background: rgba(255, 255, 255, .035); display: flex; flex-direction: column; gap: 10px; animation: rise-in .2s var(--ease); }
  .wh { display: flex; align-items: center; gap: 8px; font-size: calc(14px * var(--k)); font-weight: 600; color: #fff; }
  .wb { font-size: calc(13px * var(--k)); line-height: 19px; color: rgba(255, 255, 255, .72); }
  .pm { display: flex; flex-direction: column; gap: 6px; }
  .pt { font-size: calc(13px * var(--k)); font-weight: 500; color: #fff; }
  .pi { display: flex; align-items: center; gap: 8px; font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .75); }
  .skip { padding-top: 4px; display: flex; align-items: center; gap: 10px; font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .75); }
  .wa { padding-top: 6px; display: flex; flex-wrap: wrap; gap: 8px; }
  .v { font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .75); }
  .v2 { font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .75); overflow-wrap: anywhere; }
  .log { font-size: calc(11.5px * var(--k)); line-height: 17px; color: rgba(255, 255, 255, .7); }
  .sws { display: flex; align-items: center; gap: 6px; }
  .dot { width: 14px; height: 14px; border-radius: 50%; border: 1px solid rgba(255, 255, 255, .12); }
  .gl { display: flex; gap: 12px; }
  .peek { position: relative; }
  .peek-row { pointer-events: none; user-select: none; -webkit-mask-image: linear-gradient(to bottom, rgba(0, 0, 0, .65) 0%, rgba(0, 0, 0, .28) 48%, transparent 94%); mask-image: linear-gradient(to bottom, rgba(0, 0, 0, .65) 0%, rgba(0, 0, 0, .28) 48%, transparent 94%); }
  .peek-btn { position: absolute; inset: 0; display: flex; align-items: center; justify-content: center; }
  .bar { padding-top: 6px; display: flex; }
  .srch { flex: 1 1 200px; min-width: 0; height: 34px; padding: 0 10px; display: flex; align-items: center; gap: 8px; border-radius: 8px; background: rgba(255, 255, 255, .06); }
  .srch input { flex: 1; min-width: 0; border: 0; outline: 0; background: none; font-size: calc(13px * var(--k)); color: #fff; }
  .none { padding: 24px 0; font-size: calc(13px * var(--k)); color: rgba(255, 255, 255, .55); }
</style>
