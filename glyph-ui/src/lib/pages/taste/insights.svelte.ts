import { backend } from "../../api/backend";
import type { Track } from "../../api/types";
import { app } from "../../state.svelte";

export interface Month {
  month: string;
  artists: [string, number][];
}

export interface Insights {
  months: Month[];
  current: Track[];
  dormant: Track[];
  tags: Record<string, string[]>;
}

export interface Play {
  at: number;
  track: Track;
}

export function useInsights<T extends boolean>(timeline: T) {
  type Result = T extends true ? Play[] : Insights;
  let data = $state.raw<Result | null>(null);
  // Saving any setting replaces the config object. Only the stats switch affects this query.
  const statsEnabled = $derived(app.config.stats.enabled);
  const recent = $derived(app.library.recent.find((r) => r.kind === "song")?.track.id);
  $effect(() => {
    void app.account?.handle;
    void recent;
    data = null;
    if (!statsEnabled) return;
    let active = true;
    backend().call<Result>("stats_insights", { timeline }).then((result) => {
      if (active && result) data = result;
    }).catch(() => { /* Keep the ordinary library and recommendations available. */ });
    return () => { active = false; };
  });
  return { get data() { return data; } };
}
