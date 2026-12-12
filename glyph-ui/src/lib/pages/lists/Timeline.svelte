<script lang="ts">
  import { app } from "../../state.svelte";
  import { t, tf, getLang } from "../../i18n.svelte";
  import { press, fx } from "../../ui.svelte";
  import { slide } from "svelte/transition";
  import Button from "../../components/Button.svelte";
  import Icon from "../../components/Icon.svelte";
  import { useInsights, type Play } from "../taste/insights.svelte";

  const insights = useInsights(true);
  let open = $state(false);
  let selected = $state("");
  const date = $derived(new Intl.DateTimeFormat(getLang(), { dateStyle: "medium" }));
  const hour = $derived(new Intl.DateTimeFormat(getLang(), { timeStyle: "short" }));
  const days = $derived.by(() => {
    const result = new Map<string, Play[][]>();
    for (const play of insights.data ?? []) {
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
</script>

{#if day}
  <div class="timeline">
    <Button icon="clock" onclick={() => open = !open}>{t("timeline.title")}</Button>
    {#if open}
      <div transition:slide={{ duration: fx.reduce ? 0 : 180 }}>
        <div class="days">
          {#each [...days.keys()] as item (item)}
            <button use:press aria-pressed={day === item} onclick={() => selected = item}>{item}</button>
          {/each}
        </div>
        {#each days.get(day) ?? [] as session}
          {@const first = session[session.length - 1]}
          {@const name = day + " · " + time(first)}
          <button class="session" use:press onclick={() => app.openSection({ title: name, icon: "clock", tracks: session.slice().reverse().map((p) => p.track) })}>
            <span>{time(first)}{session.length > 1 ? " / " + time(session[0]) : ""}</span>
            <span class="trunc">{first.track.artist} · {first.track.title}</span>
            <span>{tf("common.n_songs", { n: session.length })}</span>
            <Icon name="chevron-right" size={14} />
          </button>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .timeline { margin: 10px 0; min-width: 0; }
  .days { display: flex; overflow-x: auto; scrollbar-width: thin; gap: 6px; padding: 10px 0; }
  button { flex: none; height: 32px; border-radius: 8px; padding: 0 10px; color: var(--dim); font-size: var(--sm);
    background: var(--hover); transition: transform .18s, background .18s, color .18s; }
  button:hover { color: var(--text); }
  button[aria-pressed=true] { color: #000; background: var(--text); }
  button:global(.pressing) { transform: scale(.98); }
  .session { display: flex; align-items: center; width: 100%; gap: 8px; height: 44px; margin-bottom: 5px; font-size: var(--xs); }
  .trunc { flex: 1; text-align: left; color: var(--text); font-size: var(--sm); }
</style>
