<script lang="ts">
  // Flat icon from Glyph's own set (widgets.rs icon, docs/ICONS.md): size in px, colour = currentColor.
  // When `name` changes on a mounted icon, the old glyph morphs smoothly into the new one.
  import { untrack } from "svelte";
  import { iconMask } from "../icons";
  import { iconOv } from "../icon-overrides.svelte";

  let {
    name,
    size = 16,
    color,
    morph = true,
    class: cls = "",
    style = "",
  }: {
    name: string;
    size?: number;
    color?: string;
    morph?: boolean;
    class?: string;
    style?: string;
  } = $props();

  // A plugin's look may replace the icon, its hover-state SVG and its hover motion (icon-overrides.svelte.ts).
  const mask = $derived(iconOv.masks[name] ?? iconMask(name, iconOv.style === "filled"));
  const hoverMask = $derived(iconOv.hoverMasks[name]);
  const hover = $derived(iconOv.hovers[name]);

  let icEl: HTMLSpanElement | undefined = $state();
  let curEl: HTMLSpanElement | undefined = $state();
  let animating = $state(false);
  let revAnim: Animation | undefined;
  let hovered = false;
  let animTimer: ReturnType<typeof setTimeout> | undefined;
  let leaving = $state<{ id: number; mask: string; rot: number; scale: number; blur: number } | null>(null);
  let prevName: string | undefined;
  let prevMask = "";
  let seq = 0;
  let clearTimer: ReturnType<typeof setTimeout> | undefined;
  let curAnim: Animation | undefined;

  function reducedMotion(): boolean {
    if (typeof document === "undefined") return true;
    return !!document.querySelector(".reduce-motion");
  }

  function perfMode(): boolean {
    return typeof document !== "undefined" && document.documentElement.classList.contains("perf");
  }

  $effect(() => {
    const nextName = name;
    const nextMask = mask;
    const canMorph = morph;

    untrack(() => {
      if (prevName === undefined) {
        prevName = nextName;
        prevMask = nextMask;
        return;
      }
      if (nextName === prevName || nextMask === prevMask) {
        prevName = nextName;
        prevMask = nextMask;
        return;
      }

      const oldName = prevName;
      const oldMask = prevMask;
      prevName = nextName;
      prevMask = nextMask;

      if (!canMorph || !oldMask || !nextMask || reducedMotion()) return;

      const sameShape = `${oldName}-fill` === nextName || `${nextName}-fill` === oldName;
      const dir = oldName < nextName ? 1 : -1;
      const rot = sameShape ? 0 : 22 * dir;
      const scale = sameShape ? 0.8 : 0.42;
      const blur = perfMode() ? 0 : sameShape ? 1.5 : 2.4;

      if (clearTimer) clearTimeout(clearTimer);
      leaving = { id: ++seq, mask: oldMask, rot: -rot, scale, blur };
      clearTimer = setTimeout(() => {
        leaving = null;
        clearTimer = undefined;
      }, 220);

      if (curEl && typeof curEl.animate === "function") {
        curAnim?.cancel();
        const fromFilter = blur ? `blur(${blur}px)` : "none";
        const toFilter = blur ? "blur(0px)" : "none";
        curAnim = curEl.animate(
          [
            { opacity: 0, transform: `scale(${scale}) rotate(${rot}deg)`, filter: fromFilter },
            { opacity: 1, transform: "scale(1) rotate(0deg)", filter: toFilter },
          ],
          { duration: 260, easing: "cubic-bezier(.22, 1, .36, 1)" },
        );
      }
    });
  });

  const HOVER_DUR: Record<string, number> = {
    hop: 420, wiggle: 640, grow: 380, swing: 920, sparkle: 600, shake: 520,
    lid: 640, glow: 780, ring: 980, scan: 800,
  };

  // How the accent layer (.g.hov) gets back to rest on leave, from the end state
  // its opening animation holds (app.css): lid-open, star-lit, sparkle-turned.
  // Every closing ends at the layer's un-animated transform, so cancelling it
  // afterwards is invisible.
  const CLOSE: Record<string, { dur: number; easing: string; frames: Keyframe[] }> = {
    lid: {
      dur: 480,
      easing: "cubic-bezier(.37, 0, .63, 1)",
      frames: [
        { transform: "translate(1.4px, -3.8px) rotate(-17.5deg)" },
        { transform: "translate(.6px, -1.2px) rotate(-6deg)", offset: .5 },
        { transform: "translate(0, .5px) rotate(2.5deg)", offset: .74 },
        { transform: "translate(0, 0) rotate(-1.2deg)", offset: .89 },
        { transform: "translate(0, 0) rotate(0deg)" },
      ],
    },
    glow: {
      dur: 520,
      easing: "cubic-bezier(.22, 1, .36, 1)",
      frames: [
        { transform: "scale(1.22) rotate(72deg)" },
        { transform: "scale(1.07) rotate(84deg)", offset: .6 },
        { transform: "scale(1) rotate(90deg)" },
      ],
    },
    scan: {
      dur: 540,
      easing: "cubic-bezier(.22, 1, .36, 1)",
      frames: [
        { transform: "rotate(90deg) scale(1)" },
        { transform: "rotate(230deg) scale(1.12)", offset: .55 },
        { transform: "rotate(360deg) scale(1)" },
      ],
    },
  };

  $effect(() => {
    const el = icEl;
    const h = hover;
    if (!el || !h || !(h in HOVER_DUR)) { animating = false; return; }
    const host = el.closest('button, a, [role="button"]');
    if (!host) return;
    const dur = HOVER_DUR[h];
    // Multi-part hovers whose accent layer ends away from its start (open lid, lit
    // star, turned lens): removing the animation would snap it back to the start.
    // On leave they get their own closing motion instead (CLOSE above): the lid
    // swings down and lands, the star shrinks and settles upright, the sparkle
    // spins forward to rest. Playing the opening backwards looks wrong (the lid
    // would pop up again, the star would spin backwards).
    const closesBack = h === "lid" || h === "glow" || h === "scan";
    let done = false;
    const startClose = () => {
      clearTimeout(animTimer);
      const hovEl = el.querySelector<HTMLElement>(".g.hov");
      const a = closesBack
        ? hovEl?.getAnimations().find((x): x is CSSAnimation => x instanceof CSSAnimation && x.animationName.startsWith("ic-"))
        : undefined;
      const close = CLOSE[h];
      if (!hovEl || !a || !close) {
        animating = false;
        return;
      }
      try {
        a.cancel();
        revAnim = hovEl.animate(close.frames, { duration: close.dur, easing: close.easing, fill: "forwards" });
        animating = false;
      } catch {
        revAnim = undefined;
        animating = false;
        return;
      }
      const closingAnim = revAnim;
      animTimer = setTimeout(() => {
        closingAnim.cancel();
        if (revAnim === closingAnim) revAnim = undefined;
      }, close.dur);
    };
    const onEnter = () => {
      hovered = true;
      done = false;
      if (reducedMotion()) return;
      clearTimeout(animTimer);
      revAnim?.cancel();
      revAnim = undefined;
      animating = false;
      requestAnimationFrame(() => {
        animating = true;
        animTimer = setTimeout(() => {
          done = true;
          if (!hovered) startClose();
        }, dur);
      });
    };
    const onLeave = () => {
      hovered = false;
      const cutEarly = document.documentElement.getAttribute("data-opt-jolly-finish-icon-anims") === "false";
      if (cutEarly) {
        clearTimeout(animTimer);
        revAnim?.cancel();
        revAnim = undefined;
        animating = false;
      } else if (done) {
        startClose();
      }
      // Not done yet: the timer in onEnter finishes first, then startClose runs.
    };
    host.addEventListener("pointerenter", onEnter);
    host.addEventListener("pointerleave", onLeave);
    return () => {
      host.removeEventListener("pointerenter", onEnter);
      host.removeEventListener("pointerleave", onLeave);
      clearTimeout(animTimer);
      revAnim?.cancel();
      revAnim = undefined;
    };
  });

  $effect(() => () => {
    if (clearTimer) clearTimeout(clearTimer);
    if (animTimer) clearTimeout(animTimer);
    curAnim?.cancel();
  });
