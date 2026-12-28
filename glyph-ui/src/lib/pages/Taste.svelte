<script lang="ts" module>
  import type { TasteProfile as TP } from "../api/types";
  const TASTE_FRESH_MS = 60_000;
  let cachedTaste: { profile: TP; at: number; sig: string } | null = null;
</script>

<script lang="ts">
  import { artistLine, watchArtists } from "../state/track-artists.svelte";
  // Visible Taste Profile page (/taste): genres, moods, listening habits
  // (time-of-day, completion/skip rate, version/style preferences), interactive
  // Likes & Dislikes ("Mag ich / Mag ich nicht"), and optional server
  // collaborative recommendations. Follows DESIGN.md flat UI rules.
  import { untrack } from "svelte";
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { trackKey, type TasteProfile, type Track } from "../api/types";
  import BackPill from "./lists/BackPill.svelte";
  import ArtistName from "./lists/ArtistName.svelte";
  import SectionTitle from "../components/SectionTitle.svelte";
  import Button from "../components/Button.svelte";
  import Icon from "../components/Icon.svelte";
  import SwapText from "../components/SwapText.svelte";
  import ArtistAvatar from "../components/ArtistAvatar.svelte";
  import Cover from "../components/Cover.svelte";
  import EmptyState from "../components/EmptyState.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import SkeletonSwap from "../components/SkeletonSwap.svelte";
  import Tile from "./stats/Tile.svelte";
  import Segmented from "../settings/Segmented.svelte";
  import TasteRate from "./taste/TasteRate.svelte";
  import Evolution from "./taste/Evolution.svelte";
  import { clearSound } from "../audio-intelligence.svelte";
  import SoundProfile from "./taste/SoundProfile.svelte";
  import GenreDonut, { SHADES } from "./taste/GenreDonut.svelte";
  import ChartButton from "./share/ChartButton.svelte";
  import { artistRow } from "./stats/cards";
  import type { ChartCard } from "./share/chart-card";
  import MoodRadar from "./taste/MoodRadar.svelte";
  import DayClock from "./taste/DayClock.svelte";
  import ArtistPodium from "./stats/ArtistPodium.svelte";

  // Easy (rate random songs) is the default; Advanced shows every detail.
  const VIEW_KEY = "glyph:taste-view";
  let view = $state<"easy" | "advanced">(
    typeof localStorage !== "undefined" && localStorage.getItem(VIEW_KEY) === "advanced" ? "advanced" : "easy",
  );
  function setView(v: "easy" | "advanced") {
    view = v;
    try { localStorage.setItem(VIEW_KEY, v); } catch { /* ignore */ }
  }
  const viewOptions = $derived([
    { value: "easy" as const, label: t("taste.view.easy") },
    { value: "advanced" as const, label: t("taste.view.advanced") },
  ]);

  let profile = $state<TasteProfile | null>(cachedTaste?.profile ?? null);
  let loading = $state(!cachedTaste);
  let refreshing = $state(false);

  const tasteEnabled = $derived(app.config?.taste?.enabled !== false);
  const serverCollab = $derived(app.config?.taste?.server_collab !== false);
  const tasteSig = $derived(
    `${tasteEnabled ? 1 : 0}|${serverCollab ? 1 : 0}|${app.tastePickerOpen ? 1 : 0}|${app.library.liked.length}|${app.library.followed.length}|${app.library.hidden_artists?.length ?? 0}|${app.library.disliked_tracks?.length ?? 0}`,
  );

  function setProfile(next: TasteProfile, sig = tasteSig) {
    profile = next;
    cachedTaste = { profile: next, at: Date.now(), sig };
  }

  async function loadProfile(sig = tasteSig, force = false) {
    if (!force && cachedTaste && cachedTaste.sig === sig && Date.now() - cachedTaste.at < TASTE_FRESH_MS) {
      profile = cachedTaste.profile;
      loading = false;
      return;
    }
    loading = !profile;
    try {
      const res = await backend().call<TasteProfile>("taste_profile");
      if (res) setProfile(res, sig);
    } catch {
      /* ignore */
    } finally {
      loading = false;
    }
  }

  let lastRefresh = untrack(() => app.pageRefresh);
  // Reload whenever Taste opens, config toggles, or library changes after Taste Picker closes.
  $effect(() => {
    const sig = tasteSig;
    const force = lastRefresh !== app.pageRefresh;
    lastRefresh = app.pageRefresh;
    untrack(() => void loadProfile(sig, force));
  });

  async function refresh() {
    if (refreshing) return;
    refreshing = true;
    try {
      const res = await backend().call<TasteProfile>("taste_refresh");
      if (res) setProfile(res);
      app.toast(t("taste.toast.refreshed"), "ok");
    } finally {
      refreshing = false;
    }
  }

  async function setTagPref(tag: string, cur: number, target: 1 | -1) {
    const next = cur === target ? null : target;
    const res = await backend().call<TasteProfile>("taste_tag_feedback", { tag, preference: next });
    if (res) setProfile(res);
  }

  const DEFAULT_ODD_STYLES = new Set(["karaoke", "instrumental", "8d", "nightcore", "sped_up", "slowed", "cover"]);

  async function cycleVersion(
    style: string,
    curFeedback: number,
    curState: "prefer" | "avoid" | "neutral",
    plays: number,
    skips: number,
  ) {
    // Cycle cleanly so every click transitions to a new visible state:
    // neutral -> prefer (1) -> avoid (-1) -> neutral (null);
    // default-odd styles (which default to avoid when unplayed) toggle avoid <-> prefer.
    const defaultIsAvoid = DEFAULT_ODD_STYLES.has(style) && plays <= skips;
    let next: number | null;
    if (curState === "neutral") {
      next = 1;
    } else if (curState === "prefer") {
      next = curFeedback > 0 && defaultIsAvoid ? null : -1;
    } else {
      next = curFeedback < 0 && !defaultIsAvoid ? null : 1;
    }
    const res = await backend().call<TasteProfile>("taste_version_feedback", { style, preference: next });
    if (res) setProfile(res);
  }

  async function restoreArtist(name: string, kind: string) {
    if (kind === "hidden") {
      await backend().call("toggle_hidden_artist", { name });
    }
    await backend().call("recommend_feedback", { artist: name, preference: null });
    await loadProfile(tasteSig, true);
  }

  async function restoreTrack(track: Track) {
    const res = await backend().call<TasteProfile>("taste_dislike_track", { track, disliked: false });
    if (res) setProfile(res);
  }

  function confirmReset() {
    app.confirm = {
      title: t("taste.reset.title"),
      body: t("taste.reset.body"),
      ok: t("taste.reset.ok"),
      danger: true,
      run: async () => {
        const res = await backend().call<TasteProfile>("taste_reset");
        clearSound();
        if (res) setProfile(res);
        app.toast(t("taste.toast.reset"), "info");
      },
    };
  }

  const periodLabels = $derived([
    t("taste.period.morning"),
    t("taste.period.afternoon"),
    t("taste.period.evening"),
    t("taste.period.night"),
  ]);
  const periodHours = $derived([
    t("taste.period.morning.hours"),
    t("taste.period.afternoon.hours"),
    t("taste.period.evening.hours"),
    t("taste.period.night.hours"),
  ]);
  type VState = "prefer" | "avoid" | "neutral";
  function versionState(v: { feedback: number; score: number }): VState {
    if (v.feedback > 0 || (v.feedback === 0 && v.score > 0.15)) return "prefer";
    if (v.feedback < 0 || (v.feedback === 0 && v.score < -0.25)) return "avoid";
    return "neutral";
  }
  /** Styles sorted into three rows (prefer / neutral / avoid), empty rows left out. */
  const versionGroups = $derived(
    (["prefer", "neutral", "avoid"] as VState[])
      .map((st) => ({ st, items: (profile?.habits.versions ?? []).filter((v) => versionState(v) === st) }))
      .filter((g) => g.items.length),
  );
  const peakIdx = $derived.by(() => {
    const p = profile?.habits.peak_period;
    return p === "morning" ? 0 : p === "afternoon" ? 1 : p === "evening" ? 2 : 3;
  });
  const varietyLabel = $derived.by(() => {
    const v = profile?.habits.variety_score ?? 0;
    if (v >= 0.72) return t("taste.variety.high");
    if (v >= 0.4) return t("taste.variety.medium");
    return t("taste.variety.focused");
  });
  const isServerMode = $derived(profile?.mode === "server" || profile?.mode === "hybrid");
  const modeLabel = $derived(
    isServerMode
      ? t("taste.mode.server")
      : profile?.mode === "off"
        ? t("taste.mode.off")
        : t("taste.mode.local"),
  );
  function toggleLocalOptOut() {
    app.setConfig((c) => {
      c.taste = {
        ...c.taste,
        enabled: c.taste?.enabled ?? true,
        server_collab: !(c.taste?.server_collab ?? true),
        metadata_enrichment: c.taste?.metadata_enrichment ?? true,
      };
    });
  }
  const intentMode = $derived(profile?.intent?.mode ?? "balanced");
  // The Rust core leaves out empty lists, so both may be missing; a genre and
  // a mood can share a name, so dedupe for the keyed each.
  const intentTags = $derived(
    [...new Set([...(profile?.intent?.focus_genres ?? []), ...(profile?.intent?.focus_moods ?? [])])].slice(0, 5),
  );
  // Charts as pictures.
  function genresCard(): ChartCard {
    const all = profile!.top_genres;
    return { title: t("taste.genres.title"), chart: {
      kind: "ring", total: `${all[0].share_pct}%`, whole: Math.max(100, all.reduce((s, g) => s + g.share_pct, 0)),
      slices: all.slice(0, SHADES.length).map((g, i) => ({ label: g.name, value: g.share_pct, color: "var(--accent)", alpha: SHADES[i] })),
    } };
  }
  function moodsCard(): ChartCard {
    const moods = profile!.moods.slice(0, 8);
    return { title: t("taste.moods.title"), chart: moods.length >= 3
      ? { kind: "radar", axes: moods.map((m) => ({ name: m.name, value: m.score, note: `${m.share_pct}%` })) }
      : { kind: "bars", rows: moods.map((m) => ({ name: m.name, share: m.share_pct / 100 })) } };
  }
  function dayCard(): ChartCard {
    const v = profile!.habits.time_of_day, sum = Math.max(1, v.reduce((a, b) => a + b, 0)), max = Math.max(1, ...v);
    return { title: t("taste.habits.time_title"), chart: { kind: "bars", rows: v.map((x, i) => ({ name: periodLabels[i], share: x / sum, fill: x / max, note: periodHours[i] })) } };
  }
  function likesCard(): ChartCard {
    return { title: t("taste.likes.title"), chart: { kind: "list", round: true, rows: profile!.liked_artists.slice(0, 10).map((a) => artistRow(a.name, { sub: a.genres.slice(0, 2).join(" · ") })) } };
  }
  const empty = $derived(
    !!profile &&
      profile.signals_count === 0 &&
      !profile.top_genres.length &&
      !profile.liked_artists.length &&
      !profile.disliked_artists.length &&
      !profile.disliked_tracks.length,
  );
