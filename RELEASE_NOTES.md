# Unreleased

- Windows can reload the affected window if its renderer crashes during playback. Glyph also lets WebView2 manage its JavaScript heap while keeping the desktop RAM budget ([#113](https://github.com/glyphmusic/apps/issues/113)).
- Songs from CSV and other playlist exports can play online again. Previously imported playlists work without importing them again ([#112](https://github.com/glyphmusic/apps/issues/112)).
- Glyph draws the default background more efficiently on phones. When Android reports heat stress, Glyph pauses animated backgrounds and audio analysis for recommendations until the phone cools down ([#111](https://github.com/glyphmusic/apps/issues/111)).
- Guests hear full songs from enabled providers first. When no match is available, Glyph uses the visible YouTube player. Music downloads through a Glyph server require sign-in.

# Glyph 0.20.7 - 2026-12-21


- Artist pages load biographies and provider links more reliably, including for cached artists, while catalog previews remain responsive.
- Android media controls and playback settings now use the correct repeat, shuffle, speed and download options.
- Stream Deck controls, MCP settings and playback UI handle button choices and state updates consistently.
- Fixed several desktop, web and mobile playback and artist browsing regressions.

# Glyph 0.20.6 - 2026-12-20

- Android background playback no longer opens the main window for media-session voice requests (#106).
- Word-synced lyrics now fill in the correct direction for right-to-left scripts (#107).
- Discord Rich Presence clears its activity when playback pauses instead of keeping a stale countdown (#108).
- New: control Glyph with an Elgato Stream Deck. Turn it on in Settings > Integrations > Stream Deck and open the `.streamDeckPlugin` file from this release: play and pause, skip, like, volume, shuffle, repeat, playlists and sound output.
- Glyph no longer freezes when an AI assistant asks for your playlists.
- Identify music from audio or video on desktop. Compare against local songs or send fingerprints to Shazam.
- Artist pages show previews sooner and list songs before recommendations. You can open individual artists on collaborations.
- Mixes take your preferences for different versions of songs into account.

## Glyph 0.20.5 - 2026-12-18

- Rounded corners look like they did in 0.20.3 again.

## Glyph 0.20.4 - 2026-12-18

- New: stats for nerds. Open it from the "More options" menu in the player or the menu of the playing song to see codec, bitrate, sample rate, file size, buffer, dropouts, loudness and output device. The copy button puts everything on the clipboard.
- Video mode is now a beta and off by default. While it is off, Glyph hides it in Now Playing and in the menus. Turn it on in Settings > Appearance > Beta.
- Artist pages now show upcoming singles, EPs and albums when the catalog lists a release date. Tap the bell to get a reminder in Glyph on this device. Manage reminders under Notifications > Releases.
- With "Install updates automatically" on, new versions install in the background. The update button at the top shows the download progress, then turns into a restart button.
- The update button at the top is always a small icon now. Wide windows no longer show the old text with the version.
- "What's new" shows whether each version is Stable or Latest.
- Right-click a button at the top right (press and hold on phones), such as connection quality or notifications, to hide it until Glyph restarts. Connection quality and playback mode can also be set to always show there. The notification bell can stay hidden until you turn it back on in Settings > Notifications, which the web player now has too.
- When YouTube plays on this device, connection quality now measures the way to YouTube instead of the way to status.glyph.my.
- New releases come first in the notifications.
- Labels that slide when they change, like the pickers on Home, no longer end in dots: long ones move to the next line. On phones, a long lyric line under the cover glides sideways so you can read all of it.
- Non-music account sessions (Glyph ID and Glyph Browser) no longer appear in playback device lists, and "Download on another device" excludes Glyph Web, Wear OS, Glyph ID and Glyph Browser.

## Glyph 0.20.3 - 2026-12-17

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
