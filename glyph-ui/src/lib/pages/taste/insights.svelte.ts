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
  /** Songs played between 22 and 5 o'clock local time, newest first. Missing from an older backend. */
  night?: Track[];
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
  const account = $derived(app.account?.handle);
  const recent = $derived(app.library.recent.find((r) => r.kind === "song")?.track.id);
  // Another account or switched off statistics: nothing from before may stay.
  $effect(() => {
    void account;
    void statsEnabled;
    data = null;
  });
  // A new song only refreshes the answer. The old one stays until then, so
  // the pages do not take their cards down and build them again.
  $effect(() => {
    void account;
    void recent;
    if (!statsEnabled) return;
    let active = true;
    backend().call<Result>("stats_insights", { timeline }).then((result) => {
      if (active && result) data = result;
    }).catch(() => { /* Keep the ordinary library and recommendations available. */ });
    return () => { active = false; };
  });
  return { get data() { return data; } };
}
