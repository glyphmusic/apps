# Glyph 0.20.3 - 2026-12-17

- On Windows, Glyph now quits properly when another program (such as an installer or `taskkill`) asks it to close. Before, it could keep playing with no window.

## Glyph 0.20.2 - 2026-12-17

- On Windows, Glyph asks WebView2 to use less memory after a few seconds in the background when background throttling is on.
- Minimizing Glyph now lets the main window go to sleep while music keeps playing. Restoring the window wakes it again.

## Glyph 0.20.1 - 2026-12-17

- Browsing albums and artists uses less memory. Glyph loads artwork near the visible area and picks a resolution suited to its display size.
- Small covers that load quickly appear without a loading animation.
- Liquid Glass releases its graphics resources when you close the last view that uses its controls.

## Glyph 0.20.0 - 2026-12-17

- Glyph loads pages and panels on demand and shows long queues in batches of 40 songs.

- Adjust how much Liquid Glass controls stretch in Settings > Appearance > Beta. Hovering over a tab keeps a single selection, and dropdowns show one scrollbar.

- Glyph tells you when storage is full, a file is locked or a download was interrupted. Check recent errors for the code and suggested fix.
- Turning off Jolly also stops snow when you type or use the player.

- Glyph retries interrupted streams and keeps your place if playback stops mid-song.
- Playback errors now tell you whether the source refused access, the connection timed out or the audio ended early.

## Glyph 0.19.9 - 2026-12-16

- In Settings > Appearance, customize Liquid Glass or use the Apple Music layout independently. On phones, collapse the mini player to its cover.
- Search privately for one song or listen privately for 30 minutes, 1 hour or 3 hours. Private activity stays out of search history, recently played, statistics and recommendations. Restarting Glyph ends the session.
- Signing in turns listening statistics back on once for accounts with an old disabled setting. New opt-outs apply across devices.
- Crossfade starts the next song sooner when a track ends with several seconds of silence.
- Local songs from another device appear unavailable instead of playing an online match. Tracks without artist information no longer share an invented artist.
