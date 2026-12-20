<script lang="ts">
  // ui/connect.rs status_strip: the strip under the player bar (h 26, full
  // width, px 12, radius 8, content right-aligned, gap 8, icon 13, label xs
  // semibold): in the accent with dark text while music plays on another
  // device ("Playing on ..."), grey (bar colour, card on hover) while another
  // Glyph app plays on its own ("Connect to ..."). A click opens the Connect
  // panel, or takes control of that app. Nothing otherwise. The player bar
  // mounts it (this file is not mounted by anything yet).
  import { fade } from "svelte/transition";
  import { backend } from "../api/backend";
  import { app } from "../state.svelte";
  import { tf } from "../i18n.svelte";
  import { jamActive } from "../jam.svelte";
  import { connectTo, deviceIcon, playingOn, type DeviceX } from "../connect";
  import { privateStatusText, setPrivate } from "../overlays/private.svelte";
  import { t } from "../i18n.svelte";
  import Icon from "../components/Icon.svelte";
  import { tip } from "../ui.svelte";

  const on = $derived(playingOn(app.devices as DeviceX[]));
  const other = $derived(!on && !app.playing && !jamActive() ? connectTo(app.devices as DeviceX[]) : null);
  const privateOn = $derived(app.privateListen != null);

  function open() { if (!app.showDevices) { app.showDevices = true; app.showQueue = false; } }
  async function take(d: DeviceX) {
    const list = await backend().call<DeviceX[] | undefined>("device_connect", { id: d.id });
    if (list) app.devices = list;
  }
</script>

{#if privateOn}
  <button class="strip private" transition:fade={{ duration: 150 }} onclick={() => setPrivate(null)} aria-label={`${t("private.off")}. ${t("private.status.click_hint")}`} title={t("private.status.click_hint")} use:tip={t("private.status.click_hint")}>
    <Icon name="eye-off" size={12} color="var(--accent)" />
    <span class="l trunc">{privateStatusText()}</span>
  </button>
{:else if on}
  <button class="strip on" onclick={open} transition:fade={{ duration: 150 }}>
    <Icon name={on.icon} size={12} color="rgba(10,10,10,1)" />
    <span class="l trunc">{tf("connect.playing_on", { name: on.name })}</span>
  </button>
{:else if other}
  <button class="strip" onclick={() => take(other)} transition:fade={{ duration: 150 }}>
    <Icon name={deviceIcon(other)} size={12} color="var(--dim)" />
    <span class="l trunc">{tf("connect.connect_to", { name: other.name })}</span>
  </button>
{/if}

<style>
  .strip { width: fit-content; max-width: 100%; height: 20px; padding: 0 8px; border-radius: 6px; display: inline-flex; align-items: center; gap: 6px; background: rgba(255, 255, 255, .06); color: var(--dim); transition: background-color .15s ease-out, color .15s ease-out, opacity .15s; }
  .strip:hover { background: rgba(255, 255, 255, .11); color: var(--text); }
  .strip.on { background: var(--accent); color: rgba(10, 10, 10, 1); }
  .strip.on:hover { background: var(--accent); color: rgba(10, 10, 10, 1); opacity: .92; }
  .strip.private { background: color-mix(in srgb, var(--accent) 18%, transparent); color: var(--accent); }
  .l { font-size: calc(11px * var(--k)); font-weight: 600; line-height: 1; }
</style>
