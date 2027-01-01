# Unreleased

- iPhone and iPad: download the IPA and sideload Glyph, with the same library and search as the other apps. Songs keep playing with the screen locked, and the lock screen shows the song with previous, next and seek. The Web App on the Home Screen stays available.

# Glyph 0.21.5 - 2026-12-28

- Web player on iPhone, iPad and Android: signed in, YouTube songs keep playing when the screen is locked or another app is open, and the queue goes on by itself. They now come through the Glyph server there, with the YouTube player as the backup. Without an account, only songs from direct sources can play in the background.
- Web player on iPhone and iPad: the lock screen shows the previous and next song buttons instead of the 10 second jumps.
- The charts and top lists in Your stats, the yearly recap and Your taste have a share button: it makes a picture of them to save, copy or share, in the language of the app. Top songs come with their covers, top artists with their photos.
- Server admins can do the same with the charts of the server dashboard: history, storage and who stays. Pictures of the storage per person show numbers instead of names.
- Android Discord Rich Presence now uses Discord's official Social SDK. It no longer opens a WebView login or stores a Discord user token. Discord must be installed and signed in on the phone.
- Android media controls: toggling repeat, shuffle, speed or like in the notification no longer resets the progress bar to 0:00 while the song keeps playing.
- There is still no macOS version of this update. Glyph on a Mac keeps working and stays on the version it has.

# Glyph 0.21.4 - 2026-12-25

- YouTube songs no longer stop in the middle with GX-SRC-003 when the server has a short problem and neither r-dlp nor yt-dlp is installed. Before, Glyph switched YouTube to this device for ten minutes, where it could not play at all.
- YouTube set to "Local" plays again on phones and on computers without r-dlp and yt-dlp: when this device cannot get a song, the Glyph server tries. In local mode on a computer everything still stays on this device.
- Switching between Wi-Fi and mobile data no longer stops the music with "not available offline" (GX-PLAY-015). Glyph waits for the connection and goes on with the next song.
- Music keeps playing while the YouTube part of the Glyph server is down, also on phones and on computers without r-dlp and yt-dlp: songs then play in the YouTube player or from free sources, and go back to the server by themselves. Before, they stopped with GX-SRV-021 or played for only 30 seconds.
- During such an outage Glyph says in plain words what is wrong, and no longer skips through the queue or grays out songs that are fine.
- When the server is busy for a moment, the song waits and goes on instead of stopping.
- The Glyph team can send a message to every app. It opens as a dialog, right away or the next time you open Glyph, and only once per device. Server admins write it under Server > Messages.
- Spotify playlists with 100 songs or more can be imported again. Lists of up to 100 songs come from the Glyph server. Longer ones are read by your device: Glyph says so, as that can take a little longer. This also works while the server cannot be reached.
- Imported playlists and albums bring their cover along, from links and from "Transfer music" (Spotify, Apple Music, Deezer, SoundCloud, YouTube, Bandcamp). Lists without a cover of their own keep the one Glyph makes of their songs, and a cover you picked yourself stays.
- When an import fails, Glyph shows the real reason instead of a server error.
- Albums imported from Apple Music keep their name and artist.
- Importing on a computer without r-dlp and yt-dlp now says that one of them is missing and installs it with a click. They are no longer part of the app download.
- Web player: playlist links from Spotify, Apple Music, Deezer, YouTube, SoundCloud and Last.fm can be imported, with up to 100 songs per playlist. For longer lists it points to the app.
- Web player: creating an account with a password that is too short or too long now says so.
- Transfer music on phones: choosing lists is easier to read. Every list is one card with its cover, its name and where it goes, and long names no longer run out of the screen.
- Settings, About: the open list of recent errors keeps a gap to the edge of its card, and no line sticks out at its corners.
- Play on headphones, the lock screen or a media key no longer pauses the song again when it is pressed twice or while the song still loads. Pause works while a song loads, too.
- There is still no macOS version of this update. Glyph on a Mac keeps working and stays on the version it has.

# Glyph 0.21.3 - 2026-12-24

