<script lang="ts">
  // profile.rs avatar(): round, overflow hidden, white 10 % fill, 2 px border
  // black 60 % (none for `flat`: own_avatar / jam person use .border_0()),
  // picture cover-fitted; without one the user-round icon (size x 0.42, white 60 %).
  import Icon from "../../components/Icon.svelte";
  import Ladybug from "./Ladybug.svelte";
  import Crown from "../../components/Crown.svelte";
  // `frame`: an avatar frame picture from the server's badge list, drawn over
  // the picture and a bit larger than it (hidden if it fails to load).
  let { src = null, size, flat = false, crown = null, bugcatcher = false, frame = null }: { src?: string | null; size: number; flat?: boolean; crown?: number | null; bugcatcher?: boolean; frame?: string | null } = $props();
  let failed = $state(false);
  let frameFailed = $state(false);
  $effect(() => { void src; failed = false; });
  $effect(() => { void frame; frameFailed = false; });
</script>

<span class="av-wrap" style:width="{size}px" style:height="{size}px">
  <span class="av" class:flat>
    {#if src && !failed}
      <img {src} alt="" draggable="false" onerror={() => (failed = true)} />
    {:else}
      <Icon name="user-round" size={size * 0.42} color="rgba(255,255,255,.6)" />
    {/if}
  </span>
  {#if frame && !frameFailed}
    <img class="av-frame" src={frame} alt="" draggable="false" onerror={() => (frameFailed = true)} />
  {/if}
  {#if bugcatcher}
    <span class="bugcatcher" aria-hidden="true">
      <svg viewBox="0 0 100 100" fill="none">
        <path d="M20 92 C31 105 48 96 41 93 S35 107 62 102" stroke="#ffb6a6" stroke-width="2" stroke-linecap="round" stroke-dasharray="1 4" />
      </svg>
      <span class="beetle"><Ladybug size={size * 0.29} /></span>
    </span>
  {/if}
  {#if crown && crown >= 1}
    <span class="crown-hat" aria-hidden="true">
      <Crown tier={crown} size={Math.max(12, Math.round(size * 0.34))} />
    </span>
  {/if}
</span>

<style>
  .av-wrap { flex: none; position: relative; display: inline-flex; }
  .av { width: 100%; height: 100%; display: inline-flex; align-items: center; justify-content: center; border-radius: 50%; overflow: hidden; background: rgba(255, 255, 255, .10); border: 2px solid rgba(0, 0, 0, .6); position: relative; }
  .av.flat { border: 0; }
  img { width: 100%; height: 100%; object-fit: cover; animation: fade-in .3s var(--ease) both; }
  .av-frame { position: absolute; inset: -14%; width: 128%; height: 128%; max-width: none; object-fit: contain; pointer-events: none; z-index: 1; }
  .bugcatcher { position: absolute; inset: 0; pointer-events: none; filter: drop-shadow(0 1px 2px #0009); }
  .bugcatcher svg { width: 100%; height: 100%; overflow: visible; }
  .beetle { position: absolute; left: 0; bottom: 1%; transform: rotate(-37deg); line-height: 0; }
  .crown-hat { position: absolute; top: -2%; right: -12%; transform: rotate(42deg); transform-origin: center; pointer-events: none; line-height: 0; z-index: 2; }
</style>
