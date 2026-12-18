<script lang="ts" module>
  import { backend } from "../../api/backend";
  /** One request per site for the app run; transient errors are evicted so retries work. */
  const cache = new Map<string, Promise<string | null>>();
  const resolved = new Map<string, string | null>();
  const norm = (raw: string) => raw.trim().replace(/\.+$/, "").toLowerCase();

  export function cachedFavicon(raw: string): string | null | undefined {
    const host = norm(raw);
    return host ? resolved.get(host) : null;
  }

  export function favicon(raw: string): Promise<string | null> {
    const host = norm(raw);
    if (!host) return Promise.resolve(null);
    let p = cache.get(host);
    if (!p) {
      p = backend()
        .call<string | null>("profile_favicon", { host })
        .then(
          (u) => {
            const val = u ?? null;
            resolved.set(host, val);
            return val;
          },
          () => {
            cache.delete(host);
            return null;
          },
        );
      cache.set(host, p);
    }
    return p;
  }
</script>

<script lang="ts">
  // A link's icon: the site's favicon (fetched by the server and cached locally,
  // see accounts/favicon.rs), or Glyph's own icon while it loads or when none.
  // `plate`: the owner turned on a light plate behind it (for dark logos).
  import Icon from "../../components/Icon.svelte";
  import { faviconHost, linkIcon } from "./links";

  let { kind, value, size = 14, plate = false }: { kind: string; value: string; size?: number; plate?: boolean } = $props();
  let src = $state<string | null>(null);
  let failed = $state(false);
  $effect(() => {
    const host = faviconHost(kind, value);
    failed = false;
    if (!host) {
      src = null;
      return;
    }
    const hit = cachedFavicon(host);
    if (hit !== undefined) {
      src = hit;
      return;
    }
    src = null;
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
  .fav { flex: none; border-radius: var(--corner-sm); object-fit: contain; }
  .fav.plate { padding: 1.5px; border-radius: var(--corner-sm); background: #ececec; }
</style>
