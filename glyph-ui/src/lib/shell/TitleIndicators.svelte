<script lang="ts">
  import { scale } from "svelte/transition";
  import Icon from "../components/Icon.svelte";
  import { fx, holdMenu, tip } from "../ui.svelte";
  import { t } from "../i18n.svelte";
  import { onWeb } from "../web";
  import { playMode, playModeNow, tempLocalParts } from "../play-mode.svelte";
  import { connectionInfo, modeLabel, pins, titleHidden, titleMenu, watchConnection, type TitlePop } from "./indicators.svelte";

  let { pop = $bindable(), mobile = false }: { pop: TitlePop | null; mobile?: boolean } = $props();
  const temp = $derived(!onWeb() && tempLocalParts().length > 0);
  const server = $derived((onWeb() ? playMode() : playModeNow()) === "server");
  const mode = $derived(modeLabel());
  const info = $derived(connectionInfo());
  $effect(() => { if (!titleHidden.connection) return watchConnection(); });
  const label = $derived(`${t("connection.title")} · ${info.label}${info.ms === undefined ? "" : ` · ${info.ms} ms`}`);
  const bars = $derived(info.state === "good" ? 4 : info.state === "slow" ? 2 : info.state === "poor" ? 1 : 0);

  function toggle(kind: "connection" | "mode", e: MouseEvent) {
    pop = pop?.kind === kind ? null : { kind, anchor: e.currentTarget as HTMLElement };
  }
  // Right-click, and press and hold on the phone.
  const connectionMenu = (e: MouseEvent) => { pop = null; titleMenu(e, "connection", t("connection.title")); };
  const modeMenu = (e: MouseEvent) => { pop = null; titleMenu(e, "mode", mode); };
</script>

{#if !titleHidden.connection && (pins.connection || pop?.kind === "connection" || info.warn)}
  <button type="button" class="indicator {info.state}" class:mobile data-no-drag
    transition:scale={{ duration: fx.reduce ? 0 : 150, start: 0.85 }}
    aria-label={label} aria-haspopup="dialog" aria-expanded={pop?.kind === "connection"}
    use:tip={pop?.kind === "connection" ? undefined : { label, tap: false }}
    onmousedown={(e) => e.stopPropagation()} onclick={(e) => toggle("connection", e)}
    oncontextmenu={connectionMenu} use:holdMenu={connectionMenu}>
    <svg width="18" height="18" viewBox="0 0 18 18" aria-hidden="true" fill="currentColor">
      {#each [4, 8, 12, 16] as h, i}
        <rect x={i * 5} y={17 - h} width="3" height={h} rx="1.25" opacity={i < bars || info.state === "unknown" ? 1 : 0.24} />
      {/each}
      {#if !bars && info.state !== "unknown"}
        <path d="M2 2L16 16" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
      {/if}
    </svg>
  </button>
{/if}
{#if !titleHidden.mode && (pins.mode || pop?.kind === "mode" || (!onWeb() && !server))}
  <button type="button" class="indicator" class:mobile class:local={!server} data-no-drag
    transition:scale={{ duration: fx.reduce ? 0 : 150, start: 0.85 }}
    aria-label={mode} aria-haspopup="dialog" aria-expanded={pop?.kind === "mode"}
    use:tip={pop?.kind === "mode" ? undefined : { label: mode, tap: false }}
    onmousedown={(e) => e.stopPropagation()} onclick={(e) => toggle("mode", e)}
    oncontextmenu={modeMenu} use:holdMenu={modeMenu}>
    <Icon name={temp ? "hourglass" : server ? "server" : "monitor"} size={18} />
  </button>
{/if}

<style>
  .indicator { flex: none; display: grid; place-items: center; width: 32px; height: 32px; border-radius: var(--corner-control); background: #141414; color: var(--dim); transition: color .18s, background-color .12s, transform .22s var(--ease-spring); }
  .mobile { width: 40px; height: 40px; background: transparent; }
  .indicator:hover, .indicator[aria-expanded="true"] { background: #222224; }
  .indicator:active { transform: scale(.9); transition-duration: .06s; }
  .local { color: hsl(212 95% 62%); }
  .good { color: var(--ok); }
  .slow { color: #ffa047; }
  .poor, .offline, .unreachable { color: var(--danger); }
  rect { transition: opacity .18s; }
</style>
