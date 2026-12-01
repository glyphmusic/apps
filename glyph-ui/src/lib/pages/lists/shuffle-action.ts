// Pure decision helper for list/playlist/artist shuffle buttons next to Play.

export type ListShuffleAction = "turn_off" | "turn_on" | "play_shuffled";

/**
 * Decides what clicking the shuffle icon next to Play should do:
 * - If shuffle is already ON, turn it OFF without interrupting playback.
 * - If shuffle is OFF and playback is already in this list (`here`), turn
 *   shuffle ON without restarting or skipping the current track.
 * - Otherwise (shuffle OFF and not currently playing this list), start playing
 *   this list in shuffle mode.
 */
export function listShuffleAction(here: boolean, shuffleOn: boolean): ListShuffleAction {
  if (shuffleOn) return "turn_off";
  if (here) return "turn_on";
  return "play_shuffled";
}
