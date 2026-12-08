<script lang="ts">
  // Small card under a titlebar mark, in the tutorial card's style
  // (CoachMark.svelte: #202024, curved pointer, x to close). "mode": local
  // mode is on, says so and switches. "status": what of Glyph is down, with a
  // way to the full Settings > Status page. Closes on a click outside or Esc.
  import { onMount } from "svelte";
  import { drop, smoothSize } from "../motion";
  import Icon from "../components/Icon.svelte";
  import { app } from "../state.svelte";
  import { t, tf } from "../i18n.svelte";
  import { gstatus } from "../glyph-status.svelte";
  import { PLAY_PARTS, partLocal, playMode, playModeNow, reportedDown, setPartLocal, setPlayMode, tempLocalParts } from "../play-mode.svelte";
  import { adv } from "../settings/advanced.svelte";

  let { kind, anchor, onclose }: { kind: "mode" | "status"; anchor: HTMLElement; onclose: () => void } = $props();

  let card: HTMLDivElement | undefined = $state();
  let pos = $state({ left: 0, top: 0, arrow: 0 });
  const W = 324;

  function place() {
    const r = anchor.getBoundingClientRect();
    const cx = r.left + r.width / 2;
    const left = Math.max(12, Math.min(window.innerWidth - W - 12, cx - W / 2));
    pos = { left, top: r.bottom + 14, arrow: cx - left };
  }

  onMount(() => {
    place();
    const down = (e: PointerEvent) => {
      const n = e.target as Node;
      if (!card?.contains(n) && !anchor.contains(n)) onclose();
    };
    const key = (e: KeyboardEvent) => { if (e.key === "Escape") { e.stopPropagation(); onclose(); } };
    window.addEventListener("pointerdown", down, true);
    window.addEventListener("keydown", key, true);
    window.addEventListener("resize", place);
    return () => {
      window.removeEventListener("pointerdown", down, true);
      window.removeEventListener("keydown", key, true);
      window.removeEventListener("resize", place);
    };
  });

  const mode = $derived(playMode());
  const data = $derived(gstatus.data);
  const svcName = (s: { id: string; name: string }) => (t(`gstatus.svc.${s.id}`) !== `gstatus.svc.${s.id}` ? t(`gstatus.svc.${s.id}`) : s.name);
  // Parts that run here only while the status page reports the server or
  // the Companion down (play-mode.svelte.ts): said above the normal choice.
  const temp = $derived(tempLocalParts());
  const tempBody = $derived.by(() => {
    if (!temp.length) return "";
    if (reportedDown().server) return tf("mode.temp.server", { parts: temp.map((p) => t(`mode.part.${p}`)).join(", ") });
    return t("mode.temp.companion");
  });
  const title = $derived(kind === "mode"
    ? t(`mode.${temp.length ? "temp." : ""}${(temp.length ? playModeNow() : mode) === "device" ? "local" : "mixed"}.title`)
    : data ? t(`gstatus.overall.${data.overall}`) : "");
</script>

<div
  class="pop ink-light"
  bind:this={card}
  use:smoothSize={{ axis: "y", clip: false }}
  role="dialog"
  aria-label={title}
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  style:width="{W}px"
  in:drop={{ duration: 220, y: -8, from: 0.94 }}
  out:drop={{ duration: 130 }}