- "Recommended" below your playlists and the suggestions in "Add songs" show up faster, above all for playlists with lesser-known artists. One slow answer no longer holds back the rest, and coming back to a playlist shows them at once.
- Covers no longer pop in while you scroll. They load about a screen ahead and stay for a while after they left, so scrolling back up shows them at once and runs more smoothly.
- When this computer has almost no free storage left (under 2 GB), a warning at the top right says so, as that can slow Glyph down. It can check again or hide until the next start.
- Playlist check: pointing at a song highlights the whole row, including its buttons, instead of only the left part.
- Tidier spacing: buttons no longer touch the edge of a row or the card below them, for example "Sign out everywhere" in the device list, and the queue and the playlist check have no lines sticking out next to the highlighted song.
- There is no macOS version of this update yet. Glyph on a Mac keeps working and stays on the version it has.

# Glyph 0.21.1 - 2026-12-24

- Signing in is more reliable. When the server is busy or the connection drops for a moment, Glyph tries again by itself, and a sign-in you finished in the browser is no longer lost on the way back to the app. If it still does not work, Glyph says whether the server is busy, there were too many tries or the password is wrong.
- Profiles with "Public profile" on can now be opened without signing in, with the playlists, recently played songs and top songs you show there. To limit yours to signed-in listeners, turn "Public profile" off in your profile settings.
- Android Auto: Glyph is in the car, built like the phone app. Home shows recently played songs, your mixes, new releases and recommendations, Library your playlists, albums and downloads. Lists open with their songs, and there is search, the queue, like, shuffle and repeat. As Glyph does not come from the Play Store, turn on "Unknown sources" in Android Auto's developer settings once.
- Android: the app icon fills its whole shape. Before, launchers and cars showed it small on a white circle.
- Android: the Playlists widget shows the pictures you chose for your playlists.
- Android: the song's cover no longer stays missing in the media player and on the lock screen after Glyph was started in the background.
- Android: a song shared to Glyph has a button that searches for it in the app. If the link is not a song (TikTok, Instagram) or the video plays something else, Glyph can identify the song in it with Shazam and offers it for playing and adding. A song name shared as text now opens the search instead of doing nothing.
- Search puts the song you mean first. Known songs come before covers and uploads with the same name, "feat." and remaster notes in a title no longer count against it, and searches like "humble kendrick", "dont stop me now" or "pink" (P!nk) find the right artist. Radio edits, remixes, live versions and covers move below the original unless you search for them, and the same recording from several albums appears once.
- A new search shows only the best matches: the songs that fill the screen, the artist and a row of albums. "Show all" opens the full list with the filters for songs, albums, artists and playlists.
- Search no longer lists podcasts and radio plays from the Internet Archive that have nothing to do with the search, and suggests only a few completions. Searching for an artist suggests their songs.
- In the web player, more search results load below the list without moving the songs above.
- In narrow windows the cover and the buttons in the player bar keep the same distance to every edge, and the buttons no longer overlap the controls in the middle.
- Identify music: without r-dlp or yt-dlp, YouTube links use your Glyph server when you are signed in. TikTok and Instagram links also try yt-dlp when you have it. On Windows, system audio is recorded directly, without choosing a screen first.
- Identify music: comparing with songs on this device checks several songs at once and stops at a clear match. When nothing is found, the result has its own view with a button to search the same recording with Shazam. Glyph also says when no sound arrived.
- The server dashboard for admins has a new look and is easier to use. The overview is a few large cards: accounts over time, who is active, how many people are still there after a day, a week and a month, space, people and whether anything needs attention, with the state of every source behind it. Settings are one row per topic that says what is set now. Limits, bans and badges have their own pages instead of sitting below the list of people, and that list can be sorted and shows how many people each filter finds.
- Admins can do more without the command line: ban for a set time with a note, choose whether addresses and devices are included and see beforehand what a ban covers, ban a single device or an address, lift the automatic limits for testers for a while (needs a server with `glyph grace`), and set the default number of devices. Settings show the allowed range before you save. For what only the server owner may do, the dashboard has the command ready to copy.
- Songs no longer get louder or quieter in the middle when the equalizer or bass boost is on and volume normalization is off.
- The web player no longer shows the YouTube player on top of the page. It plays outside the screen, as in the apps.
- Liquid Glass: menus, popovers, sheets and dialogs are blurred from the first frame. Before, the page behind them stayed sharp until they had opened and then jumped to glass. The sidebar, the player bar and the toolbar in Now Playing keep their blur too, and that toolbar no longer turns black under the pointer.
- Liquid Glass: tabs and segmented controls use your accent color, font, text size and icons. The title bar, the library view switch, genre chips and other buttons that still had the old square look match the rest.
- Liquid Glass: the row with the output device, effects, share and queue in the mobile player no longer sits in a gray bar.
- Liquid Glass: switches and sliders lift into a clear lens and follow the pointer on the first press. Before, that only worked when they already had the focus.
- Liquid Glass: sliders and switches no longer disappear after standby, a graphics driver update or a graphics reset. They also take on a new accent color right away.
- Liquid Glass: the unfolded mini player on phones blurs the page behind it, also while it unfolds. So do dropdown lists and tooltips. The glass bends evenly along round buttons and bars, the search field and popovers have no bright outline on light covers, and the phone menu is round only on its free side.
- With the Apple Music style, menus and dialogs use the same color and font as the rest of the app.
- Liquid Glass needs far less graphics power, above all on phones. Hidden buttons on cards no longer blur what is behind them, so scrolling Home draws about a third of the layers. Phones no longer load the 4 MB graphics module for sliders and switches, and unfolding the mini player restyles only the parts that move.
- Phones with little memory, or that drop frames while a menu slides in, get a denser glass without blur for that session.
- Switching to Home on a phone interrupts itself about half as often to measure the page, and covers of mixes and lists are drawn once instead of on every visit.

