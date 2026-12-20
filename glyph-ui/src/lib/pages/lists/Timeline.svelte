<script lang="ts">
  import { artistLine, watchArtists } from "../../state/track-artists.svelte";
  import { app } from "../../state.svelte";
  import { t, tf, getLang } from "../../i18n.svelte";
  import { press } from "../../ui.svelte";
  import Cover from "../../components/Cover.svelte";
  import Icon from "../../components/Icon.svelte";
  import DetailDialog from "./DetailDialog.svelte";
  import type { Play } from "../taste/insights.svelte";

  let { plays }: { plays: Play[] } = $props();
  let selected = $state("");
  const date = $derived(new Intl.DateTimeFormat(getLang(), { dateStyle: "medium" }));
  const hour = $derived(new Intl.DateTimeFormat(getLang(), { timeStyle: "short" }));
  const days = $derived.by(() => {
    const result = new Map<string, Play[][]>();
    for (const play of plays) {
      if (!app.allowed(play.track)) continue;
      const key = date.format(play.at * 1000);
      const sessions = result.get(key) ?? [];
      const prev = sessions.at(-1)?.at(-1);
      if (!prev || prev.at - play.at > 30 * 60) sessions.push([]);
      sessions.at(-1)!.push(play);
      result.set(key, sessions);
    }
    return result;
  });
  const day = $derived(days.has(selected) ? selected : [...days.keys()][0]);
  const time = (play: Play) => hour.format(play.at * 1000);

  function close() { app.timelinePlays = null; }
  function openSession(session: Play[]) {
    const title = day + " · " + time(session[session.length - 1]);
    close();
    app.openSection({ title, icon: "clock", tracks: session.slice().reverse().map(p => p.track) });
  }
</script>

<DetailDialog title={t("timeline.title")} {close} initial="[aria-pressed=true]">
  <div class="days">
    {#each [...days.keys()] as item (item)}
      <button use:press aria-pressed={day === item} onclick={(e) => {
        selected = item;
        e.currentTarget.scrollIntoView({ block: "nearest", inline: "nearest" });
      }}>{item}</button>
    {/each}
  </div>
  {#key day}
    <div class="sessions scroll">
      {#each days.get(day) ?? [] as session}
        {@const first = session[session.length - 1]}
        <button class="session" use:press onclick={() => openSession(session)}>
          <Cover track={first.track} size={42} radius={6} />
          <span class="info">
            <span class="time">{time(first)}{session.length > 1 ? " / " + time(session[0]) : ""}</span>
            <span class="trunc" use:watchArtists={first.track}>{artistLine(first.track)} · {first.track.title}</span>
          </span>
          <span>{session.length === 1 ? "1 " + t("search.kind.song") : tf("common.n_songs", { n: session.length })}</span>
          <Icon name="chevron-right" size={15} />
        </button>
      {/each}
    </div>
  {/key}
</DetailDialog>

<style>
  .days { display: flex; flex: none; overflow-x: auto; scrollbar-width: thin; gap: 6px; padding: 2px 20px 10px; }
  button { color: var(--dim); font-size: var(--sm); transition: transform .18s, background .18s, color .18s; }
  .days button { flex: none; min-height: 36px; border-radius: 8px; padding: 0 12px; background: var(--hover); }
  .days button[aria-pressed=true] { color: #000; background: var(--text); }
  button:global(.pressing) { transform: scale(.98); }
  .sessions { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 0 10px 12px; }
  .session { display: flex; align-items: center; width: 100%; gap: 10px; padding: 9px 10px; border-radius: 10px; font-size: var(--xs); }
  .info { display: flex; flex-direction: column; flex: 1; min-width: 0; text-align: left; gap: 3px; font-size: var(--sm); }
  .time { font-variant-numeric: tabular-nums; color: var(--text); font-weight: 600; font-size: var(--md); }
  @media (hover: hover) {
    button:hover { color: var(--text); }
    .session:hover { background: var(--hover); }
  }
</style>
