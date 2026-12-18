<script lang="ts" generics="P extends Record<string, any> = any">
  import type { Component } from "svelte";
  import { loadLazy, peekLazy, type LazyLoader } from "../lazy.svelte";
  import { t } from "../i18n.svelte";

  let {
    load,
    props,
    propagateError = false,
    onfail,
  }: {
    load: LazyLoader<P>;
    props?: P;
    propagateError?: boolean;
    onfail?: (err: unknown) => void;
  } = $props();

  let loaded = $state<{ load: LazyLoader<P>; comp: Component<P, any, any> } | null>(null);
  let failed = $state<{ load: LazyLoader<P>; err: unknown } | null>(null);
  let attempt = $state(0);

  $effect(() => {
    void attempt;
    const loader = load;
    const hit = peekLazy(loader);
    if (hit) {
      loaded = { load: loader, comp: hit };
      failed = null;
      return;
    }
    let alive = true;
    void loadLazy(loader).then(
      (comp) => {
        if (!alive) return;
        loaded = { load: loader, comp };
        failed = null;
      },
      (err) => {
        if (!alive) return;
        console.error("[lazy]", err);
        failed = { load: loader, err };
        onfail?.(err);
      },
    );
    return () => { alive = false; };
  });

  const Resolved = $derived.by(() => {
    const loader = load;
    if (propagateError && failed && failed.load === loader) throw failed.err;
    const hit = peekLazy(loader);
    if (hit) return hit;
    return loaded && loaded.load === loader ? loaded.comp : undefined;
  });

  const loadFailed = $derived(!propagateError && !onfail && failed !== null && failed.load === load);
</script>

{#if Resolved}
  <Resolved {...(props as P)} />
{:else if loadFailed}
  <button type="button" class="lazy-retry" onclick={() => { failed = null; attempt += 1; }}>{t("common.retry")}</button>
{/if}

<style>
  .lazy-retry {
    margin: 16px auto;
    padding: 6px 14px;
    border-radius: var(--corner-control);
    background: var(--panel);
    border: 1px solid var(--border);
    color: var(--text);
    font-size: var(--sm);
    cursor: pointer;
    display: block;
  }
</style>
