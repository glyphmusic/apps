<script lang="ts">
  import { tick } from "svelte";
  import { app } from "../../state.svelte";
  import { backend } from "../../api/backend";
  import type { ChartTarget, DiscoveredProfile, PublicSearch } from "../../api/types";
  import { t, tf } from "../../i18n.svelte";
  import { imageOf } from "../../collab.svelte";
  import { fx } from "../../ui.svelte";
  import ExpandableRows from "../../components/ExpandableRows.svelte";
  import Skeleton from "../../components/Skeleton.svelte";
  import Avatar from "../profile/Avatar.svelte";
  import { profileError } from "../profile/crop.svelte";
  import Icon from "../../components/Icon.svelte";
  import HomeSection from "./HomeSection.svelte";

  let { profiles, targets, pending, refresh }: {
    profiles: DiscoveredProfile[]; targets: ChartTarget[]; pending: boolean; refresh: () => void;
  } = $props();
  let panel: HTMLDivElement;
  let filter = $state("");
  let query = $state("");
  let busy = $state("");
  let searching = $state(false);
  let results = $state<NonNullable<PublicSearch["profiles"]>>([]);
  const term = $derived(query.trim());
  const taste = $derived(app.config.taste?.enabled !== false);
  const similar = $derived(taste ? profiles.filter((p) => p.match_percent != null && p.match_percent > 0) : []);
  const mutual = $derived(profiles.filter((p) => p.mutual));
  const options = $derived([
    ...(similar.length ? [{ value: "similar", label: t("discover.similar"), icon: "radio", rows: similar }] : []),
    { value: "public", label: t("discover.public"), icon: "users", rows: profiles },
    ...(mutual.length ? [{ value: "mutual", label: t("profile.match.mutual"), icon: "users", rows: mutual }] : []),
    ...targets.map((target, i) => ({
      value: JSON.stringify([target.artist, target.title]),
      label: tf("discover.fans", { name: target.title ?? target.artist }),
      icon: target.title ? "music-2" : "user-round",
      rows: profiles.filter((p) => p.fans.includes(i)),
    })).filter((o) => o.rows.length),
  ]);
  const PREVIEW = 4;
  const defaultFilter = $derived(similar.length >= PREVIEW ? "similar" : "public");
  const active = $derived(options.find((o) => o.value === filter) ?? options.find((o) => o.value === defaultFilter)!);
  const shown = $derived(term ? results : active.rows);
  const loading = $derived(term ? searching : pending);

  function pick(key: string) {
    query = "";
    filter = key;
  }
  export async function meet(index: number) {
    const target = targets[index];
    if (!target) return;
    pick(JSON.stringify([target.artist, target.title]));
    await tick();
    panel?.scrollIntoView({ block: "nearest", behavior: fx.reduce ? "instant" : "smooth" });
  }
  $effect(() => {
    const q = term;
    void app.pageRefresh;
    results = [];
    searching = false;
    if (!q || app.settingsOpen) return;
    let active = true;
    searching = true;
    const timer = setTimeout(() => {
      backend().call<PublicSearch>("playlist_search", { q }).then((data) => {
        if (active) results = (data?.profiles ?? []).filter((p) => p.handle !== app.account?.handle);
      }).catch((e) => { if (active) app.toastProblem(profileError(e)); })
        .finally(() => { if (active) searching = false; });
    }, 250);
    return () => { active = false; clearTimeout(timer); };
  });

  async function follow(p: DiscoveredProfile) {
    if (busy) return;
    busy = p.handle;
    try {
      await backend().call("profile_follow", { handle: p.handle, on: !p.follows });
      refresh();
    } catch (e) { app.toastProblem(profileError(e)); }
    finally { busy = ""; }
  }
</script>

