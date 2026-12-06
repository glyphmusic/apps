<script lang="ts">
  // "Glyph is restarting": full screen while Glyph reloads or restarts
  // itself, and on the next start until the UI is ready (restart.svelte.ts).
  // The brand mark (as in Settings > About), a title and one line.
  import { fade } from "svelte/transition";
  import NoteLogo from "./NoteLogo.svelte";
  import { restartBody, restartTitle } from "../restart.svelte";
</script>

<div class="rs" role="status" aria-live="polite" transition:fade|global={{ duration: 200 }}>
  <NoteLogo rowH={9} mark />
  <h2>{restartTitle()}</h2>
  <p>{restartBody()}</p>
</div>

<style>
  .rs { position: fixed; inset: 0; z-index: 90; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; padding: 24px; background: var(--bg); text-align: center; }
  .rs :global(canvas) { margin-bottom: 6px; }
  h2 { margin: 0; font-size: calc(17px * var(--k)); font-weight: 600; color: var(--text); }
  p { margin: 0; max-width: 360px; font-size: var(--md); line-height: 1.45; color: var(--dim); }
  :global(html.compact) .rs h2 { font-size: calc(20px * var(--k)); font-weight: 700; }
  :global(html.compact) .rs p { font-size: calc(15px * var(--k)); }
</style>
