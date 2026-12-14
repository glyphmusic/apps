<script lang="ts">
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { backend } from "../../api/backend";
  import { drag, quietWhileMoving, sheetIn, sheetOut, shouldClose } from "../../compact/cstate.svelte";
  import ArtistAvatar from "../../components/ArtistAvatar.svelte";
  import Icon from "../../components/Icon.svelte";
  import IconButton from "../../components/IconButton.svelte";
  import { dialogFocus } from "../../dialog-focus";
  import { t, tf } from "../../i18n.svelte";
  import ModalLayer from "../../overlays/ModalLayer.svelte";
  import { app } from "../../state.svelte";
  import { fx } from "../../ui.svelte";

  let { details }: { details: NonNullable<typeof app.artistAbout> } = $props();
  let pull = $state(0);
  const title = $derived(tf("artist.about_name", { name: details.name }));
  function close() { app.artistAbout = null; }
  function zoom(node: HTMLElement, duration: number) {
    if (fx.reduce) return { duration: 0 };
    quietWhileMoving(duration);
    return scale(node, { start: .97, duration, easing: cubicOut });
  }
  function enter(node: HTMLElement) {
    return app.compact ? sheetIn(node) : zoom(node, 180);
  }
  function leave(node: HTMLElement) {
    return app.compact ? sheetOut(node) : zoom(node, 140);
  }
</script>

<div class="overlay" class:mobile={app.compact}>
  <div class="shade" transition:fade|global={{ duration: fx.reduce ? 0 : 160 }}></div>
  <ModalLayer dim={0} onbackdrop={close}>
    <div class="panel" data-part="dialog" role="dialog" aria-modal="true" aria-label={title} tabindex="-1"
      use:dialogFocus={".content"} in:enter|global out:leave|global
      class:settle={!pull && !fx.reduce} style:transform={pull ? `translateY(${pull}px)` : undefined}
      use:drag={{
        axis: "y", onlyAtTop: () => app.compact,
        move: (_, dy) => pull = Math.max(0, dy),
        end: (_, dy, _vx, vy) => { if (shouldClose(dy, vy)) close(); else pull = 0; },
      }}>
      <header>
        {#if app.compact}<span class="handle"></span>{/if}
        <ArtistAvatar name={details.name} size={40} />
        <h2>{title}</h2>
        <IconButton name="x" size={18} box={app.compact ? 44 : 34} label={t("common.close")} notip={app.compact} onclick={close} />
      </header>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (the scroll region needs keyboard focus even without links) -->
      <div class="content scroll" role="region" aria-label={t("artist.about")} tabindex="0">
        {#if details.tags.length}
          <div class="tags">
            {#each details.tags as tag}<span>{tag}</span>{/each}
          </div>
        {/if}
        {#if details.bio}<p>{details.bio}</p>{/if}
        {#if details.links.length}
          <div class="links">
            {#each details.links as link}
              <button onclick={() => backend().call("open_url", { url: link.url }).catch(() => {})}>
                {link.label || link.url}<Icon name="external-link" size={14} />
              </button>
            {/each}
          </div>
        {/if}
      </div>
    </div>
  </ModalLayer>
</div>

<style>
  .overlay { position: fixed; inset: 0; z-index: 80; pointer-events: none; }
  .shade { position: absolute; inset: 0; background: rgba(0,0,0,.55); }
  .panel { display: flex; flex-direction: column; width: min(520px, 100vw - 32px); max-height: min(640px, 100% - 32px); background: #161616; border-radius: 14px; overflow: hidden; overflow-wrap: anywhere; }
  header { position: relative; flex: none; display: flex; align-items: center; gap: 12px; padding: 18px 14px 16px 20px; }
  h2 { flex: 1; min-width: 0; margin: 0; font-size: var(--lg); font-weight: 650; color: var(--text); line-height: 1.25; display: -webkit-box; line-clamp: 2; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .content { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding: 0 20px 20px; }
  .content > * + * { margin-top: 16px; }
  p { margin: 0; font-size: var(--md); line-height: 1.6; color: rgba(255,255,255,.85); white-space: pre-line; user-select: text; }
  .tags, .links { display: flex; flex-wrap: wrap; gap: 6px; }
  .tags span { padding: 4px 9px; border-radius: 6px; background: var(--hover); font-size: var(--xs); color: var(--dim); }
  .links button { display: inline-flex; align-items: center; gap: 6px; padding: 0 12px; min-height: 34px; border-radius: 8px; background: var(--hover); color: var(--text); font-size: var(--sm); font-weight: 550; transition: background-color .12s, transform .14s var(--ease); }
  .links button:hover { background: var(--active); }
  .links button:active { transform: scale(.96); }
  .mobile { --titlebar-h: 0px; }
  .mobile .panel { align-self: flex-end; width: min(100%, var(--sheet-max)); max-height: min(86%, 100% - var(--safe-top, env(safe-area-inset-top)) - 12px); border-radius: 16px 16px 0 0; padding-bottom: var(--safe-bottom, env(safe-area-inset-bottom)); }
  .mobile .panel.settle { transition: transform .24s var(--ease); }
  .mobile header { padding: 24px 12px 14px 20px; touch-action: none; }
  .handle { position: absolute; top: 10px; left: calc(50% - 18px); width: 36px; height: 4px; background: var(--ghost); border-radius: 2px; }
  .mobile .links button { min-height: 42px; }
</style>
