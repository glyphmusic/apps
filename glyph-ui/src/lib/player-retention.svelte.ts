import { trackKey } from "./api/types";
import { app } from "./state.svelte";

// Keep one audio player through quick close/reopen gestures. Bound the
// lifetime of hidden controls and never keep a video surface offscreen.
export function retainPlayer(visible: () => boolean) {
  const song = $derived(!app.videoMode && app.player.current ? trackKey(app.player.current) : null);
  let retained = $state<string | null>(null);
  $effect(() => {
    if (visible()) {
      retained = song;
    } else if (retained !== song) {
      retained = null;
    } else if (retained !== null) {
      const timer = window.setTimeout(() => { retained = null; }, 3000);
      return () => clearTimeout(timer);
    }
  });
  const keep = () => visible() || (retained !== null && retained === song);
  // A press on the mini player can prepare the same inert audio controls
  // before the click. A swipe or cancelled press uses the normal expiry.
  keep.prepare = () => { retained = song; };
  return keep;
}
