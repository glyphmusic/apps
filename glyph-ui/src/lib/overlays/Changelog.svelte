<script lang="ts">
  import { onMount, tick } from "svelte";
  import { fade } from "svelte/transition";
  import { fx } from "../ui.svelte";
  import { app } from "../state.svelte";
  import { t } from "../i18n.svelte";
  import Icon from "../components/Icon.svelte";
  import IconButton from "../components/IconButton.svelte";
  import IconAction from "../compact/IconAction.svelte";
  import Chip from "../components/Chip.svelte";
  import { stableVersions } from "../release-channel";
  import ReleaseNotes from "../components/ReleaseNotes.svelte";

  type Release = NonNullable<typeof app.changelogRelease>;

  async function loadReleases(): Promise<Release[]> {
    const response = await fetch(new URL("../../../../CHANGELOG.md", import.meta.url));
    if (!response.ok) throw new Error(response.statusText);
    const markdown = await response.text();
    const releases: Release[] = [];
    const update = app.update;
    if (update?.notes?.trim()) {
      releases.push({ version: update.version.replace(/^v/, ""), notes: update.notes });
    }
    for (const section of markdown.split(/^## /m)) {
      const match = /^(\d+\.\d+\.\d+) - (\d{4}-\d{2}-\d{2})\r?\n/.exec(section);
      if (!match || releases[0]?.version === match[1]) continue;
      const notes = section.slice(match[0].length)
        .replace(/^- ([^:\n]{1,48}): /gm, "- **$1**: ")
        .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
        .replace(/`([^`\n]+)`/g, "$1");
      releases.push({ version: match[1], date: match[2], notes });
    }
    return releases;
  }

  let dialog: HTMLDialogElement;
  let releases = $state(loadReleases());
  let selected = $state(0);
  let stable = $state.raw<Set<string> | null>(null);
  void stableVersions().then((s) => (stable = s));
  const detail = $derived(app.compact ? app.changelogRelease : null);
  let origin: HTMLButtonElement | undefined;
  let title: HTMLHeadingElement;
  $effect(() => {
    if (detail) title.focus({ preventScroll: true });
    else origin?.focus({ preventScroll: true });
  });
  async function toggle(release: Release, index: number, row: HTMLButtonElement) {
    if (app.compact) {
      origin = row;
      app.changelogRelease = release;
      return;
    }
    selected = selected === index ? -1 : index;
    await tick();
    if (selected === index) row.scrollIntoView({ block: "start" });
  }
  function back() { app.backFromChangelog(); }
  onMount(() => {
    dialog.showModal();
    return () => dialog.close();
  });
</script>

{#snippet channel(version: string)}
  {#if stable}<span class="channel" in:fade={{ duration: fx.reduce ? 0 : 150 }}><Chip kind="kind">{t(stable.has(version) ? "update.channel.stable" : "update.channel.latest")}</Chip></span>{/if}
{/snippet}

<dialog bind:this={dialog} class:fullscreen={app.compact} data-part="dialog" aria-labelledby="changelog-title" oncancel={(e) => { e.preventDefault(); back(); }}
  onpointerdown={(e) => { if (e.target === dialog) back(); }}>
  <div class="panel">
    <header>
      {#if app.compact}<IconAction name="arrow-left" label={t("nav.back")} onclick={back} />{/if}
      {#if detail}
        <button class="crumb" onclick={back}>{t("update.whats_new")}</button>
        <span class="separator" aria-hidden="true">/</span>
      {/if}
      <h2 bind:this={title} tabindex="-1" id="changelog-title">{detail?.version ?? t("update.whats_new")}</h2>
      {#if !app.compact}<IconButton name="x" label={t("common.close")} onclick={back} />{/if}
    </header>
    <div class="list" hidden={!!detail}>
      {#await releases}
        {t("common.loading")}
      {:then versions}
        {#each versions as release, i (release.version)}
          <button class="version" aria-expanded={app.compact ? undefined : selected === i} onclick={(e) => toggle(release, i, e.currentTarget)}>
            Glyph {release.version}
            {@render channel(release.version)}
            {#if release.date}<time datetime={release.date}>{release.date}</time>{/if}
            <span class="arrow"><Icon name={app.compact ? "chevron-right" : "chevron-down"} size={15} /></span>
          </button>
          {#if !app.compact && selected === i}
            <div class="body"><ReleaseNotes notes={release.notes} /></div>
          {/if}
        {/each}
      {:catch}
        <button class="version" onclick={() => (releases = loadReleases())}>{t("common.retry")}</button>
      {/await}
    </div>
    {#if detail}
      <div class="list detail">
        <div class="meta">{@render channel(detail.version)}{#if detail.date}<time datetime={detail.date}>{detail.date}</time>{/if}</div>
        <ReleaseNotes notes={detail.notes} />
      </div>
    {/if}
  </div>
</dialog>

<style>
  dialog { width: min(500px, calc(100vw - 32px)); max-width: none; max-height: none; margin: auto; padding: 0; border: 0; border-radius: var(--corner-lg); background: #161616; color: var(--text); }
  dialog::backdrop { background: rgba(0, 0, 0, .68); backdrop-filter: blur(10px); }
  .panel { display: flex; flex-direction: column; max-height: min(620px, calc(100dvh - 48px)); padding: 16px 10px 16px 20px; gap: 12px; }
  header, .version { display: flex; align-items: center; gap: 10px; }
  header { justify-content: space-between; padding-right: 4px; }
  h2 { margin: 0; font-size: calc(16px * var(--k)); font-weight: 600; }
  .list { overflow-y: auto; overscroll-behavior: contain; padding-right: 10px; font-size: var(--sm); color: var(--dim); }
  .version { width: 100%; padding: 10px 12px; border-radius: var(--corner-control); background: var(--hover); color: var(--text); font-weight: 600; }
  .version:hover { background: var(--active); }
  .version + .version { margin-top: 6px; }
  time, .arrow { color: var(--dim); font-weight: 400; }
  .arrow { margin-left: auto; display: flex; }
  .version[aria-expanded="true"] .arrow { transform: rotate(180deg); }
  .body { padding: 12px 0 16px; }
  dialog.fullscreen { width: 100%; height: 100dvh; border-radius: 0; overflow: hidden; background: #0a0a0a; }
  .fullscreen::backdrop { backdrop-filter: none; }
  .fullscreen .panel {
    height: 100%;
    max-height: none;
    gap: 0;
    padding: var(--safe-top, env(safe-area-inset-top)) var(--safe-right, env(safe-area-inset-right))
      0 var(--safe-left, env(safe-area-inset-left));
  }
  .fullscreen header { flex: none; height: 60px; padding: 0 16px 0 4px; justify-content: flex-start; gap: 6px; }
  .fullscreen h2 { font-size: calc(22px * var(--k)); font-weight: 700; }
  .fullscreen .list { flex: 1; padding: 0 16px calc(16px + var(--safe-bottom, env(safe-area-inset-bottom))); }
  .fullscreen .version { min-height: 46px; border-radius: var(--corner-control); }
  .crumb { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; min-height: 44px; color: var(--dim); font-size: calc(16px * var(--k)); }
  .separator { color: var(--faint); margin: 0 3px; }
  .fullscreen .separator + h2 { font-size: calc(18px * var(--k)); overflow-wrap: anywhere; }
  .channel { flex: none; font-weight: 500; }
  .meta { display: flex; align-items: center; gap: 10px; min-height: 18px; margin-bottom: 14px; }
</style>