# Glyph 0.21.0 - 2026-12-22

- Windows can reload the affected window if its renderer crashes during playback. Glyph also lets WebView2 manage its JavaScript heap while keeping the desktop RAM budget ([#113](https://github.com/glyphmusic/apps/issues/113)).
- Songs from CSV and other playlist exports can play online again. Previously imported playlists work without importing them again ([#112](https://github.com/glyphmusic/apps/issues/112)).
- Phones stay cooler while Glyph is open. The background and the progress bar no longer redraw the screen 60 times a second during playback, as they did since 0.18.4, and falling snow and similar decorations of a theme (Jolly) take far less power. When Android reports heat stress, Glyph pauses animated backgrounds and audio analysis for recommendations until the phone cools down ([#111](https://github.com/glyphmusic/apps/issues/111)).
- Guests hear full songs from enabled providers first. When no match is available, Glyph plays the song from YouTube without showing a video window in the apps. Music downloads through a Glyph server require sign-in.
- r-dlp is no longer compiled into Glyph releases. The default extractor can be downloaded optionally from Settings > Playback > Sources with a checksum and signature check. yt-dlp remains optional as well.
- The web player shows album songs as soon as they are found instead of waiting for every source. The play button keeps showing that a song loads after a skip, and playlists show up sooner in search.
- The full-width cover in the mobile player is larger. Title and controls sit lower with less empty space between them.
- Glyph starts faster and Home opens almost twice as fast when you come back to it. Cards off to the side follow a moment later, the text no longer jumps while the font loads, and mixes and charts from last time show right away.
- Recommendations, charts and mixes on Home no longer wait for the new releases of every artist you follow.
- Lyrics show much sooner: saved ones at once, also offline, and new ones without waiting for the slowest source. Better ones replace them when they arrive.
- Covers on a new page fill in together instead of one by one, and playlist covers in lists load small pictures.
- Without a connection, saved songs and covers are ready right after the start instead of after several seconds.
- Coming back to the app, large libraries and playlist downloads no longer make it stall. Listening history is saved with much less writing.
- Less battery use on phones in the background: fewer connections during playback, and no regular checks when nobody is signed in.
- The web player opens without waiting for the server and updates only what changed in your library.
- Songs start faster. Glyph asks the server and YouTube at the same time, opens the connection while it looks a song up, and keeps the source for a few minutes, so next, previous and a replay start at once. A click on a song that is still being prepared continues that instead of starting over.
- Resting the pointer on a song in search, on Home and in recommendations now prepares it, as in lists. Pressing the mouse button starts the lookup right away.
- In the web player, the first YouTube song starts sooner, and the backup for browsers that block YouTube plays while it loads instead of loading the whole song first.
- The first-start tips no longer appear on top of the "New look" notice or other dialogs. New installs no longer get the "New look" notice.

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