>
  <svg class="arrow" style:left="{pos.arrow}px" width="32" height="13" viewBox="0 0 32 13" aria-hidden="true">
    <path d="M0 13.5 L0 12.5 C7 12.5 11 1.5 16 1.5 C21 1.5 25 12.5 32 12.5 L32 13.5 Z" fill="#202024" />
    <path d="M0 12.5 C7 12.5 11 1.5 16 1.5 C21 1.5 25 12.5 32 12.5" fill="none" stroke="rgba(255, 255, 255, .07)" stroke-width="1" />
  </svg>
  <div class="head">
    <span class="title">{title}</span>
    <button type="button" class="x" aria-label={t("common.cancel")} onclick={onclose}><Icon name="x" size={14} /></button>
  </div>
  {#if kind === "mode"}
    {#if temp.length}
      <p class="body temp"><Icon name="hourglass" size={14} />{tempBody}</p>
    {/if}
    {#if temp.length && mode === "server"}
      <!-- Saved choice is the server: nothing else to explain. -->
    {:else}
      <p class="body">{t(mode === "device" ? "mode.local.body" : "mode.mixed.body")}</p>
    {/if}
    {#if adv.on}
      <!-- Advanced settings: each part on its own. -->
      <div class="parts">
        {#each PLAY_PARTS as part (part)}
          {@const loc = partLocal(part)}
          <div class="part">
            <span class="pl">{t(`mode.part.${part}`)}</span>
            <div class="seg" role="radiogroup" aria-label={t(`mode.part.${part}`)}>
              <button type="button" class:on={!loc} role="radio" aria-checked={!loc} onclick={() => setPartLocal(part, false)}><Icon name="server" size={13} />{t("mode.server")}</button>
              <button type="button" class:on={loc} class:loc role="radio" aria-checked={loc} onclick={() => setPartLocal(part, true)}><Icon name="monitor" size={13} />{t("mode.device")}</button>
            </div>
          </div>
        {/each}
      </div>
    {:else}
      <div class="opts" class:three={mode === "custom"} role="radiogroup" aria-label={t("sp.playback.mode")}>
        {#each ["server", "device"] as const as opt (opt)}
          {@const on = mode === opt}
          <button type="button" class="opt" class:on role="radio" aria-checked={on} onclick={() => setPlayMode(opt)}>
            <Icon name={opt === "server" ? "server" : "monitor"} size={17} color={on && opt === "device" ? "var(--local)" : undefined} />
            <span>{t(`sp.playback.mode.${opt}`)}</span>
          </button>
        {/each}
        {#if mode === "custom"}
          <button type="button" class="opt on" role="radio" aria-checked="true">
            <Icon name="sliders-horizontal" size={17} color="var(--local)" />
            <span>{t("mode.mixed")}</span>
          </button>
        {/if}
      </div>
    {/if}
  {:else if data}
    {@const bad = data.services.filter((s) => (s.shown_state ?? s.state) === "down" || (s.shown_state ?? s.state) === "slow")}
    {#if data.message}<p class="body">{data.message.text}</p>{/if}
    {#if bad.length}
      <div class="svcs">
        {#each bad as s (s.id)}
          {@const st = s.shown_state ?? s.state}
          <div class="svc"><span>{svcName(s)}</span><span class="st {st}">{t(`gstatus.state.${st}`)}</span></div>
        {/each}
      </div>
    {/if}
    <button type="button" class="more" onclick={() => { onclose(); app.openSettings("status"); }}>
      {t("gstatus.all")}<Icon name="chevron-right" size={14} />
    </button>
  {/if}
</div>

<style>
  .pop { --local: hsl(212 95% 62%); position: fixed; z-index: 90; padding: 14px 16px 14px; border-radius: 14px; background: #202024; border: 1px solid rgba(255, 255, 255, .07); box-shadow: 0 20px 48px rgba(0, 0, 0, .72); display: flex; flex-direction: column; gap: 8px; }
  .arrow { position: absolute; top: -13px; margin-left: -16px; display: block; overflow: visible; pointer-events: none; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .title { display: flex; align-items: center; gap: 8px; min-width: 0; font-size: calc(14px * var(--k)); font-weight: 600; color: rgba(255, 255, 255, .95); }
  .x { width: 24px; height: 24px; border-radius: 6px; display: grid; place-items: center; color: rgba(255, 255, 255, .45); transition: background-color .12s, color .12s; flex: none; }
  .x:hover { background: rgba(255, 255, 255, .08); color: #fff; }
  .body { margin: 0; font-size: calc(12.5px * var(--k)); line-height: 1.48; color: rgba(255, 255, 255, .64); overflow-wrap: anywhere; }
  .body.temp { display: flex; gap: 8px; align-items: flex-start; color: rgba(255, 255, 255, .82); }
  .body.temp :global(.ic) { flex: none; margin-top: 2px; color: var(--local); }
  .opts { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-top: 4px; }
  .opt { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 11px 6px; border-radius: 10px; background: rgba(255, 255, 255, .04); font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .7); white-space: nowrap; min-width: 0; transition: background-color .12s, color .12s; }
  .opt:hover { background: rgba(255, 255, 255, .09); color: #fff; }
  /* No outlines (like the Settings pickers): the picked one is the lighter one. */
  .opt.on { background: rgba(255, 255, 255, .13); color: #fff; font-weight: 600; }
  .opts.three { grid-template-columns: repeat(3, 1fr); }
  .parts { display: flex; flex-direction: column; gap: 8px; margin-top: 4px; }
  .part { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .pl { font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .8); min-width: 0; }
  .seg { flex: none; display: flex; padding: 2px; gap: 2px; border-radius: 8px; background: rgba(255, 255, 255, .05); }
  .seg button { display: inline-flex; align-items: center; gap: 5px; height: 26px; padding: 0 9px; border-radius: 6px; font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .55); transition: background-color .12s, color .12s; }
  .seg button:hover { color: #fff; }
  .seg button.on { background: rgba(255, 255, 255, .12); color: #fff; }
  .seg button.on.loc { color: var(--local); }
  .svcs { display: flex; flex-direction: column; gap: 6px; margin-top: 2px; }
  .svc { display: flex; justify-content: space-between; gap: 10px; font-size: calc(12.5px * var(--k)); color: rgba(255, 255, 255, .8); }
  .st.down { color: var(--danger); }
  .st.slow { color: var(--warn); }
  .more { align-self: flex-start; display: inline-flex; align-items: center; gap: 4px; height: 29px; margin-top: 4px; padding: 0 11px; border-radius: 8px; background: rgba(255, 255, 255, .06); font-size: calc(12px * var(--k)); color: rgba(255, 255, 255, .8); transition: background-color .12s, color .12s; }
  .more:hover { background: rgba(255, 255, 255, .11); color: #fff; }
</style>