</script>

<div class="pg">
  <BackPill />

  <!-- Header: title + Easy / Advanced on the left, actions on the right.
       Phone: the switch fills the row, the actions sit under it (a label only
       on the main one). Where the data is kept (local / server) is shown in
       the footer, next to its switch. -->
  <div class="head">
    <div class="hl">
      {#if !app.compact}<SectionTitle heading title={t("taste.title")} />{/if}
      {#if tasteEnabled}
        <div class="segw"><Segmented value={view} options={viewOptions} onpick={setView} fill={app.compact} /></div>
      {/if}
      {#if app.compact}
        <Button kind="round" icon="settings" title={t("nav.settings")} onclick={() => app.openSettings("playback")} />
      {/if}
    </div>
    {#if !app.compact || (tasteEnabled && view === "advanced")}
      <div class="hacts">
        {#if tasteEnabled && view === "advanced"}
          <Button icon="sparkles" kind="primary" class="tune" onclick={() => (app.tastePickerOpen = true)}>{t("taste.tune")}</Button>
          {#if app.compact}
            <Button kind="round" icon="refresh-cw" title={t("taste.refresh")} disabled={refreshing} onclick={refresh} />
          {:else}
            <Button icon="refresh-cw" disabled={refreshing} onclick={refresh}>{t("taste.refresh")}</Button>
          {/if}
        {/if}
        {#if !app.compact}
          <Button icon="settings" onclick={() => app.openSettings("playback")}>{t("nav.settings")}</Button>
        {/if}
      </div>
    {/if}
  </div>

  {#if !tasteEnabled}
    <div class="off">
      <EmptyState icon="sparkles" title={t("taste.off.title")} sub={t("taste.off.sub")} />
      <Button kind="primary" onclick={() => app.setConfig((c) => { if (!c.taste) c.taste = { enabled: true, server_collab: true, metadata_enrichment: true }; else c.taste.enabled = true; })}>
        {t("taste.enable")}
      </Button>
    </div>
  {:else if view === "easy"}
    <TasteRate />
  {:else}
    <SkeletonSwap loading={loading && !profile}>
      {#snippet skeleton()}
        <div class="tiles">{#each [0, 1, 2, 3] as i (i)}<div class="sk"><Skeleton w="100%" h={88} radius={12} id="taste-{i}" /></div>{/each}</div>
      {/snippet}

      {#if empty}
        <div class="off">
          <EmptyState icon="sparkles" title={t("taste.empty.title")} sub={t("taste.empty.sub")} />
          <Button kind="primary" icon="sparkles" onclick={() => (app.tastePickerOpen = true)}>{t("taste.tune")}</Button>
        </div>
      {:else if profile}
        <div class="body">
          <!-- Summary Tiles -->
          <div class="tiles">
            <Tile
              label={t("taste.tile.completion")}
              value={profile.habits.total_plays + profile.habits.total_skips > 0 ? `${Math.round(profile.habits.completion_rate * 100)}%` : "-"}
              sub={tf("taste.tile.skip_rate", { pct: Math.round(profile.habits.early_skip_rate * 100) })}
              ring={profile.habits.total_plays + profile.habits.total_skips > 0 ? profile.habits.completion_rate : null}
            />
            <Tile
              label={t("taste.tile.peak")}
              value={periodLabels[peakIdx]}
              sub={t(`taste.period.${profile.habits.peak_period}.hours`)}
              delay={40}
            />
            <Tile
              label={t("taste.tile.variety")}
              value={varietyLabel}
              sub={tf("taste.tile.artists_count", { n: profile.liked_artists.length })}
              delay={80}
            />
            <Tile
              label={t("taste.tile.profile")}
              value={`${Math.round(profile.confidence * 100)}%`}
              sub={tf("taste.tile.signals", { n: profile.signals_count })}
              ring={profile.confidence}
              delay={120}
            />
          </div>

          {#if app.config.stats.enabled}<Evolution />{/if}
          <SoundProfile />
          <!-- Who and what you like most first (like yearly recaps do), then
               moods and the live session, then habits, then what you avoid. -->
          <div class="two">
            <section class="sec">
              <SectionTitle icon="thumbs-up" title={t("taste.likes.title")}>
                {#if profile.liked_artists.length}<ChartButton card={likesCard} />{/if}
              </SectionTitle>
              <div class="card list">
                {#if !profile.liked_artists.length}
                  <div class="muted">{t("taste.likes.empty")}</div>
                {:else}
                  <ArtistPodium items={profile.liked_artists.slice(0, 3).map((a) => ({ name: a.name, sub: a.genres.slice(0, 2).join(" · ") || null }))} />
                  {#each profile.liked_artists.slice(3, 10) as a, i (a.name)}
                    <button type="button" class="arow" onclick={() => app.openArtistPage(a.name)}>
                      <ArtistAvatar name={a.name} size={app.compact ? 40 : 32} />
                      <span class="atx">
                        <span class="an"><ArtistName name={a.name} badge={13} /></span>
                        {#if a.genres.length || a.reasons.length}
                          <span class="ameta trunc">
                            {[...a.genres, ...a.reasons.slice(0, 2).map((r) => t(`taste.reason.${r}`))].join(" · ")}
                          </span>
                        {/if}
                      </span>
                      <span class="mini-track"><span class="fill" style:width="{Math.max(10, a.score * 100)}%" style:animation-delay="{i * 25}ms"></span></span>
                    </button>
                  {/each}
                {/if}
              </div>
            </section>
            <section class="sec">
              <SectionTitle icon="music-2" title={t("taste.genres.title")}>
                {#if profile.top_genres.length}<ChartButton card={genresCard} />{/if}
              </SectionTitle>
              <div class="card">
                {#if !profile.top_genres.length}
                  <div class="muted gpad">{t("taste.genres.empty")}</div>
                {:else}
                  <GenreDonut genres={profile.top_genres} onpref={setTagPref} />
                {/if}
              </div>
            </section>
          </div>

          <div class="two">
            <section class="sec">
              <SectionTitle icon="sparkles" title={t("taste.moods.title")}>
                {#if profile.moods.length}<ChartButton card={moodsCard} />{/if}
              </SectionTitle>
              <div class="card pad">
                {#if !profile.moods.length}
                  <div class="muted">{t("taste.moods.empty")}</div>
                {:else if profile.moods.length >= 3}
                  <MoodRadar moods={profile.moods} onboost={(m) => setTagPref(m.name, m.feedback, 1)} />
                {:else}
                  <div class="moods">
                    {#each profile.moods as m (m.name)}
                      <button
                        type="button"
                        class="mpill"
                        class:liked={m.feedback > 0}
                                                onclick={() => setTagPref(m.name, m.feedback, 1)}
                      >
                        <span>{m.name}</span>
                        <span class="mpct mono">{m.share_pct}%</span>
                      </button>
                    {/each}
                  </div>
                {/if}
                <div class="subnote">{t("taste.moods.hint")}</div>
                {#if profile.top_eras?.length}
                  <div class="eras">
                    <span class="eralbl">{t("taste.eras.title")}</span>
                    {#each profile.top_eras as era (era.name)}
                      <span class="itag">{era.name} · {era.share_pct}%</span>
                    {/each}
                  </div>
                {/if}
              </div>
            </section>
            {#if profile.intent}
            <section class="sec">
              <SectionTitle icon="activity" title={t("taste.intent.title")} />
              <div class="card intent-card">
                <div class="intent-main">
                  <div class="intent-head">
                    <span class="intent-pill"><SwapText text={t(`taste.intent.mode.${intentMode}`)} /></span>
                    {#if profile.intent.vibe_pivot}
                      <span class="intent-pivot">{t("taste.intent.vibe_pivot")}</span>
                    {/if}
                  </div>
                  <div class="intent-desc">{t(`taste.intent.desc.${intentMode}`)}</div>
                  {#if intentTags.length}
                    <div class="intent-tags">
                      {#each intentTags as tag (tag)}
                        <span class="itag">{tag}</span>
                      {/each}
                    </div>
                  {/if}
                </div>
                <div class="intent-meters">
                  <div class="meter">
                    <div class="mlbl"><span>{t("taste.intent.energy")}</span><span class="mono">{Math.round(profile.intent.energy * 100)}%</span></div>
                    <span class="track"><span class="fill" style:width="{Math.max(8, Math.round(profile.intent.energy * 100))}%"></span></span>
                  </div>
                  <div class="meter">
                    <div class="mlbl"><span>{t("taste.intent.novelty")}</span><span class="mono">{Math.round(profile.intent.novelty * 100)}%</span></div>
                    <span class="track"><span class="fill" style:width="{Math.max(8, Math.round(profile.intent.novelty * 100))}%"></span></span>
                  </div>
                </div>
              </div>
            </section>
            {/if}
          </div>

          <div class="two">
            <section class="sec">
              <SectionTitle icon="clock" title={t("taste.habits.time_title")}>
                {#if profile.habits.time_of_day.some((v) => v > 0)}<ChartButton card={dayCard} />{/if}
              </SectionTitle>
              <div class="card cbox">
                <DayClock
                  values={profile.habits.time_of_day}
                  labels={periodLabels}
                  hours={periodHours}
                  genres={profile.habits.day_genres ?? null}
                  peak={peakIdx}
                />
                {#if profile.habits.day_genres?.some((g) => g.length)}
                  <div class="subnote dnote">{t("taste.habits.day_hint")}</div>
                {/if}
              </div>
            </section>
            <section class="sec">
              <SectionTitle icon="sliders-horizontal" title={t("taste.versions.title")} />
              <div class="card pad">
                <div class="subnote">{t("taste.versions.hint")}</div>
                <div class="vgroups">
                  {#each versionGroups as g (g.st)}
                    <div class="vrow">
                      <span class="vlbl {g.st}">{t(`taste.version.state_${g.st}`)}</span>
                      <div class="vgrid">
                        {#each g.items as v (v.style)}
                          <button
                            type="button"
                            class="vpill {g.st}"
                            onclick={() => cycleVersion(v.style, v.feedback, g.st, v.plays, v.skips)}
                          >{t(`taste.version.${v.style}`)}</button>
                        {/each}
                      </div>
                    </div>
                  {/each}
                </div>
              </div>
            </section>
          </div>

          <div class="two">
            <section class="sec">
              <SectionTitle icon="thumbs-down" title={t("taste.dislikes.title")} />
              <div class="card list">
                {#if !profile.disliked_artists.length && !profile.disliked_tracks.length && !profile.avoided_genres.length}
                  <div class="muted">{t("taste.dislikes.empty")}</div>
                {:else}
                  {#each profile.disliked_artists as d (d.name)}
                    <div class="drow">
                      <ArtistAvatar name={d.name} size={app.compact ? 40 : 30} />
                      <span class="atx">
                        <span class="an"><ArtistName name={d.name} badge={13} /></span>
                        <span class="ameta trunc">
                          {d.kind === "high_skips"
                            ? tf("taste.dislike.high_skips", { n: d.skips })
                            : t(`taste.dislike.${d.kind}`)}
                        </span>
                      </span>
                      <button type="button" class="undo" onclick={() => restoreArtist(d.name, d.kind)} aria-label={t("taste.restore")}>
                        <Icon name="rotate-ccw" size={13} color="var(--dim)" />
                      </button>
                    </div>
                  {/each}

                  {#each profile.disliked_tracks.slice(0, 8) as tr (trackKey(tr))}
                    <div class="drow">
                      <Cover track={tr} size={app.compact ? 40 : 30} radius={6} />
                      <span class="atx">
                        <span class="an trunc">{tr.title}</span>
                        <span class="ameta trunc" use:watchArtists={tr}>{artistLine(tr)}</span>
                      </span>
                      <button type="button" class="undo" onclick={() => restoreTrack(tr)} aria-label={t("taste.restore")}>
                        <Icon name="rotate-ccw" size={13} color="var(--dim)" />
                      </button>
                    </div>
                  {/each}

                  {#if profile.avoided_genres.length}
                    <div class="avtags">
                      {#each profile.avoided_genres as ag (ag.name)}
                        <button type="button" class="avchip" onclick={() => setTagPref(ag.name, ag.feedback, -1)}>
                          <span>{ag.name}</span>
                          <Icon name="x" size={11} color="var(--dim)" />
                        </button>
                      {/each}
                    </div>
                  {/if}
                {/if}
              </div>
            </section>
            <section class="sec">
              <SectionTitle icon="users" title={t("taste.collab.title")} />
              {#if !serverCollab}
                <div class="card pad collab-off">
                  <div class="ctext">
                    <div class="ctitle">{t("taste.collab.off_title")}</div>
                    <div class="csub">{t("taste.collab.off_sub")}</div>
                  </div>
                  <Button onclick={() => app.setConfig((c) => { if (!c.taste) c.taste = { enabled: true, server_collab: true, metadata_enrichment: true }; else c.taste.server_collab = true; })}>
                    {t("taste.collab.enable")}
                  </Button>
                </div>
              {:else if !profile.collab_recs.length}
                <div class="card pad">
                  <div class="muted">{t("taste.collab.empty")}</div>
                </div>
              {:else}
                <div class="cgrid">
                  {#each profile.collab_recs.slice(0, 8) as rec, i (rec.artist)}
                    <button type="button" class="ccard" style:animation-delay="{i * 40}ms" onclick={() => app.openArtistPage(rec.artist)}>
                      <ArtistAvatar name={rec.artist} size={64} />
                      <span class="an trunc"><ArtistName name={rec.artist} badge={13} /></span>
                      {#if rec.because_of?.length}
                        <span class="ameta clamp">{tf("taste.collab.because", { artists: rec.because_of.slice(0, 2).join(", ") })}</span>
                      {:else if rec.genres?.length}
                        <span class="ameta clamp">{rec.genres.slice(0, 2).join(" · ")}</span>
                      {/if}
                    </button>
                  {/each}
                </div>
              {/if}
            </section>
          </div>

          <!-- Where the data lives + switch + reset: one card, the actions as rows. -->
          <div class="card footer">
            <div class="note">
              <span class="mode" class:hybrid={isServerMode}>
                <Icon name={isServerMode ? "globe" : profile.mode === "off" ? "eye-off" : "lock"} size={12} color={isServerMode ? "var(--accent)" : "var(--dim)"} />
                <SwapText text={modeLabel} />
              </span>
              <span class="nt">{t(serverCollab ? "taste.note.server" : "taste.note.local")}</span>
            </div>
            <div class="factions">
              <button type="button" class="frow" onclick={toggleLocalOptOut}>
                <Icon name={serverCollab ? "lock" : "globe"} size={16} color="var(--dim)" />
                <span>{t(serverCollab ? "taste.switch_local" : "taste.switch_server")}</span>
              </button>
              <button type="button" class="frow danger" onclick={confirmReset}>
                <Icon name="rotate-ccw" size={16} color="var(--danger)" />
                <span>{t("taste.reset.button")}</span>
              </button>
            </div>
          </div>
        </div>
      {/if}
    </SkeletonSwap>
  {/if}
</div>

<style>
  .pg, .body { display: flex; flex-direction: column; gap: 24px; min-width: 0; }
  .head { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 12px; }
  .hl { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
  .hacts { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .mode {
    height: 24px;
    padding: 0 9px;
    border-radius: 6px;
    background: rgba(255, 255, 255, .07);
    color: var(--dim);
    font-size: calc(11.5px * var(--k));
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    vertical-align: middle;
  }
  .mode.hybrid { background: color-mix(in srgb, var(--accent) 16%, rgba(255, 255, 255, .05)); color: var(--text); }
  .off { display: flex; flex-direction: column; align-items: flex-start; gap: 14px; }
  .tiles { display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 10px; }
  .tiles > :global(*) { min-width: 0; }
  .sk { flex: 1; min-width: 150px; }
  .two { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 14px; }
  :global(html.compact) .two { grid-template-columns: minmax(0, 1fr); }
  @media (max-width: 820px) {
    .two { grid-template-columns: minmax(0, 1fr); }
  }
  .sec { display: flex; flex-direction: column; gap: 10px; min-width: 0; }
  .card { background: var(--card); border-radius: 12px; min-width: 0; }
  .list { display: flex; flex-direction: column; gap: 2px; padding: 10px; }
  .pad { padding: 14px 16px; display: flex; flex-direction: column; gap: 12px; }
  .cbox { padding: 16px 18px; }
  .muted { font-size: var(--sm); color: var(--faint); padding: 8px 4px; }
  .subnote { font-size: var(--xs); color: var(--faint); }
  .gpad { padding: 14px 16px; }
  .fb { display: flex; align-items: center; gap: 2px; flex: none; }
  .moods { display: flex; flex-wrap: wrap; gap: 8px; }
  .mpill {
    height: 32px;
    padding: 0 12px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--accent) calc(12% + var(--s, 0.5) * 24%), rgba(255, 255, 255, .05));
    color: var(--text);
    font-size: calc(13px * var(--k));
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    transition: transform .14s var(--ease), background-color .14s;
  }
  .mpill:hover { transform: translateY(-1px); }
  .mpill.liked { background: var(--accent); color: #000; font-weight: 600; }
  .mpill.liked .mpct { color: rgba(0, 0, 0, .7); }
  .mpct { font-size: calc(11px * var(--k)); color: var(--dim); }
  :global(html.compact) .cgrid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .dnote { margin-top: 14px; }
  .vgroups { display: flex; flex-direction: column; gap: 10px; }
  .vrow { display: flex; align-items: flex-start; gap: 12px; }
  .vlbl { width: 64px; flex: none; padding-top: 7px; font-size: var(--xs); font-weight: 600; color: var(--faint); }
  .vlbl.prefer { color: var(--accent); }
  .vrow .vgrid { flex: 1; min-width: 0; }
  .vgrid { display: flex; flex-wrap: wrap; gap: 6px; }
  .vpill {
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    background: rgba(255, 255, 255, .06);
    color: var(--dim);
    font-size: calc(12px * var(--k));
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    transition: background-color .14s ease-out, color .14s ease-out;
  }
  .vpill:hover { background: rgba(255, 255, 255, .11); color: var(--text); }
  .vpill.prefer { background: color-mix(in srgb, var(--accent) 22%, rgba(255, 255, 255, .06)); color: var(--text); }
  .vpill.avoid { background: rgba(255, 255, 255, .035); color: var(--faint); }
  .arow, .drow {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 46px;
    padding: 0 8px;
    border-radius: 8px;
    text-align: left;
    min-width: 0;
  }
  .arow { transition: background-color .12s ease-out; }
  .arow:hover { background: rgba(255, 255, 255, .05); }
  .atx { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 1px; }
  .an { font-size: var(--md); font-weight: 500; color: var(--text); min-width: 0; }
  .ameta { font-size: var(--xs); color: var(--dim); }
  .undo { width: 28px; height: 28px; border-radius: 7px; display: grid; place-items: center; flex: none; }
  .undo:hover { background: rgba(255, 255, 255, .09); }
  .avtags { display: flex; flex-wrap: wrap; gap: 6px; padding: 8px 6px 2px; }
  .avchip {
    height: 26px;
    padding: 0 9px;
    border-radius: 6px;
    background: rgba(255, 255, 255, .06);
    color: var(--dim);
    font-size: calc(12px * var(--k));
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .avchip:hover { background: rgba(255, 255, 255, .12); color: var(--text); }
  .collab-off { flex-direction: row; align-items: center; justify-content: space-between; flex-wrap: wrap; }
  .ctext { display: flex; flex-direction: column; gap: 3px; min-width: 0; flex: 1; }
  .ctitle { font-size: var(--md); font-weight: 500; color: var(--text); }
  .csub { font-size: var(--sm); color: var(--dim); }
  .cgrid { display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: 10px; }
  .ccard {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 16px 10px 14px;
    border-radius: 12px;
    background: var(--card);
    text-align: center;
    min-width: 0;
    animation: rise-in .3s var(--ease) both;
    transition: background-color .14s ease-out;
  }
  .ccard:hover { background: var(--card-hover); }
  .ccard .an { max-width: 100%; margin-top: 4px; }
  .clamp { display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .footer { display: flex; flex-direction: column; gap: 10px; padding: 14px 16px 8px; }
  .note { display: flex; flex-direction: column; align-items: flex-start; gap: 8px; font-size: var(--xs); line-height: 1.5; color: var(--dim); }
  .factions { display: flex; flex-wrap: wrap; gap: 2px 8px; margin: 0 -8px; }
  .frow { height: 36px; padding: 0 8px; border-radius: 8px; display: inline-flex; align-items: center; gap: 10px; font-size: var(--sm); color: var(--text); transition: background-color .12s ease-out; }
  .frow:hover { background: rgba(255, 255, 255, .06); }
  .frow.danger { color: var(--danger); }
  .track { flex: 1; height: 5px; border-radius: 3px; background: rgba(255, 255, 255, .07); overflow: hidden; }
  .mini-track { width: 72px; flex: none; height: 4px; border-radius: 2px; background: rgba(255, 255, 255, .07); overflow: hidden; }
  .fill { display: block; height: 100%; border-radius: 3px; background: var(--accent); transform-origin: left; animation: fillin .35s var(--ease) both; }
  @keyframes fillin { from { transform: scaleX(0); } to { transform: scaleX(1); } }
  .meter .track { flex: none; }
  .intent-card { padding: 14px 16px; display: flex; flex-direction: column; gap: 16px; }
  .intent-main { display: flex; flex-direction: column; gap: 6px; min-width: 0; }
  .intent-head { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .intent-pill {
    height: 24px;
    padding: 0 10px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--accent) 20%, rgba(255, 255, 255, .05));
    color: var(--text);
    font-size: calc(12px * var(--k));
    font-weight: 600;
    display: inline-flex;
    align-items: center;
  }
  .intent-pivot {
    height: 22px;
    padding: 0 8px;
    border-radius: 6px;
    background: rgba(255, 255, 255, .08);
    color: var(--dim);
    font-size: calc(11px * var(--k));
    display: inline-flex;
    align-items: center;
  }
  .intent-desc { font-size: var(--sm); color: var(--dim); }
  .intent-tags { display: flex; flex-wrap: wrap; gap: 6px; padding-top: 2px; }
  .itag {
    height: 24px;
    padding: 0 9px;
    border-radius: 6px;
    background: rgba(255, 255, 255, .06);
    color: var(--dim);
    font-size: calc(11.5px * var(--k));
    display: inline-flex;
    align-items: center;
  }
  .intent-meters { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px; }
  .meter { display: flex; flex-direction: column; gap: 5px; }
  .mlbl { display: flex; justify-content: space-between; font-size: var(--xs); color: var(--dim); }
  .eras { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; padding-top: 4px; }
  .eralbl { font-size: var(--xs); color: var(--faint); margin-right: 4px; }

  /* Hover lifts only where there is a mouse. */
  @media (hover: none) {
    .mpill:hover { transform: none; }
  }

  /* Phone: one column, the switch across the width, bigger touch targets. */
  :global(html.compact) .pg { gap: 20px; padding-bottom: 24px; }
  :global(html.compact) .body { gap: 20px; }
  :global(html.compact) .head { flex-direction: column; align-items: stretch; gap: 8px; }
  :global(html.compact) .hl { flex-wrap: nowrap; gap: 8px; }
  :global(html.compact) .segw { flex: 1; min-width: 0; }
  :global(html.compact) .hacts { flex-wrap: nowrap; }
  :global(html.compact) .hacts :global(.tune) { flex: 1; height: 36px; }
  :global(html.compact) .tiles { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  :global(html.compact) .tiles :global(.tile) { padding: 14px; }
  :global(html.compact) .tiles :global(.tile .v) { font-size: calc(22px * var(--k)); }
  :global(html.compact) .off { align-items: stretch; }
  :global(html.compact) .list { padding: 6px; }
  :global(html.compact) .undo:active { background: rgba(255, 255, 255, .09); }
  :global(html.compact) .arow, :global(html.compact) .drow { height: 56px; }
  :global(html.compact) .arow:active { background: rgba(255, 255, 255, .05); }
  :global(html.compact) .mini-track { display: none; }
  :global(html.compact) .undo { width: 36px; height: 36px; border-radius: 8px; }
  :global(html.compact) .mpill, :global(html.compact) .vpill { height: 36px; }
  :global(html.compact) .avchip { height: 32px; }
  :global(html.compact) .collab-off :global(.btn) { width: 100%; }
  :global(html.compact) .factions { flex-direction: column; }
  :global(html.compact) .frow { height: 48px; width: 100%; }
  :global(html.compact) .frow:active { background: rgba(255, 255, 255, .05); }
</style>
