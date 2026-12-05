<script lang="ts" module>
  import { backend } from "../../api/backend";
  /** One request per site for the whole app run (null = the site has no icon). */
  const cache = new Map<string, Promise<string | null>>();
  export function favicon(host: string): Promise<string | null> {
    let p = cache.get(host);
    if (!p) {
      p = backend().call<string | null>("profile_favicon", { host }).then((u) => u ?? null, () => null);
      cache.set(host, p);
    }
    return p;
  }
</script>

<script lang="ts">
  // A link's icon: the site's favicon (fetched by the server, see
  // accounts/favicon.rs), or Glyph's own icon while it loads or when none.
  // `plate`: the owner turned on a light plate behind it (for dark logos).
  import Icon from "../../components/Icon.svelte";
  import { faviconHost, linkIcon } from "./links";

  let { kind, value, size = 14, plate = false }: { kind: string; value: string; size?: number; plate?: boolean } = $props();
  let src = $state<string | null>(null);
  let failed = $state(false);
  $effect(() => {
    const host = faviconHost(kind, value);
    src = null;
    failed = false;
    if (!host) return;
    let alive = true;
    favicon(host).then((u) => { if (alive) src = u; });
    return () => { alive = false; };
  });
</script>

{#if src && !failed}
  <img class="fav" class:plate {src} alt="" draggable="false" style:width="{size}px" style:height="{size}px" onerror={() => (failed = true)} />
{:else}
  <Icon name={linkIcon(kind)} {size} />
{/if}

<style>
  .fav { flex: none; border-radius: 3px; object-fit: contain; }
  .fav.plate { padding: 1.5px; border-radius: 4px; background: #ececec; }
</style>