<div bind:this={panel} class="people">
  <HomeSection section="people" title={t("discover.find")} icon="users"
    loadingPicker={!term && pending}
    picker={!term && options.length > 1 ? { value: active.value, options, onpick: pick } : undefined}>
    <label class="field">
      <Icon name="search" size={17} color="var(--dim)" />
      <input type="search" bind:value={query} maxlength="21" placeholder={t("discover.search")}
        aria-label={t("discover.search")} spellcheck="false" autocapitalize="off" autocomplete="off" />
    </label>
    {#if loading}
      <div class="slots" aria-busy="true" aria-label={t("common.loading")}>
        {#each Array(PREVIEW + 1) as _, i}
          <div class="placeholder">
            <Skeleton w={44} h={44} round id="person-{i}" />
            <Skeleton w={76 + 12 * i} h={13} id="handle-{i}" />
            <div class="action"><Skeleton w={74} h={32} radius={8} id="follow-{i}" /></div>
          </div>
        {/each}
      </div>
    {:else if term && !results.length}
      <span class="hint">{t("search.none.title")}</span>
    {:else}
      {#key term || active.value}
        <ExpandableRows count={shown.length} preview={PREVIEW} moreLabel={t("home.show_all")}>
          {#snippet row(i: number)}
            {@const hit = shown[i]}
            {@const person = profiles.find((p) => p.handle === hit.handle)}
            <div class="person">
              <button class="identity" onclick={() => app.openProfilePage(hit.handle)}>
                <Avatar src={imageOf(hit.handle, hit.avatar)} size={44} flat />
                <span class="bio">
                  <span class="trunc">@{hit.handle}</span>
                  {#if person?.artists.length}
                    <span class="artists trunc">{person.artists.join(" · ")}</span>
                  {/if}
                </span>
              </button>
              {#if person}
                {#if taste && person.match_percent != null}
                  <span class="match" title={t("match.title")}>{person.match_percent}%</span>
                {/if}
                <button class="follow" class:on={person.follows} disabled={!!busy} aria-pressed={person.follows}
                  aria-label={(person.follows ? t("artist.unfollow") : t("artist.follow")) + " @" + hit.handle}
                  onclick={() => follow(person)}>
                  <Icon name={person.follows ? "check" : "plus"} size={14} color="currentColor" />
                  {t(person.follows ? "artist.following" : "artist.follow")}
                </button>
              {:else}
                <Icon name="chevron-right" size={15} color="var(--dim)" />
              {/if}
            </div>
          {/snippet}
        </ExpandableRows>
      {/key}
    {/if}
  </HomeSection>
</div>

<style>
  .people { min-width: 0; scroll-margin: 20px; }
  .field, .person, .identity, .follow { display: flex; align-items: center; gap: 12px; }
  .field { margin: 10px 0 6px; height: 40px; padding: 0 12px; background: var(--hover); border-radius: 10px; }
  .field:focus-within { background: var(--active); }
  input { appearance: none; border: 0; outline: none; flex: 1; background: transparent; color: var(--text); min-width: 0; font-size: var(--sm); }
  input::placeholder, .hint, .artists { color: var(--dim); font-size: var(--sm); font-weight: 500; }
  .slots { display: grid; gap: 2px; }
  .placeholder { display: flex; gap: 12px; align-items: center; height: 60px; }
  .action { margin-left: auto; }
  .person { animation: fade-in .2s var(--ease) both; margin: 0 -8px; padding: 0 8px; border-radius: 10px; }
  .person:hover { background: var(--hover); }
  .identity { flex: 1; min-width: 0; text-align: left; padding: 8px 0; }
  .bio { display: grid; min-width: 0; gap: 2px; font-size: var(--md); font-weight: 600; }
  .match { color: var(--accent); font-size: var(--sm); font-weight: 600; }
  .follow { gap: 5px; background: var(--text); color: rgb(var(--ink-inv)); border-radius: 8px;
    min-height: 32px; padding: 0 10px; font-size: var(--sm); font-weight: 600; }
  .follow.on { background: var(--active); color: var(--text); }
  :global(html.compact) .person, :global(html.compact) .identity { gap: 8px; }
</style>