</script>

<span class="ic {cls}" bind:this={icEl} class:has-hov={!!hoverMask} data-icon-hover={hover && hover !== "none" ? hover : undefined} data-animating={animating ? "true" : undefined} style:width="{size}px" style:height="{size}px" style:color={color} {style} aria-hidden="true">
  {#if leaving}
    {#key leaving.id}
      <span
        class="g out"
        style:-webkit-mask-image={leaving.mask}
        style:mask-image={leaving.mask}
        style:--ic-rot="{leaving.rot}deg"
        style:--ic-scale={leaving.scale}
        style:--ic-blur="{leaving.blur}px"
      ></span>
    {/key}
  {/if}
  {#if mask}<span class="g" bind:this={curEl} style:-webkit-mask-image={mask} style:mask-image={mask}></span>{/if}
  {#if hoverMask}<span class="g hov" style:-webkit-mask-image={hoverMask} style:mask-image={hoverMask}></span>{/if}
</span>

<style>
  .ic { position: relative; display: inline-grid; place-items: center; flex: none; line-height: 0; }
  .g {
    grid-area: 1 / 1;
    width: 100%;
    height: 100%;
    display: block;
    background-color: currentColor;
    -webkit-mask-repeat: no-repeat;
    mask-repeat: no-repeat;
    -webkit-mask-position: center;
    mask-position: center;
    -webkit-mask-size: contain;
    mask-size: contain;
    transform-origin: center;
  }
  .g.out {
    pointer-events: none;
    animation: ic-morph-out .2s cubic-bezier(.4, 0, .2, 1) forwards;
  }
  @keyframes ic-morph-out {
    from { opacity: 1; transform: scale(1) rotate(0deg); filter: blur(0px); }
    to { opacity: 0; transform: scale(var(--ic-scale, .42)) rotate(var(--ic-rot, -22deg)); filter: blur(var(--ic-blur, 2.4px)); }
  }
</style>
