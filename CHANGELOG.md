## Unreleased

### Added

- **iPhone and iPad app**: download the IPA and sideload Glyph, with the same library and search as the other apps. Songs keep playing with the screen locked, and the lock screen shows the song with previous, next and seek. The Web App on the Home Screen stays available.

## 0.21.5 - 2026-12-28

- Web player on iPhone, iPad and Android: signed in, YouTube songs keep playing when the screen is locked or another app is open, and the queue goes on by itself. They now come through the Glyph server there, with the YouTube player as the backup. Without an account, only songs from direct sources can play in the background.
- Web player on iPhone and iPad: the lock screen shows the previous and next song buttons instead of the 10 second jumps.
- The charts and top lists in Your stats, the yearly recap and Your taste have a share button: it makes a picture of them to save, copy or share, in the language of the app. Top songs come with their covers, top artists with their photos.
- Server admins can do the same with the charts of the server dashboard: history, storage and who stays. Pictures of the storage per person show numbers instead of names.
- Android Discord Rich Presence now uses Discord's official Social SDK. It no longer opens a WebView login or stores a Discord user token. Discord must be installed and signed in on the phone.
- Android media controls: toggling repeat, shuffle, speed or like in the notification no longer resets the progress bar to 0:00 while the song keeps playing.
- There is still no macOS version of this update. Glyph on a Mac keeps working and stays on the version it has.

## 0.21.4 - 2026-12-25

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

## 0.21.3 - 2026-12-24

- "Recommended" below your playlists and the suggestions in "Add songs" show up faster, above all for playlists with lesser-known artists. One slow answer no longer holds back the rest, and coming back to a playlist shows them at once.
- Covers no longer pop in while you scroll. They load about a screen ahead and stay for a while after they left, so scrolling back up shows them at once and runs more smoothly.
- When this computer has almost no free storage left (under 2 GB), a warning at the top right says so, as that can slow Glyph down. It can check again or hide until the next start.
- Playlist check: pointing at a song highlights the whole row, including its buttons, instead of only the left part.
- Tidier spacing: buttons no longer touch the edge of a row or the card below them, for example "Sign out everywhere" in the device list, and the queue and the playlist check have no lines sticking out next to the highlighted song.
- There is no macOS version of this update yet. Glyph on a Mac keeps working and stays on the version it has.

## 0.21.1 - 2026-12-24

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

## 0.21.0 - 2026-12-22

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

## 0.20.7 - 2026-12-21


- Artist pages load biographies and provider links more reliably, including for cached artists, while catalog previews remain responsive.
- Android media controls and playback settings now use the correct repeat, shuffle, speed and download options.
- Stream Deck controls, MCP settings and playback UI handle button choices and state updates consistently.
- Fixed several desktop, web and mobile playback and artist browsing regressions.

# Changelog

## 0.20.6 - 2026-12-20

- Android background playback no longer opens the main window for media-session voice requests (#106).
- Word-synced lyrics now fill in the correct direction for right-to-left scripts (#107).
- Discord Rich Presence clears its activity when playback pauses instead of keeping a stale countdown (#108).
- New: control Glyph with an Elgato Stream Deck. Turn it on in Settings > Integrations > Stream Deck and open the `.streamDeckPlugin` file from this release: play and pause, skip, like, volume, shuffle, repeat, playlists and sound output.
- Glyph no longer freezes when an AI assistant asks for your playlists.
- Identify music from audio or video on desktop. Compare against local songs or send fingerprints to Shazam.
- Artist pages show previews sooner and list songs before recommendations. You can open individual artists on collaborations.
- Mixes take your preferences for different versions of songs into account.

## 0.20.5 - 2026-12-18

- Rounded corners look like they did in 0.20.3 again.

## 0.20.4 - 2026-12-18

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

## 0.20.3 - 2026-12-17

- On Windows, Glyph now quits properly when another program (such as an installer or `taskkill`) asks it to close. Before, it could keep playing with no window.

## 0.20.2 - 2026-12-17

- On Windows, Glyph asks WebView2 to use less memory after a few seconds in the background when background throttling is on.
- Minimizing Glyph now lets the main window go to sleep while music keeps playing. Restoring the window wakes it again.

## 0.20.1 - 2026-12-17

- Browsing albums and artists uses less memory. Glyph loads artwork near the visible area and picks a resolution suited to its display size.
- Small covers that load quickly appear without a loading animation.
- Liquid Glass releases its graphics resources when you close the last view that uses its controls.

## 0.20.0 - 2026-12-17

- Glyph loads pages and panels on demand and shows long queues in batches of 40 songs.

- Liquid Glass uses rust-glass sliders, switches, tab bars and segmented controls on WebGPU. Adjust Liquidity in Appearance > Beta. Icon buttons stay round on hover, and dropdowns show one scrollbar.

- Storage, sync, network, download, plugin and update errors now identify more causes. Failed background saves and incomplete downloads show a code in the error history.
- Jolly snow particles appear only while its look is active.

- Interrupted streams resume from the missing audio. A dropped connection or an early end during playback keeps the current song selected so you can resume if recovery fails.
- Playback errors now distinguish expired sessions, access denials, rate limits, timeouts, damaged transfers and decoder failures. The error history keeps the cause even when Glyph skips an unavailable song.

## 0.19.9 - 2026-12-16

- In Settings > Appearance, customize Liquid Glass or use the Apple Music layout independently. On phones, collapse the mini player to its cover.
- Search privately for one song or listen privately for 30 minutes, 1 hour or 3 hours. Private activity stays out of search history, recently played, statistics and recommendations. Restarting Glyph ends the session.
- Signing in turns listening statistics back on once for accounts with an old disabled setting. New opt-outs apply across devices.
- Crossfade starts the next song sooner when a track ends with several seconds of silence.
- Local songs from another device appear unavailable instead of playing an online match. Tracks without artist information no longer share an invented artist.

## 0.19.8 - 2026-12-16

- Settings > Appearance: put the sidebar on the left or right and the player at the bottom or top of the window. On phones, the same setting moves the profile picture (and the menu it opens) to the left or right of the top bar.
- The For You section on Home no longer briefly disappears when you change unrelated settings such as the startup mode.
- On desktop, click Detect next to Choose files to find saved Liner tracks and review them before importing.
- When the server cannot stream a YouTube song (its YouTube helper is off or refuses it), the app now gets the song on this device and goes on from the same spot instead of showing GX-PLAY-009 (link expired). Other server refusals show their own error and no longer mark the song as unplayable or skip the whole queue.
- Music videos now play their sound on the output you picked (for example speakers) instead of the system default (#96).
- Local files now work on Android: add music folders from the phone or SD card in Library, subfolders included. New songs show up each time you open the page or come back to Glyph (#97).
- Local files: hold or right-click a folder to play only its own songs, or with its subfolders, add it to your library, pin it to the sidebar, rename it, give it another icon or move it into a library folder. All of this stays on this device. Folders now show how many folders they hold, and Play inside a folder plays only the songs in it unless you turn on "With subfolders".
- Settings are shorter: rarely used options now sit under "More options" at the bottom of each page. Click it to open them on that page only; Glyph remembers it. The settings search still finds these options and opens them for you. The Advanced settings switch still shows everything at once.
- Settings look calmer: each list of options now sits in its own box with a short title above it, the settings window is a bit larger, and the search field is no longer selected when settings open.
- The startup and welcome animations now use the current Glyph logo.
- Jams end automatically after 15 minutes with only the host, even if music is playing. With guests, they end after 15 minutes without playback.
- Song info in the phone player now shows who wrote, produced and performed the song when MusicBrainz has credits. Tap Show all for the full list grouped by role.
- On phones in landscape, the background glow now uses a finer grid to smooth out visible steps along bright curves.
- On Android, the mini player responds when you lift your finger. Glyph prepares the current song's controls while idle and requests a higher refresh rate on supported displays during the zoom. The complete cover grows from the mini player, so solid borders move out of view gradually and return as it shrinks. The player can open while larger images load and recover from an interrupted animation.
- On the phone, menus and other sheets no longer flicker when they finish sliding up or stall the first time they open.
- All downloads now share one signed SHA256SUMS.txt file. Releases appear once every selected package has been verified.

## 0.19.7 - 2026-12-16

- Top genres and monthly stats now distinguish 49 more styles, including Deep House, Hard Techno, Liquid DnB, Future Bass and Deutschrap. An artist tagged Deep House no longer counts again under House and Electronic.
- Profiles you open from search now appear in recent searches. Select a handle to reopen the profile.
- GitHub Sponsors can get a one-time supporter code in Settings > Account and redeem it for a crown and profile badge.
- A-B loop fixes: setting A or B with a right click on the player bar works again, the ends of the loop can now be dragged in the full player too, and on the phone you can hold the seek bar to set A, then B (a later hold moves the nearer end). Dragging an end no longer jumps back and shows the time while you drag.
- On the phone, opening the player no longer stutters in its last frames, and menus and other sheets no longer flicker when they finish sliding up or stall the first time they open.
- On the phone, the first song menu after starting Glyph now slides in small with a loading circle and then grows to show all options, instead of stuttering.
- The smart playlist window is shorter: Downloads, Clean only, Skip recently played and Energy now sit under Advanced, which opens by itself when one of them is set. Its content now fades out at the edges when it scrolls.
- Transfer music: hints and error messages now fit the service you picked. YouTube and Liner no longer tell you to press Ctrl+A and Ctrl+C in Spotify, and Liner shows its own help text. The playlist file hint also names the right files for each service.
- Missing song lengths now update in saved albums and recent searches after playback.
- Profile suggestions refresh after you accept a follow request.

## 0.19.6 - 2026-12-15

- Profile badges without a picture, such as a new custom badge before an admin uploads an icon, now show on profiles as text with a badge icon instead of being hidden.
- Taste Match no longer needs the Top songs card: your top songs and artists can stay private, others only see the match percentage. The match also counts your liked songs, recent plays and top artists, so it is fairer when the other person shares only a few songs.
- Admins can place a badge's avatar frame in a new editor in the server dashboard: drag it, zoom it or move it with the arrow keys, with your own profile picture as preview. Click the badge to change its picture.
- While Glyph connects, hovering the status in the title bar shows which server it connects to. The status no longer stays on connecting when the server answered during startup.
- Long badge names no longer push the profile header out of shape.

## 0.19.5 - 2026-12-15

- You can now let people follow you only after you accept them: turn on Follow requests under Settings, Account, Profile. Requests show in your notifications with Accept and Decline. The new Requests page under Settings, Account lists them too, together with the requests you sent, so you can take them back. A profile also shows the mutual friends you have with that person.
- Profile badges now come from the server, so new badges with their own picture and an avatar frame show up without an app update. Admins make them in the server dashboard under People.
- Server limits have a new Cloudflare plan choice (Auto, Free, Paid). Auto shows which plan the server found; on Workers Paid the server does more work per request.
- With volume levelling off, loud songs with long, heavy bass no longer sound crunchy: bass that stays above the top is turned down cleanly instead of being bent, while short peaks are still only rounded off.
- Songs no longer load in YouTube's small HE-AAC format, which played without its highs and sounded dull. The data saver now uses the smallest normal AAC stream.
- Changing the equalizer or effects while music plays can no longer stop playback.
- More labels slide to their new value when you change them: the sleep timer, the lyrics source and version, audio versions and advanced effects, the Taste mode and style, the video type, picker headings, the title/artist sort column, on/off values in settings, the background pick, the queue edit title, and copy and show/hide buttons.
- A plugin's Versions page shows clearly which versions do not fit your Glyph and which Glyph they need, and has its own "Check for updates" button.

## 0.19.4 - 2026-12-15

- The Bugcatcher badge adds a ladybug with a dotted flight path to the profile picture of listeners who report bugs.

- Removing songs from newly saved mixes or song radio playlists and skipping songs early in generated queues helps Glyph improve future recommendations. With sharing enabled, feedback from two different listeners keeps a song out of that mix type for everyone.

- Skipping a song you have played on repeat no longer steers recommendations or Drift Radio away from its artist or genre.

- Glyph charts on Home show more fans next to a song: besides people with the song in their top songs (shown first), fans of the song's artist now appear too.
- Share a Taste Match as a link: chat apps show the picture as a large preview card, and the link opens the picture in the browser.
- Fixed Taste Match not showing for people who had everything turned on: a device without listening history no longer clears your top songs, and the app notices when you turn on sharing on another device.
- Settings › Account › Profile shows a short checklist under Taste match: public profile, the Top songs card and the match setting, each with a button to turn it on, and a reminder to follow each other.
- Only songs and videos shorter than 10 minutes are kept in the playback cache. Longer ones keep just their link and their first 10 minutes; the rest loads in 10 minute blocks just ahead of where you are listening and is removed again, so long mixes no longer fill up storage.
- Songs that were only loaded ahead of time but never listened to leave the cache after two days. Songs you listened to stay as before.
- On desktop, opening Now Playing with the cover background no longer stutters.
- On phones, opening Now Playing is smoother: the cover is ready before the sheet moves, and the sheet takes its final size before it starts.
- A-B loop on phones: pick A-B loop in the Now Playing menu (top right) to set the start, then tap the loop button under the seek bar to set the end. No more long press on the seek bar, so seeking no longer sets a loop by mistake. The ends are easier to grab and drag.
- Save a loop for a song with the pin (phone) or the seek bar's right-click menu (desktop). That song then always plays only that part, over and over, until you remove it with the x.
- In a Jam, only the songs you add yourself shape your recommendations and play counts, so other people's picks no longer change what Glyph suggests to you. Every song still counts in your listening statistics.
- Your statistics now show Jam friends: how long you were in Jams and with whom, the person you listened with most at the top.
- When you create an account, the public profile switch in the setup now starts on. You can still turn it off there or later in the profile settings.

## 0.19.3 - 2026-12-14

- New followers and new friendships now show in your notifications and, on Android, as phone notifications. Tap one to open that person's profile.
- Share a Taste Match as an image with both profile pictures and the score.
- People on Home starts with public profiles and shows at most 15 at a time. The menu button (and right click) can follow, share or copy a profile link, and block someone.
- Artist previews load more reliably: images stay loaded when the hover card closes, and an artist first seen without artwork is tried again later instead of staying blank.
- Opening Now Playing or the lyrics on desktop no longer restarts the player bar while it hides, so the controls stay in one piece. On phones, the Now Playing sheet draws the cover first and loads the rest right after, so it opens more smoothly.
- The admin People page loads every account, can filter accounts inactive for 3 or more days and accounts active only on day one, shows whether a profile is private, and opens the profile from the handle.

## 0.19.2 - 2026-12-14

- Public Glyph and Deezer playlists show how many Glyph listeners saved them. When playlist names match equally well, search puts the most saved ones first. Personal mixes stay private.
- Hot right now replaces Popular right now on Home. Open Glyph Charts to see which songs are gaining listeners across Glyph in the last 12 hours.
- On phones, Now Playing opens from the current cover and closes back into it, even after skipping songs. Playback progress and cover animations also redraw less of the screen while menus and panels move.
- In Recently played, select the clock to browse listening sessions by day. The timeline opens in a bottom sheet on phones and a dialog on desktop.
- Fixed artist links that opened the wrong profile for names like FEM&M.
- The Sound menu no longer shows Slowed or other effects as active again after you turn them off or reset them, even when switching songs. Opening the mini player also leaves playback speed unchanged.

## 0.19.1 - 2026-12-14

- On phones, press and hold cover art to zoom in. Profile pictures and banners also support zoom. Taste Match groups actions in one menu.
- Server admins can see an estimate of how many devices used Glyph without signing in over the last 24 hours.
- On desktop, playlist check opens beside the playlist. Select a finding to jump to the exact song without starting playback. On phones, reopen the check from the top bar to return to the same finding. Rate findings with the thumbs or use the three dots to hide a finding, search for a song or remove it from the playlist. Hidden findings can be restored. Local ratings stay on your device.
- Smart playlists keep the original dates for songs that still match when the rules change. Duplicate songs are removed in the same update.
- On phones, add songs from a panel you can drag down to dismiss.
- Signed-in listeners can help rank playlist findings with their ratings. Profile search also handles missing underscores and typing mistakes.

## 0.19.0 - 2026-12-14

- Choose and reorder sections on Home, preview the layout in Settings and find people who share your music taste.

- Set up a profile, privacy and Home while an in-app account is being created. Existing accounts with untouched profiles get a shorter invitation. Reopen setup under Settings > Account.

- On phones, the full-screen cover grows from the mini player thumbnail. It stays edge to edge during short pulls and shrinks back into the thumbnail as you drag farther down.
- Scrolling over release notes now works in the changelog, update prompt and settings on desktop and mobile.
- Artist pages keep scrolling when the pointer or finger is over a short biography.
- On phones, tapping the down arrow returns the cover directly to the mini player. Dragging down keeps the cover centered through the first half of the gesture. A short, slow pull returns to full size. The artist banner has more room on tall screens.
- F5 refreshes the current page without interrupting playback or losing your place in navigation. Holding F5 or pressing it repeatedly sends at most one refresh every five seconds.
- The web player saves library changes before confirming them. Playlists, folders and liked songs survive a quick reload, and edits in one tab no longer overwrite changes from another tab.

## 0.18.4 - 2026-12-13

- Search results stay when you open a song and go back, including the next page. The row under a still mouse no longer changes while the list opens or scrolls, and Enter on a like or menu button no longer starts the song.
- Glyph works with the keyboard. Menus, dialogs, sliders and lists move with the arrow keys, Home and End. Tab stays inside the open dialog, Esc closes the top one, and focus returns to the button you came from. A focus ring shows where you are.
- Full effects target 60 fps and Performance mode 24 fps on every device. The background, its characters, loading placeholders, spinners and text decode share one clock instead of running at different rates. Switching the setting applies without restarting the animation.
- The phone's Now Playing sheet opens and closes faster, the app behind it stays in place and the second blurred cover is gone. Opening and swiping it is much lighter on Android.
- The playlist check is a dialog. It starts as soon as it opens, shows the cover and title, can remove rows and continues at the next result after a removal. Open it from the activity button in a playlist.
- Create and edit a smart playlist in one dialog on desktop and in a sheet on the phone, with a live song count and an energy choice. It is also in the phone's plus sheet and the library menu.
- Position and volume bars work with the keyboard and announce their values. The volume popover opens on focus and returns focus when it closes.
- Lyrics follow the text size and column width, so lines no longer overflow in the narrow layout.
- Narrow windows keep the queue above the player bar, and the player bar stays usable with a smaller cover and a seek bar that keeps its width.
- Window buttons and queue controls are translated and announced. Settings cards flow in one column and reflow by width.
- Plugin pages show how many accounts installed a plugin. Local and unsynced installs are not counted.
- Looks can follow scrolling and style the current song row and the active lyric line.

## 0.18.3 - 2026-12-13

- Smoother scrolling on Home and in horizontal card rows with a mouse wheel or a swipe. Reversing the wheel changes direction immediately, and continued scrolling at the end of a row moves the page again.
- Taste Match shows one percentage based on shared genres, moods, decades and artists. Discover songs from the other person's top songs or save a mix of both listeners' favourites.
- Choose who can see Taste Match on your profile. The default is people you follow who follow you back. You can also choose everyone or nobody. Top songs have their own visibility setting.
- Block someone from their profile and unblock them in your profile settings. Blocking hides both profiles from each other and removes both follows and pending playlist invitations.
- Restore the missing icon on the Taste Match invitation button.
- Refresh a refused audio link once and continue from the current position. This prevents a second request to the expired link from interrupting playback with GX-PLAY-009.

## 0.18.2 - 2026-12-12

- Fixed a playback issue where an interrupted stream could skip to the next song or repeat the current one. If reconnection fails, playback pauses at the last position.

## 0.18.1 - 2026-12-12

### Performance

- Pause looping interface and plugin animations, including Jolly snow, while another window is active. The background power setting now freezes the glow and background videos. Playback continues.
- Pace sustained JavaScript and WebAssembly plugin work per plugin. Limit host operations per callback and apply the 4 MiB message limit to scripts too.

### Added

- More plugin capabilities.
- Pause song recommendations for a day, a week or 30 days. After heavy rotation, repeated skips now give a song a three-day break without weakening long-term artist preferences. Open Recommendations in the song menu to see why a track was picked when a reason is available.
- Home brings back old favourites and suggests recent favourites, related tracks, lesser-known songs, unfamiliar genres and emerging interests. Your Taste compares listening months. Recent groups up to 500 new plays into local sessions when statistics are enabled.
- Compare public top songs with your own on another profile, listen to a shared mix and save a playlist you can invite them to edit.
- Guide Glyph Drift from the queue. Stay close, explore deeper, change direction or request one surprise. Repeated skips steer upcoming automatic picks. Undo clearing the local queue while playback and the queue remain unchanged.
- Smart Shuffle and Drift can use local acoustic profiles from supported playback. View estimated tempo, dynamics and tone under Your Taste. Smart playlists combine library filters on this device. Playlist check flags potential duplicates, alternate versions and known unavailable tracks for review.
- Enable Smart downloads in Storage on native devices to keep up to ten frequently played songs offline. It respects Data saver and never removes existing files.

### Security

- Bound search streams, verify profile images and restrict remote playback destinations. Plugins need clipboard permission to copy text.
- Require confirmation before importing shared playlists or keeping shared audio files on Android.

- Restrict private fallback files to their owner on Unix and verify synced plugin packages before installation. Synced plugins containing code require local approval.
- Authenticate encrypted sync deletions and ordering, reject private plaintext changes after activation, and require proof before accepting a new private key. A device with a local library must sync after upgrading to migrate its older encrypted items. Keep that device's data until migration finishes.

## 0.18.0 - 2026-12-12

### Added

- Transfer music from Liner using public album, playlist and track links. Desktop setup detects the saved track index and lets you select its metadata for import.

### Changed

- Built-in r-dlp 0.3.1 now resolves audio asynchronously and can find supported multichannel tracks. Spatial checks report completed results without waiting through the pause before the next request.
- Server downloads can use a shared YouTube match before starting a local search. High-quality downloads fetch up to four parts in parallel and stream single-part responses directly to disk.
- Glyph calculates checksums while downloading or copying cached audio. Playlist progress updates skip songs still waiting to start.
- Local audio downloads overlap the first block with later ranges, validate the returned offsets and write into one buffer. Playback reuses connections and opens completed local downloads directly.
- Song search starts while mixes are being prepared and reuses scores as results arrive. Recent searches can reappear immediately.
- Direct cover lookup stops once an image works. The web player updates missing artwork and album names across large libraries in one indexed pass.
- Artist portraits and verification badges share batched server requests. Cover and album lookups share matching requests.
- Desktop and mobile keep the connection pool and cached covers when reconnecting. Playlist imports can fall back locally during long server pauses.
- Updates on the Latest channel can install a signed build as soon as it is ready for your platform, even if another platform is still building. Older apps need the combined checksums for automatic installation.
- Split the app, web player and recommendation code into smaller modules for playback, accounts, discovery and library management.

### Fixed

- On phones, the header stays steady and the search bar stays hidden when you scroll back to the top of a playlist or album. Pull down again to search or sort.

## 0.17.12 - 2026-12-12

### Added

- Playlists now show their creation date when available. Search also finds Deezer playlists when the provider is enabled.

- Updates: open What's new from the title bar or mobile menu to browse earlier versions. On phones, each version opens on its own page with a link back to the list.

### Changed

- Performance: filtering and sorting large playlists, searching the library and opening Home take less work. Download progress and synced lyrics update without scanning the full list on every tick.
- Updates: the update window shows more release notes at once. Update, Android variant, plugin and mobile feedback prompts now use a compact checkbox for hiding future prompts.

### Fixed

- macOS disk images reserve extra space for the signed app during packaging.

- Notifications: Jam profile pictures stay visible after the session ends. Only hosts see “your Jam” in join notifications.
- Plugins: changing a setting avoids a full plugin reload. Song decorations and playback events do less work on long lists and queues.
- Themes: on mobile and in performance mode, decorations such as falling snow keep moving during pauses while drawing fewer frames.
- Playback: position updates refresh fewer controls, and opening Jam no longer repeats status requests or keeps fast device polling active.
- Mobile: animated backgrounds draw fewer frames and background videos pause under settings and the full player.
- Playback: with radio enabled, pressing Next on a single song or the last song in the queue now starts radio without waiting for the song to finish.
- Mobile: swiping left in the mini player or Now Playing now requests the next song even when its preview is still missing.

## 0.17.10 - 2026-12-10

### Fixed

- Updates: a failed update check (for example when GitHub rate-limits the release list) now shows its update error code instead of an audio playback code, and repeat checks revalidate the saved list instead of using up the GitHub quota.

## 0.17.9 - 2026-12-10

### Added

- Updates: the update prompt and Settings > About now show the release notes of the new version, so you can see what changed before you update.
- Plugin campaigns: your server can now ask the app to install official Glyph plugins automatically for a limited time (from the server's `GET /v1/plugins/campaigns`). The Jolly theme installs itself from today through 15 Jan 2027, with a one-time notice that it can be removed again anytime.
- Plugins: Settings > Plugins now has a "Check for updates" button that loads the catalog fresh and shows new plugin versions right away.

### Fixed

- Plugins: the Jolly theme now installs itself from today (10 Dec 2026) through 15 Jan 2027 instead of starting on 29 Dec 2026.
- Jolly icons: the lid, glow, ring, scan and gears hover motions now also animate in the sidebar.
- Looks: a look's dialog snow cap now sits on the dialog itself instead of across the whole window in the update, variant and outdated prompts.
- Jam: the open Jam panel no longer ticks the app clock 30 times a second, a jam playing on another device no longer sends a fresh player state ten times a second, and a guest no longer restarts the host's song over and over when its own copy of the song looks different. Closing the Connect panel with the device or queue button also left the Jam page flagged open. All of these made the whole app lag (scrolling included) while a jam was on.

## 0.17.8 - 2026-12-10

### Added

- Plugins: looks can react to song actions (play, pause, next, previous, like, seek) and replaced icons can carry their own hover animations.
- Plugins: the Jolly theme installs itself between 29 Dec 2026 and 15 Jan 2027, with a one-time notice that it can be removed again. Outside that time it stays available in the catalog to install by hand.
- Sound effects: speed, pitch and reverb now sync between your devices, so changing them on one device applies to the device that is playing.

### Fixed

- Cover cache: enforce the configured size limit in the background on startup and when the limit changes (#85).
- Android playback: a song paused by another app (for example TikTok) no longer starts on its own minutes later, and the media controls now follow playback even when Android closed the Glyph screen while another app is in front.

## 0.17.7 - 2026-12-10

### Added

- Supporter rewards: redeem a one-time donation code in Settings > Account to unlock a tiered tilted crown on your avatar (Bronze, Silver, Gold, Glyph) and a matching supporter badge on your profile.
- Android (OriginOS): added the OriginOS APK variant and prompt alongside HyperOS for phones with a rear screen.

### Changed

- Recommendations: improved taste signal merging and Deezer discovery matching.

### Fixed

- Now Playing and mobile hero: smoother cover backdrop transitions and playback sheet layout fixes.
- Android playback: improved MediaSession and rear-screen playback service reliability.
- Audio engine: stability and hosted media-key fixes.

## 0.17.6 - 2026-12-10

### Added

- Now Playing background: choose what fills the full-screen player (Settings: Appearance): moving cover colors, the artist image (the cover fullscreen on the phone), or off.
- Android (Xiaomi): a phone with a rear screen gets a prompt for the HyperOS build that can play from the back screen, and the HyperOS build on a phone without one recommends the standard Android APK instead.
- Settings > About: the links at the bottom (GitHub, X, TikTok, releases, support) now come from glyph.my, so they can be added, hidden or reordered without an app update.

### Changed

- Jam and controlling playback from the web player: updates and commands now arrive live over the socket instead of waiting for the next check, and fast volume drags send only the newest value.
- Spatial (5.1) badges: songs are asked about in bigger batches, so the marks show up sooner, also for songs that were already checked in the meantime.
- MPD playback: rapid volume and seek drags now send only the latest value instead of every step.

### Fixed

- Select songs: the action buttons (Queue, Add to playlist, Download, Remove) no longer break into a second line when they appear or when the window is narrow.
- Updates: downloads on slower connections are no longer cut off after 30 seconds, and Android now downloads the APK variant that matches the installed build.
- Wear OS: playback controls work against the current server routes again.

## 0.17.5 - 2026-12-09

### Added

- Shared playlists: owners can now see pending invites in the People dialog, open invited profiles, and cancel pending invites.
- Now Playing: added a quick Sound menu button right next to the volume bar.
- Notifications: clicking a person's name or avatar opens their profile, and clicking a playlist or invite opens it directly.

### Fixed

- Shared playlists: live updates while viewing a shared playlist or the People dialog, and invite links (`glyph://invite/...` and `https://glyph.my/i/...`) now open reliably even on cold start.
- Mobile: the notification bell in the top bar now hides when turned off in Settings.
- Song matching: slowed, sped up, nightcore, remix, live, acoustic and instrumental versions are no longer mixed up with the original when resolving tracks or using cached matches.

## 0.17.4 - 2026-12-09

### Added

- Home: right-click or long press a card in New from artists you follow and pick Hide to take it away. It also leaves the notification center, and removing it there hides it on Home.
- Notifications you read or removed follow your account, so they stay read or gone on all your devices.
- Phone: notifications can be removed. Each one has an x button, or swipe it to the left or right.
- Phone: Share Jam join button now also shows with Desktop relay. The computer then shows your phone's Jam in Discord, with the Join Jam button when it is on.

### Changed

- Sound menu: it now fades in and out like the other pop-ups instead of popping up.
- Notification center: a removed notification slides away and the rest move up smoothly; the bell in the empty list is a rounded square.
- Artist and profile: section titles have no icons in front any more, so they are bigger, like on Home.
- Spatial audio: the 5.1 check now also runs for the next songs in the queue and right when search results arrive (like the explicit mark), not only once a row is shown. With spatial audio on, a preloaded song already starts as its 5.1 version.

### Fixed

- Desktop: the Sound menu did not change the sound at all (speed, pitch, reverb, Slowed and Sped up), and official versions were never found. Saving lyrics, the 5.1 check, taste export and import did nothing on desktop either. They all work now.

## 0.17.3 - 2026-12-09

### Added

- Mobile & Web: Discord Rich Presence is now available in Settings > Integrations > Discord. By default it relays what you play through a running Glyph Desktop app on the same account (no Discord token required); optionally you can switch to Direct mode (at your own risk), sign in with Discord on Android or paste a token, and optionally store the token end-to-end encrypted in your Glyph account so Direct mode also works in the web player without copying the token again.
- Notification center: a bell at the top right lists playlist invites, people who want into or joined your Jam (with the Jam code to copy), AI assistants asking for access (allow or decline right there), people who joined your shared playlists, new releases (grouped into one row) and app updates; *View all* opens them as a page. You can hide the bell.
- Invites to a shared playlist or a Jam open a pop-up to accept, with the playlist or Jam already open behind it. Names show with their profile picture and codes with a copy button, right in the text.
- Sound menu: official versions show an icon each and how much longer or shorter they are than the original; the playing one is highlighted.
- Plugin pages: no back button any more, a header with the plugin's name, its rows and its own content each in a card (tables, lists and buttons look like the rest of Glyph).
- Sidebar: pinned playlists show a small pin and sit apart from the recent ones. Right-click lets you pin a list to the sidebar or unpin it there.
- Artist menu: clearer icons, and "Don't show this artist" is red as a whole, not only its icon.
- Selecting songs: the bar is clearer. The count stands out, the actions are labelled buttons that only show once something is picked, and "Clear Liked Songs" only shows while nothing is picked. Same on phones.
- Settings > Notifications: choose for each kind whether it notifies you (a phone notification on Android, a short pop-up elsewhere) and whether it shows in the notification center.
- Desktop: Settings > Integrations > Discord adds a *Relay from other devices* toggle (on by default) so songs played on your phone appear in Discord while your computer is idle or paused.

### Changed

- The *Help* link next to an error code opens its own page, like `errors.glyph.my/gx-play-001`.

### Fixed

- Spatial audio: the surround icon now shows up. The Glyph server needs a while to check a song, and the app asked only once; now it asks again until the check is done.
- Creating an account in the web player: a name that is taken or reserved now says so, with the right error code, instead of "check the connection".

## 0.17.1 - 2026-12-09

### Added

- Phone: a notification when someone invites you to edit their playlist. Turn it off in Settings > Notifications or in Android's settings.
- Mixes: a mix you saved as a playlist can be removed from your library again with the same button, as long as you have not changed the playlist.
- Settings search: when you search for something only plugins can change (like the app icon or the side bar), a link to the plugins shows up.
- New *Motion* setting in Settings > Appearance: System, Reduced or Normal (only on this device). With reduced motion, the ASCII loading effect now starts off (standing still it looked odd); you can still turn it on.
- Computer: the search at the top also finds settings. Simple on / off settings can be switched right there (with the arrow keys and Enter, too); the others open Settings on their row.

### Changed

- Playlists made together: people you invite can now also rename the playlist and change the order of its songs (the picture stays yours).
- A playlist made together that someone shows on their profile now shows the pictures and names of everyone who edits it, and who added each song.
- Tapping the pictures or names of a playlist made together opens a list of everyone in it; pick one to open their profile.
- Background: when it is blurred so much that nobody can read the small characters any more, they are no longer drawn and the glow is worked out more coarsely. It looks the same but uses less power. The characters fade in again when you turn the blur down.

### Fixed

- The playlist tour no longer slides under the side bar or off the edge of a small window.
- Windows: after installing an update, Glyph now starts again instead of showing an error. The new version waits until the old one has fully closed.

## 0.17.0 - 2026-12-09

### Added

- Playlists: invite people to edit a playlist with you (by link or by name), see who added each song, and search playlists others show on their profile.
- Phone: pull down at the top of Home to refresh it.
- Linux: every release now has an AppImage (`glyph-<version>-linux-x64.AppImage` and `-arm64`). It runs without installing and updates itself in place.
- Linux: Flatpak files for Flathub (`packaging/flatpak`). Inside Flatpak, Glyph leaves updates to Flatpak and hides the start-with-computer option.
- Home: every card gets a small button next to play: like songs, save albums and mixes, follow artists.
- Playlists show the day they were created, and a short guided tour explains a playlist the first time you open one.
- Update window: a *Don't show this again* switch. Turn it back on in Settings > About.
- Spatial audio: Glyph looks for real surround versions (5.1 / 7.1) of your songs in the background (the song's own video, or another upload of the same song) and plays them when Spatial is on. Songs that have one get an orbit icon next to the title. Settings say that not every song supports it.

### Changed

- Account: the device limit now counts only Glyph Music devices. Glyph Browser has its own, and the Glyph ID page none.
- Feature guide: each tip now shows a short video recorded in the app instead of a drawn scene, with less text.
- When the Glyph server refuses YouTube (403), YouTube plays on this device for 10 minutes, then Glyph asks the server again by itself.

### Fixed

- Windows: scrolling runs at the full refresh rate of your screen (before about half on fast monitors). Pages are now scrolled by the graphics card, the scrollbar follows on its own, long song lists get the next rows ready earlier, and newly loaded pictures no longer hold up the page.
- Spatial audio no longer fakes it: stereo songs play in normal stereo, and real surround songs sound wide and around you instead of close to mono.
- Search mixes stick to what you typed: a "rock" mix no longer gets rap or chart hits of other genres.
- Mixes now show up in Recently played as one card instead of all their songs, and *Playing from* a mix opens that mix.

## 0.16.4 - 2026-12-08

### Added

- **Companion per person**: in the admin panel, block or unblock YouTube through the Companion for one account. The server-wide Companion switch is now on the overview too.
- **Filters in the admin panel**: filter people (active today, admins, banned, restricted), Jam rooms (by age) and versions (stable, pre-release).
- **Lists scroll while you drag**: hold a dragged song or row near the top or bottom edge (queue, playlists, profile and source order) and the list scrolls by itself, faster the closer you get.
- **Service domain**: every link the app shows (About, Support, X, issues, docs, download, share links) and the update check now go through one site, `glyph.my` by default, which decides where each link leads. Change it only in `config.toml` (`service_domain`); it is separate from the server address.
- **Temporary local mode during outages**: when status.glyph.my reports the Glyph server down, search, YouTube and recommendations run on this device for now; when only the Companion is down, just YouTube does. It switches back by itself once the part is up again. The mode mark at the top right (and the phone menu) shows an hourglass while this lasts.
- **See the whole artist photo on desktop**: a button at the top right of an artist page grows the photo to fill the page, like pulling it down on a phone. The button again, a click on the photo or Esc makes it small.
- **Settings sync on the web too**: signed in, the web player now syncs settings with your account like the apps do: look and theme, language, sources, sound and equalizer, playback, sharing and privacy (for example "Count toward Glyph charts"). The background picture stays per device.
- **Vibration on the phone**: a short buzz when a swipe on a song reaches the point where it acts, when it adds the song to the queue or removes it, when you swipe to the next or previous song, and when holding something opens its menu. It follows the phone's own touch vibration setting.
- **Create from the Library tab**: on the phone, hold the Library tab at the bottom to get the same menu as the + in Library (new playlist, new folder, and more).

### Changed

- **Deleted playlists are removed after 7 days**: a deleted playlist and its old versions are now deleted for good after 7 days, so they no longer take up space on your account.
- **Tidier settings list**: the pages are now in clear groups: Preferences, Account & connections, Library & data, and Application. Notifications moved to Preferences.
- **Softer background picture by default**: the blur of your own background picture now starts at 40 % instead of 22 % on new installs. Existing settings keep their value.
- **Admin Jam rooms show less**: only how many are active and how long each has been on; no code, host, people or song.
- **Cleaner scrollbar in lists**: only the bar itself shows now, without the grey track and the pink dot for the playing song. "Scroll to playing song" is still in the menus.
- **Moving cover background is on by default** on the computer. Switch it off with the palette button above the lyrics or in Settings > Appearance.
- **Artist hover cards load faster**: the description shows as soon as the server answers, and the banner no longer disappears when one picture link fails.
- **Artists without a description** show only their link, not an empty "About" box.
- **Big names no longer get cut off**: letters like g, y or Ä in profile, artist and playlist titles show fully.
- **New icon for "Select songs"**: a checklist, so it no longer looks like "Add to Library" on the phone.
- **Bigger video player**: in video mode on the computer the player now grows with the window instead of stopping at a fixed size.

- **Test builds** (`scripts/build-android.ps1 -Test`, `scripts/build-desktop-test.ps1`): "Glyph Test" installs next to the normal app with its own data and icon and talks only to the test server `debug.glyph.my`.

### Fixed

- **Artist hover card keeps its banner and text**: the banner and description in the small card over an artist name no longer vanish while it is open, and they load again when you hover a second time.
- Turning plugin sync on or off no longer shows a message reading `mcp.plugins.sync`.
- **Music videos load again**: videos showed "Video could not be loaded" (GX-PLAY-020) for every song when signed in, because the server's video stream failed. The app now gets the video straight from YouTube on this device (up to 1080p) and uses the server only as a fallback. Expired video links are refreshed once by themselves before the error shows.

- Opening and closing the side panels (queue, devices, sidebar) is now smooth: the page moves along instead of jumping.
- **Play button on cards**: while a card's album, mix, list, artist or song is loading or playing, its button shows that and pauses or resumes.
- **Menus no longer cover their button**: sort, sleep, repeat and the other small menus open above or below the button you clicked.
- **Now Playing top bar**: the back button sits in the top left corner, the lyrics menu and the top bar no longer jump or get cut off when you switch things, and the timing Reset button is left of − and +, so tapping + again and again no longer resets by accident.
- **No grey person picture on artist pages**: artists without a photo no longer show a "no picture" template as their picture or banner (Deezer's grey person, YouTube's coloured square with one letter, a single flat colour); the next real picture is used instead, and template copies saved before are deleted.
- **Faster artist pages and playlists**: artist banners and photos from Wikipedia now load in a small size instead of the full multi-MB picture, the page shows the server's pictures right away while the sharp copies download, opening an artist you just hovered no longer loads it twice, and the photo never drops back to the grey placeholder while a sharper one loads.
- **Faster covers**: songs that already know their cover download it directly (about 10x faster than asking the server to look it up), covers download twice as fast in a row, and album look-ups in song lists no longer hold up cover downloads.

## 0.16.3 - 2026-12-06

### Added

- **Animated custom backgrounds (GIF, MP4, WebM)**: set a GIF, MP4, or WebM video as your custom background in Settings > Appearance alongside PNG, JPEG, and WebP pictures, with darken and blur controls.
- **Opt out of Glyph charts**: Settings > Account now has a "Count toward Glyph charts" toggle that stops counting your listens and saved songs and removes your previous counts.
- **Update prompt**: Glyph now shows a prompt when a new version is ready so you can update directly or choose Later.

### Changed

- **Search relevance feedback**: Glyph anonymously reports satisfied search picks so future search results rank better.
- **Status, Jam, and lyrics polish**: improved live service status handling, Jam sync, and lyrics loading.

### Fixed

- **Keyless import and shared playlists**: initialized `Track.popularity` in keyless import and the share decoder.

## 0.16.2 - 2026-12-06

### Added

- **Most played and most saved on Glyph**: Home now has two community sections showing the most played and most saved songs across all Glyph listeners (both signed-in and anonymous listeners are counted with a hashed id).
- **New look with Figtree and filled icons**: Glyph now uses Figtree and filled icons by default, with options in Settings > Appearance to switch the font and icon style anytime.
- **Discord Jam join button**: optionally share a join button in your Discord status while hosting a Jam.

### Changed

- **Faster and cleaner "Good or not?" taste rating**: the Easy view on Your Taste now pre-warms upcoming songs (including the first card before it appears) so playback starts right away, skips unplayable songs automatically, and uses a compact two-column card layout with a seekable progress bar and keyboard shortcuts.
- **Profile colour from banner or profile picture**: when no profile colour is picked, Glyph now automatically pulls one from your banner or profile picture. The colour picker in Settings > Account > Profile also offers direct options to pick the colour from your banner or profile picture.
- **Smooth icon morph transitions**: when a button's icon changes state (such as play/pause, loading spinner to play/pause, repeat/repeat-1, mute/unmute, copy/check, or outline-to-fill toggles like like and queue), the old icon smoothly morphs into the new one instead of swapping in a single frame. Button press/pop feedback is also calmer, and floating toolbars/menus (like the Now Playing dock, mode switch, lyrics controls and popovers) smoothly animate their size when items appear or hide. Respects reduced motion and performance mode.
- **Better "Not the right one?" version picker**: listen to other versions, scrub through them and switch immediately.

## 0.16.1 - 2026-12-05

### Added

- **Plugins can add their own content to Glyph**: a plugin can now show its own buttons, cards and small forms in fixed places: on Home, in the sidebar, in the player bar, on Now Playing, on Search, in the Library and on its own pages. Each piece sits in a locked box that can't see the rest of Glyph, your account or the internet; its buttons only talk to the plugin. The plugin's details list every place it uses.
- **Plugins can do more**: with your permission a plugin can now save songs or whole playlists for offline listening (new downloads permission), put songs right after the playing one, start a radio, search with a filter, and open pages like the library or a playlist.

- **Plugins made by Glyph**: plugins from Glyph's own GitHub organisation (glyphmusic) now show "By Glyph" and install without the warning. What they may do is still listed.
- **Make plugins with an AI assistant**: Glyph's MCP server has two new tools. `plugin_api_search` searches everything a plugin can use or change (manifest fields, permissions, functions, events, look parts, style sheets, icons, Glyph's texts and the plugin docs). `screenshot` gives a picture of Glyph as it shows now, after opening any page or the plugin's own page, its card or its settings. So an assistant can make a plugin, look at it and fix what is wrong without leaving Glyph.
- **Moving cover background**: a new switch (palette button above the lyrics, or Settings > Appearance) fills Now Playing on the computer with the song's cover colours, slowly moving.
- **Word-by-word lyrics on the phone flow**: on the phone, each word now fills smoothly while it is sung, like on the computer.
- **"Glyph is restarting" screen**: when Glyph restarts or reloads by itself (after an update, a reset, or when the phone app recovers its screen), it now shows "Glyph is restarting" until it is ready again, instead of a blank or black window.
- **Hide plugin parts**: right-click (long press on the phone) a plugin's sidebar entry, title bar button or search result and pick "Hide". Hidden parts come back from the same menu or from Settings > Plugins > the plugin > Hidden parts. This syncs with your other settings.
- **Plugins on the web**: the web player now has Settings > Plugins too. Themes, looks, icons, fonts and texts of plugins work there, straight from GitHub, and stay in your browser. Plugin code only runs in the app: such plugins say so, and ones that are only code show "Only in the app".
- **Take back single settings from a plugin**: under "Replaces your own settings" in a plugin's details, each part (font, corners, icons, startup animation, layout, texts, background) now has "Reset", which gives you your own setting back while the plugin stays on. "Use the plugin's" undoes it, "Reset all" does every part at once. This syncs with your other settings.
- **What a plugin does, at a glance**: a plugin's details show its first five points, then "Show all" opens a page with every point, grouped (what it may do, what it adds, how it looks) and searchable. Each command, menu entry, setting and hidden row is its own line now.
- **Plugins in search**: searching on the phone now also finds plugin pages and commands, like on the computer. When a plugin adds any, a new "Plugins" filter next to All, Songs, Albums and Artists shows only those.
- **Add to library on the phone**: albums, online playlists and shared playlists now have a button next to download that adds them to your library (a heart, filled when saved).

### Fixed

- **Sidebar in short windows**: the four main icons stay at the top, recent lists and plugin content scroll below them, and plugin and server entries now sit in a "More" menu above Settings instead of running under the player bar.
- **Taste starts right after picking favourites**: artists picked in the welcome tour are now used as soon as you go to the next step, not only at the end, so your mixes and Home picks are already being made while you finish the tour.
- **"Your taste" crashed after saving**: picking favourite artists under Tune taste and pressing Save could show an error page instead of the taste page. It now opens normally.
- **Pictures pop in on phones**: with performance mode on (which many phones pick by themselves), covers, artist photos and other pictures now fade in softly instead of appearing all at once.
- **Plugin messages showed code words**: script plugins like Rules showed text keys such as `glyph-rules.sleep_set` instead of their message. Plugins now use their own texts, and English when your language has none. Plugin checks now also need an English text for every own text.

### Changed

- **Zen is a Now Playing mode**: choose it alongside Song + lyrics, Lyrics and Video; selecting another mode leaves Zen, and the Zen shortcut now opens it without toggling it off.
- **Title bar on narrow windows**: the update notice becomes a green icon with a tooltip; plugin and server entries move into the sidebar's overflow menu sooner.
- **Title bar on narrow windows**: the install button becomes an icon first, then the search bar shifts left to keep the controls from overlapping.
- **Lyrics only is really only lyrics**: the sidebar on the left is hidden in the lyrics-only view too.
- **Word-by-word wins**: when a song has word-by-word lyrics from any source, Glyph shows them before line-only Apple Music lyrics. Glyph now also asks Musixmatch for word-by-word lyrics.
- **New logo everywhere on Android**: the notification icon, the widget and the watch app now show the new Glyph note too.

- **No replay when you come back**: a page you already opened (like Home) no longer lets all its cards rise in again each time you return to it.

## 0.16.0 - 2026-12-05

### Added

- **More word-by-word lyrics**: Glyph now also gets lyrics from lrc.red, so many more songs light up word by word. Apple Music lyrics always come first when there are some, also in the list of other versions.
- **Other versions open at once**: every lyrics version Glyph finds for a song is saved, so "Other versions" shows them right away. Saved versions are looked up again in the background once a day (not under Data Saver).
- **AI assistants can write lyrics**: the new tool `set_lyrics` writes or replaces a song's lyrics, plain or timed per line or per word, and they show right away. `get_lyrics` can now give the timed lyrics too.
- **Notification for AI access requests**: when an AI app asks to control Glyph, you also get a system notification on the computer and on the phone, with the app's name and the code.
- **Plugins and themes in one, bundles and own icons**: a plugin can now hold colours, a look, code, settings and menus in one file (kind `plugin`). A bundle installs several plugins together and removes them together. Every plugin can have its own picture, shown in the store, the plugin list and the sidebar.
- **Plugins can see and mark songs**: a plugin with the new songs permission can read song details (like downloaded) and change how songs look in lists: a badge on the cover, a tag, its own text, colours or small safe HTML pieces. It can also hide or fade songs by rule.
- **Plugins can change spacing and add a title bar button**: a plugin can make everything tighter or airier, everywhere or for single parts. It can also add a button to the title bar, with a short status next to it, that opens its own full page.

### Fixed

- **Lyrics all at 0:00**: some Apple Music lyrics came without real timing and every line showed at 0:00. These now show as plain text, and Glyph keeps looking for a timed version.
- **AI access requests close everywhere**: once a request is answered on one device or runs out, its prompt closes on all your devices and does not come back. Needs the next server version.
- **ChatGPT icon**: connected AI sessions from sites without a plain `/favicon.ico` (like chatgpt.com) now show their icon.
- **Scroll position on phones**: going Back no longer lands a bit lower than where you were. Home, Search and Library also keep their place when you come back by tapping the tab, and the Settings list keeps its place when you come back from a page.
- **Settings links on phones**: buttons that open one settings page (for example Sign in, Support or Plugins) now open that page, not only the Settings list.
- **Plugin details on phones**: tapping Browse or Installed now closes the plugin you were looking at.

### Changed

- **Mix covers say what is inside**: instead of "mix 1", a mix cover now shows its genre, mood or time of day (like "dream pop" or "late night"). Long words get smaller so they are never cut off.
- **Smoother lists**: songs, albums, artists and cards on Artist, Profile, Stats and Recap pages and in Liked Songs now fade in one after another.
- **Cleaner artist page**: the small "Artist" label above the artist name is gone.
- **More coloured words in titles**: like "for you" on Home, one word of the section titles on Artist, Profile, Stats and Recap pages is now in your accent colour.
- **Calmer line lyrics**: lyrics that only know when a line starts (not each word) no longer get a fill running from left to right. The line just lights up.
- **Access requests as a sheet on phones**: the prompt where an AI app asks for access now comes up from the bottom on phones.
- **Long notes scroll on phones**: a Glyph note too long for its box now scrolls by itself on phones, the same way it does on the computer when you hover it.
- **Recent errors for everyone**: Settings > About > Recent errors now shows on every device, also without Advanced.
- **Settings tabs fade at the edges on phones**: the row of tabs on a settings page fades out left and right when there are more to scroll to.
- **Paused plugins stand out**: paused plugins are greyed out, and the Glyph version they need shows in red.

## 0.15.4 - 2026-12-04

### Added

- **Plugins can do much more**: plugins can now be a plain JavaScript file, so making one needs no compiler or build step. Plugins can add commands to the quick search (Ctrl+K) with their own keyboard shortcut, entries in the playlist, artist and album menus, and their own page in the sidebar. They can skip songs by artist, words in the title, length or explicit (Glyph shows a short note each time), sort playlists and remove doubles, copy text, and open a link after you say yes. New plugin events tell when a song ends, the queue changes or a song is liked.
- **Download on another device**: right-click (computer) or press and hold (phone) the download button of a playlist, album or selection to download it on this device or on another device of your account. A single song has "Download on another device" in its menu, and the devices panel can download the song playing now on any of your devices. If that device is offline, Glyph says so and the download starts there as soon as it is back online.
- **AI assistants can do much more**: new tools for downloads (also on other devices), the Jam, equalizer presets, playlists (order, description, cover, copy, merge, remove doubles), saved albums, hidden artists, history, recommendations, new releases, similar artists, albums, share links, opening app pages, the mini player, the cache and renaming devices. They can also read and change more settings: background picture, contrast, text size, Now Playing options, music taste and Drift Radio, notifications, plugin updates, data saver, audio channels, and pausing for other apps. Over the Glyph server the new tools need the next server version.
- **Playlist descriptions**: a playlist can have a short description under its name (set by an AI assistant for now); it syncs with your account.
- **Rules plugin**: a plugin by the Glyph team with a sleep timer, quiet hours, a block list for artists and songs, and skipping short or explicit songs.

## 0.15.3 - 2026-12-04

### Added

- **New Glyph mark and mix covers**: the note drawn in ASCII dots is now the Glyph mark in the titlebar, and each mix has its own cover (a dot field in the mix colour with "mix 1") on Home, on the mix page and in search.
- **Better profiles**: you can follow people, and a profile shows followers, following and since when someone is on Glyph. Badges sit next to the name (Glyph team, plugin maker, supporter, early user). A "Listening now" card shows the song someone plays right now. "Listening now" and top artists each have their own switch under Settings > Profile and can be moved like the other sections, and other people now see your section order too (it used to be saved only on your device). Top artists show as numbered chips with pictures. Top songs and recently played show 6 songs first, with "Show more" and "Show less" like on artist pages. You can add links (Discord, website, GitHub, X, Instagram), which show as buttons with the site's own icon on your profile, and pick a profile colour for the top of your profile. Cards like "Listening now", top songs and top artists get a soft colour from their pictures in the background. Needs server 0.13.3.

- **Shared links look like your playlist**: when you share a Glyph link, the preview in Discord, WhatsApp and other apps now shows your playlist's own picture (if it has one) in big, and the colour of the theme you picked instead of always pink. Needs server 0.13.3.

### Fixed

- **Slow covers**: small covers in lists only load the small picture, and the medium and big picture of a song are no longer downloaded twice, so the big Now Playing cover no longer waits seconds behind the list. With server 0.13.3 a cover is one request: the server makes all sizes once and sends the right one from its cache (older servers keep the old way).

- **Songs start faster**: when playing through the Glyph server, the next 5 songs in the queue are now prepared ahead of time (source found, first seconds loaded), so next and clicks in the queue play at once. Downloaded songs are skipped, and nothing is loaded ahead under Data Saver.
- **Right version on every device**: a version picked with "Not the right one" is saved with your account and used on all your devices. Only a song you had downloaded is downloaded again in the new version; otherwise the button just says "Use this version" and nothing is downloaded.
- **Pause when headphones go away**: when the headphones, Bluetooth box or other output the music plays on is unplugged or disconnects, Glyph pauses instead of going on out loud from the next speaker. Works on the computer and on the phone.
- **Faster server dashboard**: each part of the dashboard shows as soon as it arrives instead of waiting for the slowest one.

### Changed

- **Local mode is visible**: when search, YouTube playback or recommendations run on this device, a blue monitor mark sits next to the profile picture. Tapping it, or the status dot, says what runs where, or what of Glyph is down.
- **Softer pictures**: covers and artist pictures come out of a soft blur when they load and sharpen smoothly when the better version arrives, instead of popping in.

## 0.15.2 - 2026-12-02

### Added

- **Word-synced lyrics & lyrics editor**: synced lyrics now follow each word (Enhanced LRC, plus the new LyricsPlus source with Apple Music, Musixmatch and Spotify versions). In Now Playing > Lyrics you can switch between alternative versions, nudge the timing in 0.1 s steps, and edit lyrics yourself with line stamps (`[mm:ss.xx]`) or word stamps (`<mm:ss.xx>`), saved per song.
- **Feature guide and first-run hints**: Settings > About > Feature guide walks through the hidden tools (wrong song, lyrics sync, A-B loop and Zen Mode, taste mixes, Now Playing modes, plugins and AI assistants, Jam and Connect). Short hints point out the player bar, search, library, settings and the phone gestures, and onboarding ends with a "You're all set" page.
- **Synced background pictures**: custom background pictures upload to the account automatically and show up on every signed-in device (needs server 0.13.2).
- **ASCII covers throughout**: ASCII cover art can now be shown on covers in lists, folders and Now Playing, not just as a background effect.
- **Simpler settings**: most options move behind Advanced, Playback starts with one choice between "Glyph server" and "This device", and Storage shows cache versus downloads with a Clear cache button that keeps offline downloads.
- **Automatic text contrast**: Appearance can switch text between light and dark based on the background picture.
- **Drag to reorder**: drag rows into place in the queue, your own playlists and the source priority list.
- **Phone gestures**: swipe the player bar to skip a track, or swipe up to open Now Playing and lyrics.

### Fixed

- **Deezer titles in other scripts** (with server 0.13.2): provider requests ask for English, so servers in other regions no longer cache katakana or other transliterated Western titles; artist pages refresh under new cache keys.
- **Changelog formatting**: bold text that contains code spans, like **Glyph error codes (`errors.glyph.my`, `/errors`)**, now renders correctly on the changelog page.

## 0.15.1 - 2026-12-02

### Added

- **Glyph error codes**: errors across the app now carry structured Glyph error codes (with a shared `glyph-errors` catalog, clickable error code badges, and recent error tracking) so troubleshooting and support reports pinpoint the exact cause.

### Fixed

- **Progressive images & artist pages**: improved cover and artist portrait variant selection, caching and fallback handling across desktop, mobile and web.

## 0.15.0 - 2026-12-01

### Added

- **Android home screen widgets**: five home screen widgets for Android (Player, Mini player, Cover, Liked Songs and Playlists), localized in all supported languages.
- **Synced plugins across devices**: keep installed marketplace and local/AI `.zip` plugins synced across all signed-in devices, with a per-plugin *Sync across devices* toggle in Settings › Plugins. AI assistants can also install plugins through the server even while your devices are offline; they apply automatically on reconnect.
- **Progressive image loading**: covers and artist portraits load progressively at the right resolution for each surface.

### Changed

- **Improved video playback, list shuffle & scrollbar**: refactored music video hosting (`VideoHost`) for smoother playback transitions, unified list shuffle behaviour, and refined the overlay scrollbar.
- **Clearer offline & share messages**: clearer guidance when opening artist pages or shared links without an internet connection, plus a quick-paste MCP server URL hint in Settings › Integrations.

## 0.14.7 - 2026-11-30

### Added

- **Glyph status in Settings**: Settings › Status shows live health, 24-hour uptime and any active incidents for Glyph's website, server, docs, app updates and plugin list.
- **Jump to playing song**: a locate button in playlists and lists scrolls straight to the currently playing song.
- **Unavailable song indicator**: songs that currently cannot be resolved or played are greyed out with a tooltip ("Currently unavailable, click to try again") and automatically clear as soon as they play again.
- **Artist follower counts**: artist pages show aggregate Glyph follower counts alongside improved artist page caching and hero layout.
- **Google Play bundles**: every release now also has `glyph-<version>-play-aab.zip` with the signed phone and watch app bundles (`.aab`) for Google Play.

## 0.14.6 - 2026-11-30

### Added

- **Glyph for Wear OS**: a new Wear OS 3+ watch app (`glyph-0.14.6-wearos.apk`) to control Glyph on your phone or computer over Wi-Fi, LTE or Bluetooth, with device selection, bezel/crown volume control and a watch-face Tile.
- **Install local plugins from `.zip`**: drag a `.zip` onto Settings › Plugins, use **Install from .zip** (also on phones), or drop it into the plugins folder to install and update your own plugins locally.
- **AI assistants can build & install plugins**: with plugin access allowed, AI assistants can validate (`check_own_plugin`) and install (`install_own_plugin`) custom local themes and plugins directly.
- **Color at the top of lists**: optional cover-tinted colour wash at the top of playlists, albums and mixes (toggleable in Settings › Appearance and themeable via `[data-part="list-glow"]`).
- **Mobile layout for mixes & sections**: Daily Mixes, theme mixes and Home "Show all" sections on phones now open in a dedicated mobile layout with a shrinking mosaic cover.

### Changed

- **Lower battery & background usage**: releases Android's idle audio stream and wakelock while paused, slows background timers and LAN discovery when in the background, saves incremental listening stats without rewriting the whole library, and wakes auto-download watchers on demand.

## 0.14.5 - 2026-11-29

### Added

- **Update notice on the phone**: when a new version is available, a small badge shows on your profile picture and an update card appears in the side drawer to jump straight to Settings › About.

### Fixed

- **Stuck "No connection" on Android**: Glyph now listens when Android lifts background network blocks and checks connectivity itself if the system still reports offline, so the app no longer stays stuck on "No connection" while the internet works.
- **Consistent text scaling**: text sizes across pages, overlays, settings and phone screens now all follow your text-size setting cleanly.

## 0.14.4 - 2026-11-29

### Added

- **Weekly Mix**: a new mix in *Made for you* with songs you know and new ones. It stays the same all week. Search "Weekly Mix" or "Wochenmix" to find it.

### Changed

- **Rounded-square buttons**: buttons across desktop and phone now use consistent rounded-square corners (only play buttons stay round).

### Fixed

- **Mixes changing during the day**: your Daily Mixes now stay the same all day (only the time-of-day mix follows the hour), and a mix you search for, like "chill jazz", stays the same that day. When Glyph knows enough songs for it, the mix shows at once without waiting for the server.
- **Glyph starting again by itself** (phone): after another app like a video paused Glyph, it sometimes started playing again at random. Now Glyph only plays on after a short sound (a voice message, a navigation prompt). After a video or another music app it stays paused until you press play.
- **Artist pictures and banners showing a song cover**: artists no longer get the playing song's cover as their picture or banner. While a picture loads you see a placeholder instead of a song cover, and an artist page falls back to a song cover only when no real picture exists anywhere.

## 0.14.3 - 2026-11-29

### Added

- **Volume of the other device**: when you play on another device, the Connect panel shows a volume bar under its name.
- **Speaker or Bluetooth** (phone): when a Bluetooth box or headphones are connected, the Connect panel lets you pick where music plays: there or on the phone speaker. A newly connected box takes over again, like Android does.
- **Top songs on your profile**: a new card shows your most played songs. Turn it on and move it in Settings › Profile, next to Playlists and Recently played.
- **Your taste on all devices**: with the server Taste engine on, your music taste (plays, skips, likes, your start picks) now syncs with your account and is in your data export. If you switch to local-only, it stays on the device; when you switch back, the changes go up.
- **Music for the time of day**: Glyph learns which genres you like in the morning, afternoon, evening and at night (for example pop in the morning, rock in the evening) and suggests them at that time. Skipping a suggestion at a time of day lowers that genre for that time only. Your taste profile shows what fits each time.
- **Better taste training**: on the "Good or not?" page every 5th song is from a genre you never play, so Glyph can find new things you like, and every 7th card is an artist to get to know with 3 of their songs: "More of this" or "Less of this".
- **Taste file**: Settings › Playback has Export and Import for your music taste. Import also reads a full data export from the server.
- **Voice assistants** (phone): Google Assistant, Bixby and other assistants can now control Glyph. Say "play my favourite songs by … on Glyph", "play … on Glyph", "play songs like … on Glyph" or "search for … on Glyph". Pause, play on and next work by voice too.
- **AI assistant access on all devices**: with AI assistants set to *Through the server*, what they may read or change is saved on the server, so it is the same on every device. The server also refuses what you do not allow.

### Changed

- **Smarter music taste**: skipping now only counts against an artist if you skip them more than you usually skip songs, so a favourite you play a lot no longer drops because of a few skips. Songs you picked yourself count more than songs radio or a mix played for you. A song you download by itself counts like a small like; downloading a whole list does not change each song's rating.
- **Search finds what you typed**: when you type a song or artist name, the best match stays on top. Your taste only decides between equally good matches. For mood or genre searches (like "chill indie"), your taste still leads.
- **Advanced settings grow in**: turning Advanced on or off lets the extra pages, tabs and options grow in and shrink out instead of popping up.
- **Fewer pop-up notes on the phone**: only problems and notes with a button (like Undo) still pop up.
- **Profiles work offline**: profiles you opened, your own picture and banner are kept on the device, so they still show without internet.

### Fixed

- **AI assistants on the phone**: Settings now shows Integrations on the phone again (with Advanced on), so you can manage AI assistant access there.
- **Covers of downloaded songs offline**: a downloaded song now always uses its saved cover. If it was saved without one, the cover the app already has is kept for it, so it shows without internet and is not asked from the server again.
- **Covers after being offline**: covers that could not load while offline are tried again once you are back online, not only after a restart.
- **Lists without internet**: songs you can't play offline are greyed out, so you see at once what still works: downloads, your own files and songs still in the play cache. While offline, rows no longer ask the server for covers or albums.

## 0.14.2 - 2026-11-26

### Added

- **No connection bar**: when the internet is gone for a few seconds, a thin bar shows "No connection" at the very bottom, with your downloaded songs and a button to play them. It goes away as soon as you are back online.
- **Saved music when offline** (phone): a sheet comes up with Downloads and every playlist that has downloaded songs, ready to play.
- **Glyph on X**: Settings › About now links to [@glyph_my](https://x.com/glyph_my) on X.

### Fixed

- **Folders on the phone**: the library now has a "New folder" button next to "New playlist", so you can make folders on the phone too.
- **Phone library**: Recently played, Downloads and pinned lists now show in the library on the phone too, like on the computer.

## 0.14.1 - 2026-11-26

### Fixed

- **Reliable Explicit & unknown ratings**: songs now carry a three-state explicit rating (Explicit, Clean, Unknown `?`) across Deezer, Apple Music/iTunes and lyrics scanning, cached persistently both on the server and locally across restarts, so songs with explicit lyrics no longer appear clean and unrated uploads keep their `?` marker reliably (including when merged across providers or filtered by enabled sources).
- **Consistent artist verification**: verified badges now come from service-level signals instead of arbitrary fan-count cutoffs, batch-resolve through the server without rate-limit flicker, cache both verified and unverified results persistently on the server and locally without caching temporary lookup errors, and show consistently everywhere artists appear (artist pages, similar artists, search, home, library, taste, profile, stats and recap).
- **Complete artist pages & full song catalogs**: artist pages now show the server-cached full catalog, real total song count, genre tags, external links, related artist portraits and stepped song expansion instead of stopping at a handful of songs, and work consistently in the desktop, mobile and web apps.

## 0.14.0 - 2026-11-25

### Added

- **Folders in the library**: make a folder (Library › More › New folder) and put playlists in it, by dragging a playlist onto the folder or with "Move to folder" in its menu. A folder opens inside the library; deleting it keeps its playlists. Folders sync between your devices and work on the phone too.
- **Good or not?**: "Your taste" now has an Easy view. Glyph plays one song after another and you say "Good", "Not for me" or "Skip". Good songs only shape your taste; they land in no playlist. The old page is under "Advanced".
- **Media player buttons** (Android): the phone's media player can show Shuffle and Repeat instead of "Add to Liked Songs" (Settings › Playback).
- **Seek in the media player**: drag the bar in the Android notification or lock screen (or your system's media controls) to jump in the song.
- **Corners per part for plugins**: a look can round covers, buttons, fields, cards, menus, dialogs and the player separately (`radii`).

### Changed

- **Smoother on the phone**: sheets slide without stutter, and moving or removing songs in the queue is animated without jumping.
- **Pause when other apps play** (Android): Glyph plays on only when the other sound has surely stopped, and no longer after 2 minutes (before: 5).
- **Plugin icon on the Android home screen**: you add it once; after that it follows your look by itself.

### Fixed

- **Phone list menu**: "More" on a playlist now shows the playlist's options instead of its first song's.

## 0.13.11 - 2026-11-25

### Fixed

- **Device icons in the server dashboard**: each signed-in device now shows its own icon (phone, computer, laptop or browser for Glyph Web) instead of a phone for all of them.

## 0.13.10 - 2026-11-25

### Changed

- **Song radio as a playlist**: starting a radio from a song now empties the queue (also the songs you queued by hand) and plays only the radio. The songs are saved as a playlist "Song radio · <song>", with the song first, so you can keep it or simply delete it. Starting the radio again for the same song refills that playlist.

## 0.13.9 - 2026-11-25

### Fixed

- **Sign in on the web**: on glyph.my/web, signing in through the website page and creating an account with a name and password work again.
- **Black bar on iPhone**: Glyph added to the iPhone home screen as a web app now fills the whole screen, without a black bar under the tabs.

## 0.13.8 - 2026-11-25

### Added

- **Pause when other apps play** (Android): Glyph pauses when another app starts playing sound, like a YouTube video or a voice message. When the other sound stops, Glyph plays on. It stays paused after a music app like Spotify, or when the other sound played longer than 5 minutes. Both can be turned off in Settings › Playback › Content.
- **Plugin app icon on the Android home screen**: Android doesn't let an app swap its own home screen icon for any picture. A plugin's page now has "Add to home screen", which puts a Glyph shortcut with the plugin's icon there (Android asks first).
- **Broken look parts are shown**: when part of a plugin's look doesn't work (an app icon of the wrong size, a missing file …), its page now lists it, instead of Glyph quietly using its own. The preview also works for plugins you made yourself.

### Changed

- **Song radio sounds like the song**: a radio started from a song now picks songs with the same genre and mood first. Songs of another kind of music move down, and your overall taste only nudges the order.
- **More songs for the radio**: the radio looks at more similar songs, also at songs similar to the best matches, so it has much more to choose from.
- **Radio starts right away**: when the last song of the queue plays, Glyph already finds the radio songs in the background, so the radio starts the moment the song ends.

### Fixed

- **Plugin app icon on the desktop**: big app icons (512 or 1024 pixels) are scaled down for the window and tray. Some systems dropped them, so the icon did not change.
- **Plugin corners**: covers, loading boxes and some menus now round with the rest of the interface too.

## 0.13.7 - 2026-11-25

### Added

- **See a plugin before you use it**: a plugin's page now shows its app icon, the icons it replaces, its background pictures and its startup animation. Plugins with their own app icon show it in the list too.
- **Solve plugin conflicts**: when two plugins change the same thing, press "Use this one" on a plugin's page to pick which one wins. Glyph remembers it. Until you pick, the plugin whose name comes first wins.
- **Plugin warnings**: a plugin's page (and the warning before you install it) lists your own settings it replaces while it is on, like the background, font or app icon. When two plugins change the same thing, both say "Plugin conflict" and which one wins.

### Changed

- **A first start that gets you going**: instead of a tour of features, the first start now asks what you like, then lets you make your first playlist right away (give it a name, tick songs we picked for you or search for others), then speed and colour. At the end the new playlist opens.
- **Clearer song selection**: when you select songs in a list, a coloured badge shows how many you picked out of how many. On phones a bar above the player now offers Add to queue, Add to playlist, Download and Remove (before, only Remove).
- **Tidier menus**: the song menu now starts with Play, Play next and Add to queue, then Like and Add to playlist, then Go to artist, Go to album and Start radio. Rarely used items (download, copy link, watch video, "Not the right one?") moved into "More". The playlist menu also starts with Play.
- **Profiles on phones look like artist pages**: one back button instead of two, the banner fills the top and zooms in as you scroll, and the full name shows under the picture instead of being cut off.
- **Less empty space on phones**: similar artists and albums show two per row; Liked Songs, Downloads and Recently played put shuffle and play next to the title instead of in a half-empty row; Local files and mix pages have one back button.
- **First start keeps its size**: every step of the first start has the same height, so the window no longer grows or shrinks when you press Next.
- **Profile header on computers**: picture, name and Follow button now sit on one line.
- **Clearer settings on phones**: the pages are grouped into cards (Preferences, Application) with an arrow on each row, and every setting shows its explanation right under its name (tap it to read all of it).

### Fixed

- **Covers in long playlists**: when the server asks Glyph to slow down while you scroll, covers keep loading in the background and show up as soon as the server allows it again, instead of a music note for half a minute. Each new try waits a little longer, and rows you scrolled past are no longer asked for. Downloaded songs and covers that are already saved show right away without waiting in line.
- **Plugin corners**: a look's corner roundness now changes the corners of the whole interface, not only a few panels. The plugin page says how round, compared to Glyph's.
- **Plugin app icons, startup animations and layouts missing**: plugins installed with an older Glyph lost the parts that Glyph did not know yet. Glyph now installs them again in full by itself.
- **Plugin texts**: when two plugins replace the same text, the same one wins as for the rest of a look.
- **Closing sheets by tapping beside them**: tapping above an open sheet, menu or dialog to close it no longer also taps the button or song underneath (for example starting a song).
- **Lists on phones**: a fast scroll up now stops at the top of the list instead of flinging the search bar into view and pulling it back. Scroll up once more to show the search bar.
- **Top bar title on phones**: the list or artist name now rises into the top bar from below as you scroll, instead of just appearing.
- **Now Playing on phones**: the covers of the next and previous song no longer peek in at the screen edges.
- **Mini player swipe**: when you swipe the small player bar, the current song fades out while the next one fades in.
- **Video stays on**: closing Now Playing while a video plays and opening it again shows the video again, not the cover.
- **Video full screen on phones**: the video and its buttons now stay below the status bar (time, battery) and above the gesture bar.
- **Finding people in search**: typing a handle in search, with or without the "@", now shows that person's profile on top of the results (All and Artists). Before, profiles could not be found by search at all.
- **Text size cards on small phones**: the three text size cards in Settings > Appearance now fit inside their box.
- **Info buttons on phones**: tapping an (i) next to a setting now shows its explanation. Before, nothing happened on touch screens.
- **Smoother sheets on Android**: dragging the player, the queue and menus is drawn once per frame, and Now Playing follows your finger when you pull it up from the mini player.

## 0.13.6 - 2026-11-25

### Added

- **Glyph Drift (beta)**: a new radio that keeps playing when the queue ends, built on Glyph's own taste instead of Last.fm. Songs you play to the end lead the way, skipped songs steer it away, and it adds a few songs at a time so it follows your mood. Turn it on in Settings > Playback > Content.
- **Plugins can change the app icon and the whole font**: a plugin's look can bring its own app icon (window, taskbar, tray, Dock, and the app overview on Android), its own font file for all text, and its own monospaced font. Turn the plugin off and Glyph's icon and fonts come back.
- **Plugins can rearrange the home page, sidebar and tabs**: a plugin's look can put the sections of the home page, the sidebar entries and the tabs on phones in a new order, or hide some. Settings always stays in the sidebar.
- **Plugins can move the sidebar and change the startup animation**: a plugin's look can put the sidebar on the right (the queue and lyrics panel then opens on the left) and bring its own ASCII picture for the startup animation, shown from the next start.
- **Downloads keep their info**: album, cover and lyrics are now saved with every download.
- **Better plugin versions**: a plugin can say up to which Glyph version it works (`max_app`). If your Glyph is too new or too old for a plugin, it stays installed but pauses until an update fits, and Settings > Plugins shows it under "Paused". If the newest version does not fit your Glyph, Glyph offers the newest one that does. Each plugin's page lists its earlier versions to go back to, with "Keep this version" to stop updates for it, and shows what changed in an update.

### Changed

- **Smarter recommendations**: Glyph now links artists you put in the same playlists, play one after another, or that are known to be similar, and suggests new artists close to your favourites first.
- **Better search**: small typos ("beleiver", "metalica") still find the right song, and songs you picked from search before rank higher.
- **Better "Add songs" for playlists**: suggestions now match the sound and artists of the playlist itself, not only your overall taste.

### Fixed

- **Server dashboard bans**: a banned person shows as one row in the ban list, with the number of device entries next to it, and "Unban" there lifts the account ban and its device bans together. The "banned" badge disappears right after an unban, without reloading the page.

## 0.13.5 - 2026-11-24

### Fixed

- **Black screen on startup (Android, desktop and web)**: version 0.13.4 could stop at a black screen right after launch because the music video player was set up too early. It is now set up only when needed. Update to 0.13.5 to fix it.

## 0.13.4 - 2026-11-23

### Added

- **Music taste profile & Daily Mixes**: Glyph learns what you like and offers personalised Daily Mixes, smarter Radio and search ranking, a new Taste profile page and a short onboarding picker. It is on by default and can be switched off, or kept fully on your device, in Settings.

### Fixed

- **Works with every server version**: Taste features only use the Glyph server when it announces support for them; older servers, offline use and the local-only option fall back to on-device recommendations, and existing settings keep working unchanged.
- **Music video player and translations**: smoother video state handling in Now Playing, and all languages are now checked for missing or mismatched texts.

## 0.13.3 - 2026-11-22

### Fixed

- **Reliable music video playback & quality fallback**: added anonymous YouTube visitor bootstrap (`/sw.js_data` with watch-page fallback and larger HTTP/2 header limit) for native video resolution, skipped DRM/ciphered streams, fixed `<video>` mount timing so autoplay/metadata hooks are never missed, added automatic fallback across untried stream qualities (including audio stream errors), and paused the animated background while a video is playing.
- **Server dashboard visibility for admins**: transient offline or startup connection errors during the `/admin/v1/me` check no longer hide the Server dashboard permanently; Glyph now retries automatically with backoff and re-checks on backend ready, reconnect, window focus and resume.

## 0.13.2 - 2026-11-22

### Added

- **Quick feedback & shake-to-feedback**: open the new **Send feedback** sheet from Settings > Support, via its keyboard shortcut, or by shaking your phone (Android and mobile web/PWA, with a **Don't show again** checkbox and a toggle in Settings > Support) to file a pre-filled GitHub issue with version and platform details.

### Fixed

- **Smoother mobile bottom sheets & lists**: refined bottom-sheet drag gestures (`BottomSheet`, `InstallSheet`), settings drag lists and progress bars across mobile and web.

## 0.13.1 - 2026-11-22

### Added

- **Music videos in Now Playing**: switch Now Playing to **Video** (or pick **Watch video** from a song's menu) to watch the music video across desktop, mobile and web. Filter between Official, Live and Lyric videos, search or switch videos, pick video quality (`Auto` or a specific resolution) and go fullscreen while song audio pauses automatically.
- **Lyrics under cover toggle**: show or hide the live lyric line below the album cover in Now Playing (`Lyrics under cover`).

## 0.13.0 - 2026-11-21

### Added

- **"Not the right one?" for songs**: if a song played or downloaded the wrong version, open its menu, listen to a 30-second preview of other versions, refine the search and pick the right one. Your choice is saved for you and downloaded right away; the match only changes for everyone once enough listeners confirm it.
- **Install Glyph as an app (web player)**: the web player offers an install prompt with step-by-step help for iPhone/iPad (Add to Home Screen), Safari on Mac (Add to Dock) and other browsers, plus new app icons.
- **Active Jams in the Server dashboard**: admins see running Jam rooms with listeners, queue length and how long they have been running.
- **Draft playlists and shareable settings**: new playlists can be named on phones before they are created, and settings can be shared between devices.

### Changed

- **Polish across phone and desktop**: refreshed bottom sheets, share sheet, now-playing sheet, titlebar, playing-bars animation and settings pages (design guide updated).

## 0.12.16 - 2026-11-21

### Added

- **Cancel in-progress downloads**: cancel a running song download or batch playlist download directly from the context menu, download badge or multi-select bar (translated across all locales).

### Changed

- **Fewer Android permissions**: removed unused `ACCESS_WIFI_STATE`, `CHANGE_WIFI_STATE` and `RECEIVE_BOOT_COMPLETED` permissions from the Android app to reduce Google Play Protect false positives while keeping background notification checks working.

### Fixed

- **Batch transfers & list polish**: improved multi-playlist transfer pacing, Deezer/Spotify/keyless import and cover lookups, and list/context-menu interactions across desktop, mobile and web.

## 0.12.15 - 2026-11-21

### Added

- **Quick transfer & batch playlist migration**: paste links/copied songs or drag and drop playlist files (CSV, JSON, M3U, XSPF, TXT) directly into Transfer, filter lists, watch per-list progress with a background banner, retry failed lists, and save large lists immediately with automatic matching on playback.
- **Quick jump, library filter/sort & queue to playlist**: search now offers Quick jump to pages and lists; Library adds filtering and sorting (Pinned first, A–Z, Most songs); multi-select lists get a quick pick bar (queue, add to playlist, download); and the queue can be saved as a new playlist.

### Changed

- **Faster network requests & cleaner scrolling**: enabled HTTP/2 for app HTTP requests, added custom overlay scrollbars, and refactored plugin and state management with Vitest UI tests.

### Fixed

- **Clearing Liked Songs sync**: clearing all Liked Songs now sends a single `liked_clear` sync signal so the clear syncs cleanly across devices.

## 0.12.14 - 2026-11-20

### Added

- **More tools in the Server dashboard**: view and lift active API blocks (abuse blocks, rate limits, YouTube daily limits, login lockouts) with remaining time, sign out individual devices, see each device's app version and device-ban status, and reset an account's profile picture or banner.

### Changed

- **Smoother loading transitions**: pages across desktop, mobile and web (Home, Search, Artist, Releases, Similar, Stats, Profile, Lists, Server and Queue) now crossfade smoothly from loading skeletons to loaded content without blank flashes or layout jumps (instant in performance mode / reduced motion).

## 0.12.13 - 2026-11-20

### Added

- **Server dashboard in the app**: server owners and accounts given the admin role see a new **Server** page in the sidebar (and mobile menu) showing accounts, storage per person, 30-day charts, device limits, sign-out and bans, server limits, cache stats and pinned app versions.
- **Go back from Latest to Stable**: switching the update channel back to Stable while running a newer Latest build now offers the newest stable version instead of saying Glyph is up to date.
- **Server-pinned update channels**: when a server owner pins a specific version for Stable or Latest, apps connected to that server follow that choice automatically.

### Fixed

- **Cleaner sound when sample rates differ**: natively decoded songs (such as 44.1 kHz played on a 48 kHz output) now use windowed-sinc resampling instead of linear interpolation, keeping highs clear without dullness or aliasing.
- **Equalizer and bass boost headroom**: the equalizer now measures the real peak of the full filter curve so neighbouring boosted bands and bass boosts stay punchy without pumping or clipping the limiter.

## 0.12.12 - 2026-11-20

### Added

- **Notifications on phones (Android)**: Glyph tells you when a new version is ready and when an artist you follow puts out something new (several at once become one notification). Tap one to open the update page or the album. Glyph checks about twice a day, also while it is closed. Turn each kind off in the new Settings > Notifications (or in Android's settings).
- **"Update Glyph" when the server needs a newer app**: when a server change no longer works with an older version, that version shows "Update Glyph" over the whole app, with "Update now" (or the download page) instead of half-working screens.
- **Shared links play in the browser**: opening a glyph.my link (playlist, album, song) in a browser now opens the web player with the list ready to play, save to your library or open in the app.
- **Advanced settings toggle**: power-user settings start hidden behind an "Advanced" switch in Settings so new users are not overwhelmed.
- **AI assistants can manage plugins (MCP)**: new `list_plugins`, `browse_plugins`, `install_plugin`, `uninstall_plugin` and `enable_plugin` tools (off by default under Integrations > AI assistants, verified plugins only, notifies the UI on changes).
- **Account storage bar**: Settings > Account shows how much of the server's account storage limit is used and warns when it is almost or completely full.
- **Playlist picture picker on the web**: picking a playlist cover works in the web player and encodes covers and profile pictures as small WebP images across web and desktop.

### Changed

- **Share instead of "Copy link" on phones**: every "Copy link" in the phone app (artists, Jam invites) now opens the share menu, like songs and playlists already did.
- **Fewer confirmations**: copying a link in the share menu only changes its button to "Copied" (no message on top; Android shows its own). Adding a song to a playlist or taking it out again in the "Save to" menu shows only the tick, no message with "Undo". Also no message any more where the screen already shows the change (Jam started or joined, copied buttons in settings, hidden artists shown again, MCP sessions renamed or removed, equalizer preset saved). Adding shared songs to several places says so once.
- **Album names show at once**: album names Glyph looked up for your songs are remembered on the device, so Liked Songs and playlists show them right away when you scroll, also after a restart or a sync. Lookups for new songs run two at a time and appear on the row at once.

### Fixed

- **Bass boost with "Even out volume"**: with volume levelling on, a bass boost now really makes the bass louder (about +5 dB on most songs for +6 dB). Before, the equalizer turned the whole song down to make room, so the boost was hardly audible. Songs levelling already turned down use that room for the boost instead.
- **Sharing from the web player**: the web player could not make glyph.my links (the server refused them) and always fell back to a search link. It now makes real links when you are signed in.
- **Shared playlist preview**: shows "Shared by @name" instead of an empty artist in front of the song count.

## 0.12.11 - 2026-11-20

### Added

- **Save to a playlist from the heart**: right-click a heart (on phones: press and hold) to pick where the song goes: Liked Songs and every playlist show a round tick, filled when the song is in it. Click to add or take it out; the menu stays open so you can pick several, and "New playlist" makes one with the song.
- **Your own background picture**: Settings > Appearance > Background picture shows a picture of yours behind Glyph instead of the glow, with Darken and Blur. Big pictures are made smaller, copies stay on this device (up to 40), and text switches to dark ink on bright pictures.
- **Plugins can restyle the whole interface**: themes and extensions can bring a "look": a font (also their own), rounder or squarer corners, their own icons, background pictures and a style sheet for every part of Glyph (main window, settings, menus, dialogs, toasts, mini player). A look only uses its own files and loads nothing from the internet. A theme's look shows while the theme is used.
- **Settings > Plugins always looks like Glyph**: every look pauses while it is open, so a look can always be turned off there. The new shortcut Ctrl+Alt+P (Cmd+Option+P on a Mac) opens it from anywhere.
- **Hold a heart on phones**: pressing and holding a heart (and the other buttons with a right-click menu) opens its menu, also in the full-screen player and the mini bar.
- **Share to Glyph without leaving the app (Android)**: sharing a song or playlist link, or a music file, to Glyph now opens the "Add to Glyph" sheet right over the app you are in. It shows at once while the link is read, then offers Liked Songs, your playlists, "Save as playlist" for a shared playlist and Play. Done or closing takes you back where you were; nothing is added in the background without asking.

### Changed

- **Volume levelling like Spotify**: "Even out volume" now gives every song one fixed volume for its whole length, measured the way streaming services do (bass counts less, quiet parts and silence are left out). A scream, a loud chorus or a bass drop no longer turns the rest of the song down. Each song is measured once in the background and remembered.
- **Bass boost keeps the volume**: the equalizer no longer changes how loud a song is levelled. Peaks it pushes over the top are caught for a moment only: a bass peak turns only the bass down, everything else stays as it is.
- **Glyph icon in the status bar (Android)**: while music plays, the status bar and the media notification show the Glyph note instead of a play triangle.

### Fixed

- **Crossfade on phones**: at a crossfade the next song often started over, or nothing played while the time ran on, and after that playback could stop with "audio output is not responding". The next song now fades in and plays on. Pressing play after a long pause no longer trips the same check.
- **Songs no longer stop or skip when the sound output hangs**: if the phone's sound output stops taking audio, Glyph opens it again and goes on where the song was.
- **A song whose stream breaks midway goes on from there**: after a network drop the song continues at the same spot instead of ending early and jumping to the next one. An expired link is fetched again and also continues at the same spot instead of starting the song over.
- **"Choose picture" on phones (Android)**: the button for a playlist picture (and the profile picture and playlist import) opened nothing; it now opens the phone's photo or file picker.

## 0.12.10 - 2026-11-19

### Added

- **Device check on first start**: Glyph now checks the computer or phone once before the background starts and picks what suits it: graphics card or processor for the animations (Settings > Appearance > Animations), and performance mode on slow processors, few cores, little memory or software-only graphics.
- **Performance in the welcome tour**: a new page lets you pick full effects or performance mode; the one that suits the device is marked "Recommended", and it says who draws the background.
- **Swipe in the queue (phones)**: swipe a song in the queue to the right to add it to the queue again, to the left to take it out.
- **Queue mark**: songs you added to the queue yourself show a small queue mark in the accent colour before the artist (phone queue and the queue panel on the computer).
- **"Playing from" opens the list (phones)**: in the full-screen player, tap "Playing from …" at the top to go to that playlist, album, Liked Songs or artist.
- **Scroll effects (phones)**: on playlists and albums the cover shrinks step by step as you scroll down (to half its size, fading in the second half) and grows back when you scroll up; on artist pages the photo zooms in the same way and keeps its soft fade at the bottom. The bar at the top only turns dark once the title reaches it.
- **Scrolling keeps its direction**: after scrolling up or down, a scroll that starts again within a moment keeps going up or down, even when it starts on a sideways row (home, artist pages); the row no longer catches it. After swiping a row sideways, it keeps going sideways the same way. Works with the mouse wheel and on touch screens; after a longer pause the rows react as before.
- **Select songs to remove**: in Liked Songs and your own playlists, the new select button (circle with a check) lets you tap several songs and remove them together. "Select all" picks them all, and Liked Songs gets a "Clear Liked Songs" button (it asks first). An undo button shows right after.
- **Turn off recommendations**: Settings > Playback has a switch to hide the "Recommended" rows on Home and under playlists.
- **Mini player menu**: right-click a mini player to switch between the bar and the card, or close it.
- **Pick the solid colour**: with the "Solid" background, a new row lets you pick its colour: the theme's own, a few calm dark ones, or any colour you like.

### Fixed

- **ASCII placeholders move again**: with ASCII effects on, the characters in loading placeholders change again as a band sweeps over them (like in the old app), instead of a gradient sliding over still characters. In performance mode they stand still; before, performance mode turned them into plain boxes.
- **"Show more" under an artist's bio**: it only shows when the bio is longer than the card; before, it was always there, even for a short bio.
- **Black background on some graphics cards**: some graphics cards started the GPU animations but drew nothing. Glyph now draws a test picture first and checks the first frames of the real background against the processor's maths; when the graphics card fails (wrong or black picture, errors, keeps dropping out), the processor takes over at once, a message says so, and the GPU choice is locked on that device until "Try again" in Settings > Appearance > Animations.
- **Black screen when unliking many songs**: each unlike saved and redrew the whole library, so unliking a lot of songs quickly could leave a black screen. Hearts tapped close together are now sent as one change after a short pause, and removing a selection is a single change.
- **Playlist cover after removing songs**: when a playlist went back to one song, its cover kept showing the old mosaic of several covers. It now shows that one song's cover again.
- **Mini players stay on top**: the mini player could slip behind other windows. It is now put back on top every few seconds, without taking the focus.
- **Crash in search on phones**: searching could crash the page when the results held the same artist or song twice. Repeated entries are now left out (search, Home, artist releases).
- **Smoother scrolling on phones**: song rows no longer make the page wait for the app before each scroll step, the cover shrink and photo zoom are now run by the browser itself in step with your finger, the background glow holds still while you scroll, the full-page edge fade is gone, and more rows are ready around the visible ones.
- **Speed cards in the welcome tour**: the pictures on the "Full effects" and "Performance mode" cards stayed empty on some computers. They are now drawn in a simpler way.
- **Long album titles ran over each other**: on artist pages and "Show all" albums, long titles grew past their card and covered the next one (Android and some Windows setups). They are cut off with "…" again.


### Changed

- **Artist pictures in "Recently played"**: an artist you played from now shows their photo instead of the cover of the song you played (home, the full Recently played list and the recent items in search).
- **Welcome tour on phones**: big buttons across the bottom (Back and Next, "Bring my music" on its own row), a larger Skip button and text, and the tour no longer runs under the status and navigation bars.
- **Tighter artist header on phones**: less space between the name, the fans line, the buttons and the songs.
- **Artist photo up to the top on phones**: on artist pages the photo now runs up under the status bar instead of leaving a dark strip above it. Once you scroll, the bar at the top turns dark and covers the status bar too.
- **No listening time on the Home cards**: the "Welcome back" cards no longer show how long you listened, and artist cards there are round on the left, like an artist photo.
- **No more [ BRACKETS ]**: labels like "[ 0 SONGS · 0 FOLDERS ]" are now plain text (local files, the welcome tour, badges).
- **Update channel "Stable" and "Latest"**: the channel choice in Settings > About now reads Stable / Latest instead of Stable / Pre-release.
- **Add songs tabs on one row**: the tabs of the Add songs panel (Suggested, Liked, Recent, Import) always fit on one row now.
- **Tidier playlist header**: the "0/12 saved offline · 0.0 MB" line only shows once a song of the playlist is saved offline.
- **No strip under the status bar (phones)**: the top bar now covers the status bar too and darkens together with it, and lists and playlists run up under the status bar like artist pages, so the cover is no longer cut off at the top.
- **Errors on phones**: when a page fails, phones show a calm full-screen message with big buttons instead of a small card.
- **Settings tabs on phones**: sub-pages (like "Version & updates" and "Support") are now tabs under the title with an accent line, instead of small chips.
- **No outlines**: buttons and choices no longer have thin outlines (Follow, round buttons, the choice cards in Settings, background shapes, text size previews, check boxes, input fields). They stand out by their fill now; the picked choice is the lighter one.
- **Mini player card controls**: the controls on the cover are now two rows (back, play, next, and below shuffle, volume, repeat, share), so nothing is squeezed. The volume button turns the lower row into a volume bar, which nothing covers any more. Very small cards keep only the top row.

## 0.12.9 - 2026-11-19

### Added

- **Share menu on phones** (app and web): sharing a song, playlist, album or your recap now opens a menu from the bottom instead of only copying. It shows a card with the cover and title, the link, and buttons for Copy link, WhatsApp, Telegram, SMS, e-mail and More (the phone's own share menu). The desktop still copies the link right away.
- **Share songs to Glyph**: sharing a song link to Glyph (Android share menu, or on the computer "Send to" / `glyph <link>`) now opens a small window where you pick where it goes: Liked Songs (ticked at the start), one or more playlists, or a new playlist. A Play button plays it first. Before, the song always went into Liked Songs.
- **Open music files with Glyph**: "Open with -> Glyph" for MP3, FLAC, OGG, M4A, AAC, WAV and MKA files on Windows, macOS, Linux and Android. On the computer the files play at once (several selected files play as one list); "Send to -> Glyph" works too, also for a link dragged out of the browser (a .url file). On the phone the same pick window opens. Songs from such files keep playing from the file after you liked or added them.
- **Copied music links** (computer): copy a Spotify, YouTube or other song or playlist link in another app, switch to Glyph, and a message offers "Add". Can be turned off in Settings > System > "Offer copied music links".

### Fixed

- **Android app stuck: artists, playlists and the start never loaded**: two parts of the app (the media controls, ten times a second, and the jam / output check) could wait for each other forever. Then nothing in the app moved any more: artist pages kept their placeholders, lists did not open, the app sometimes showed "Glyph could not start", and it seemed frozen after coming back from another app. They now always take their turns in the same order.

### Changed

- **Artist pages and lists open faster**: opening an artist or a list sent the whole library (all liked songs and playlists) to the screen again, only to move the sidebar order. Now only the parts that changed are sent (10 KB instead of about 240 KB with 1000 liked songs), and lists that did not change are not redrawn. On the emulator Liked Songs and playlists open after 0.1-0.2 s.
- **Artist pages from the server**: the Glyph server now keeps a whole artist page (popular songs, discography, related artists, fans, photo and banner) for 14 days for everyone, so the app asks once instead of searching and asking four services itself. A new artist shows after about 0.3-0.5 s, one someone else opened before after about 20 ms. Older servers still work: the app looks up what they do not send.
- **More caching**: artist pages and album song lists are kept on the device (artist pages 30 minutes fresh, shown first and refreshed behind for 14 days; albums a week) and also after a restart; offline, the last copy shows instead of an empty page. The app keeps more artist pages (12) and cover lookups (800) in memory before letting go of them.
- **Coming back from another app (Android)**: library changes made while the app was away (songs played, skipped with the media buttons) are sent once on return instead of piling up, and the app only asks for the player and the queue on return instead of the whole app state.

## 0.12.8 - 2026-11-18

### Added

- **Animations: graphics card or processor** (Settings > Appearance > Animations): who draws the background. "Graphics card (GPU)", the default, now computes the whole glow field on the graphics card too (WebGL 2), not only the characters, so the processor stays almost free; a device without WebGL 2 falls back to the processor and the setting says so. "Processor (CPU)" draws everything without the graphics card, for graphics cards that flicker or show a black background. It stays on the device it was set on (`visuals.render_mode`, not synced). Switching takes effect at once.

### Fixed

- **Android app froze after coming back**: while the app was in the background, every library, queue and player update piled up in the paused page and all ran at once on return. Now they wait in the app and only the newest of each is handed over when you come back.
- **Background characters gone after coming back (phones)**: the phone drops the GPU drawing while the app is away; it is now built again when the app returns.

### Changed

- **Songs start faster**: starting a song no longer sends the whole library to the screen before the song is looked up; "recently played" follows a moment later in one update. A song whose source is already being looked up starts as soon as that is done (checked every 25 ms instead of every 100 ms).
- **Search feels quicker**: it starts 300 ms after you stop typing (was 500 ms), and the first hit's source is looked up as soon as it shows, so tapping it plays at once even while other sources still answer.
- **Smoother song lists**: liked and downloaded marks are checked with a quick lookup instead of going through all liked or downloaded songs for every row.
- **Less work while a song plays**: the player state went to the screen ten times a second only because the time moved, and every time the whole player redrew. The screen counts the time on its own, so the state now goes only when something else changes, when the time is off by more than 0.75 s (a seek, buffering) or every 5 s. The time and progress bar now update ten times a second instead of thirty.
- **Lighter background**: the glow field's noise runs without helper functions per cell, and the brightness under text is worked out only when it is checked (about twice a second) instead of for every cell of every frame. It looks the same.
- **Desktop housekeeping**: the 10-per-second task no longer copies the whole settings; while the window is minimized the memory guard checks every 3 s instead of every 0.5 s and sets power saving only when something changed; when memory is high, it empties the working sets every 4 to 10 s instead of every 2 to 5 s and leaves the process that plays the audio alone.
- **Phone layout**: the page runs on under the tab bar and mini player again, so you see it there through a soft fade instead of an empty dark strip.

## 0.12.7 - 2026-11-18

### Fixed

- **Covers stopped loading (phone Home)**: a cover request whose answer never arrived (a lost bridge reply on Android, a stuck download) held one of the five loading slots for good; once all were held, no cover loaded anymore, typically after scrolling down Home. A slot is now freed after 6 s and a request counts as "no cover" after 20 s (asked again later).

### Changed

- **Phone layout**: no dark fill behind the tab bar and mini player any more; the page ends above them with a short fade, so the app background shows there.

## 0.12.6 - 2026-11-18

### Added

- **Performance mode** (Settings > Appearance > Performance): halves the background's frame rate, samples the glow field on a coarser grid, redraws the ASCII characters less often, and turns off ASCII decode effects and the blur behind panels. It stays on the device it was set on (`visuals.performance_mode`, not synced).
- **Settings pictures**: streaming quality is now four picture cards (sound bars and about how much data an hour uses) instead of a dropdown; performance mode has its own picture card.

### Changed

- **Background on the GPU**: the ASCII characters and titlebar dots of the background are drawn by a WebGL shader (`glow-gl.ts`) from the small glow field instead of the CPU filling and uploading a full-window bitmap 6-12 times a second. Without WebGL the CPU path stays.
- **Caching**: album pages, the Home feeds and artist photos are kept across restarts, so they show at once and refresh quietly behind; a failed refresh never empties a page that already shows songs. The web player mirrors a library too big for localStorage into IndexedDB (playlists were empty after a reload until the next sync) and keeps found cover addresses for 7 days.

### Fixed

- **Import order**: sync pushed changed items in key order instead of library order, so liked songs imported on one device appeared shuffled on the others. Pushes and re-encryption pushes now keep the library's order; the web player also pushes liked songs oldest first and keeps a changed playlist (or liked song) in its place instead of moving it.
- **Covers and sidebar icons**: covers asked for while the app was still starting got "no cover" for good, so sidebar entries kept placeholder icons; they are now asked again once the core is up. Newly visible covers load first (newest request first, 5 at a time), playlist mosaics load their first four covers together and cancel when scrolled away, a missing cover is tried once more after 16 s, and sidebar artists show their photo.
- **Smoother lists**: album names and covers found while covers load update the library in one batched event per second instead of one full library event per cover.
- **Android black screen**: after coming back from the background, the app checks that the page still answers; a frozen WebView is recreated and an empty page is reloaded, instead of needing a cache wipe or force close.
- **Playback stopping**: a short network gap while finding the next song no longer skips song after song and stops; the same song is asked for again after 2, 4 and 6 s. Mid-song stream refills wait up to about 11 s (Wi-Fi to mobile data) before giving up, and refused links (4xx) go to re-resolving at once.

## 0.12.5 - 2026-11-16

### Fixed

- **Listening statistics**: a track credited to several artists (`A feat. B`, `A & B`, `A, B`) stored the track's main artist as the display name of every credited artist, so "Top artists" could list the same name twice and the page failed with Svelte's `each_key_duplicate`. Each credited artist now keeps its own spelling, and top artists never repeat a name (existing statistics included).

## 0.12.4 - 2026-11-16

### Added

- **Web Connect (`/web`)**: added browser remote playback support (`web-connect.ts`) over `/v1/devices/playback/*` so web listeners can view their online desktop/mobile devices and control or transfer playback from the Connect panel.
- **Home Quick Picks & Metadata Backfill**: tracks playback source list (`RecentItem::Song.from`), scores ranked quick-pick cards for Home (`home_top`, `ListCard.svelte`), and adds `track_album` / `backfill_track_meta` to populate missing album names and upgrade YouTube thumbnails to album art across library entries.

### Fixed

- **Reconnect & Server URL Migration**: added automatic exponential-backoff reconnection when returning online or recovering from server outages (`controller.rs`), and migrated legacy `server.glyphmusic.workers.dev` URLs to `https://api.glyph.my` (`config.rs`, docs).
- **Desktop & UI**: refined Tauri window capabilities/desktop state handling, player/queue/artist/album/profile views, cover fallback consistency, keyboard shortcuts, and English/German localization strings.

## 0.12.3 - 2026-11-16

### Fixed

- **Artwork & Deduplication**: prefer non-YouTube cover artwork when merging or importing tracks across providers (`prefer_cover`) and automatically upgrade cached 4:3 YouTube thumbnails on disk to square album covers (`cover.rs`).
- **Playback, Preload & Radio**: emit `PreloadFailed` when a preloaded next track fails to open or decode so preload state resets cleanly (`glyph-audio`), clear stale player position/loading flags on track switches (`player_stale`, `restored_pos`), and surface `radio_loading` / offline guards properly during radio continuation.
- **Android Lifecycle & Connectivity**: added `nativeDetach` / `nativeResumed` Activity hooks, bounded event queuing and WebView render-process / main-frame retry recovery (`MainActivity.java`), media service resilience (`PlaybackService.java`), and immediate `set_offline_now` state propagation on platform connectivity changes.
- **Web Player (`/web`) & UI**:
  - Added web PWA manifest (`manifest.webmanifest`) and app icons (`icon-256.png`, `icon-512.png`).
  - Improved web audio background/visibility playback recovery, sync journal canonicalization with `429` retry/cooldown backoff (`web-account.ts`), and `429` backoff during login polling (`account-state.svelte.ts`).
  - Guarded startup against uncaught window errors/rejections (`App.svelte`), added a splash safety timeout (`Splash.svelte`), guarded missing 2D canvas contexts (`glow.ts`), and made `NowPlayingSheet` solid (`#080808`) without translucent blur artifacts.

## 0.12.2 - 2026-11-16

### Fixed

- **Desktop**: made the `mini_show` command asynchronous and thread-safe so opening the desktop mini player no longer deadlocks or freezes the main WebView2 window while audio keeps playing.
- **Mobile & Android**: fixed Android connectivity detection (`NET_CAPABILITY_INTERNET` without requiring strict captive-portal validation) and cleared provider cooldowns/server outage state automatically when network connectivity returns so server search, local search, and playback recover cleanly after network switches.
- **Web player (`/web`)**:
  - Added `/v1/cover` lookup fallback (with deduplicated concurrency-limited LRU caching) so Last.fm (`[LF]`) and synced tracks load cover artwork on Home and lists.
  - Handled `401 Unauthorized` responses on `/v1/account`, `/v1/devices`, and `/v1/sync/*` with a single deduplicated token refresh retry and clean session reset when revoked.
- **UI & Performance**:
  - Virtualized mobile playlist/album/liked/downloads lists (`PhoneListView`) and desktop Recent lists (`ListView`), unloaded offscreen thumbnails (`Cover` and `ListCover`), loaded playlist mosaic covers progressively as rows scroll into view, and incrementally paginated long queues (`BottomSheet`).
  - Removed browser/WebView focus rings and mobile tap highlight boxes on click/tap, made the mobile bottom navigation and mini player bar solid surfaces, and hid visible scrollbars in mobile layout across Home, Search, Library, and the Now Playing sheets.

## 0.12.1 - 2026-11-16

### Fixed

- **Web player (`/web`)**:
  - Moved the hidden YouTube embed host off-screen and clipped (`clip-path: inset(50%)`) so Chromium compositing never paints a dark rectangle over cards or the player bar.
  - Fixed the web mini player closing immediately on open and added Document Picture-in-Picture support (`documentPictureInPicture`) for a chromeless floating mini player (with popup fallback).
  - Preloaded upcoming queue tracks (stream URL resolution cache, cover pre-warming, and secondary `<audio>` pre-buffering for up to 3 upcoming tracks plus hover prefetch).
  - Batched E2E encrypted sync pushes (`<= 250` items / `1.4 MB` per request) so large libraries do not trigger `413 Payload Too Large`.
  - Fixed web login (Argon2 WASM CSP), keybind guard (`keys.ts`), signed-out `/web` hiding Listening Stats and AI Assistants (MCP) settings, artist banner flashing, and mobile search bar focus/tap.
- **Desktop & Android**:
  - Fixed Android startup black screen (`glyph-android` / `MainActivity`) and white transparent desktop mini player window (`#mini`).
  - Added Windows minimize/tray EcoQoS power-saving mode, WebView suspension, and memory trim, plus pausing background ASCII/canvas animation during window resize and UI transitions.

### Changed

- **MCP & Protocol**: added granular MCP settings access modes (`None`, `Read`, `Write`), active MCP session listing/renaming/revocation, `/web#mcp-connect=` pairing prompts, 14-day artist metadata caching, recent searches in empty search view, and borderless segmented pills.

## 0.12.0 - 2026-11-15

### Changed

- **Desktop and Android UI migrated to Tauri 2 + Svelte (`glyph-ui`)**: the desktop app (`glyph-tauri`) and Android WebView shell (`glyph-android`, keeping native `PlaybackService` background playback) now run the shared Svelte interface on top of `glyph-core` and `glyph-audio`, replacing the GPUI UI layer while preserving desktop features (mini player window, tray, media keys, taskbar/Dock integration, Discord Rich Presence, gapless playback, plugins, local HTTP MCP server, and `glyph://` links).
- Linux packages (`.deb` / `.rpm`) now depend on WebKitGTK and GTK 3 (`libwebkit2gtk-4.1-0` / `webkit2gtk4.1`, `libgtk-3-0`, `libayatana-appindicator3-1`) for the Tauri desktop shell.

### Added

- **Web player build (`glyph-ui` web backend)**: adds browser playback mode for `glyph.my/web` using direct provider `<audio>` streams and the official YouTube IFrame embed, browser-local storage (`localStorage`), end-to-end encrypted account sync, listening statistics, and server-relay MCP approval prompts.
- **Public profiles & MCP controls (`glyph-protocol` 0.11.0)**: configurable profile section order (`playlists`, `recent`) and additional MCP playback/queue/device tools (`queue_remove`, `queue_move`, `queue_jump`, `queue_clear`, `start_radio`, `sleep_timer`, `recent_songs`, `list_devices`, `play_on_device`, `select_device`).

## 0.11.0 - 2026-11-14

### Added

- Settings › Account: "Glyph links when sharing" (on by default). Signed in, "Copy link" makes a glyph.my link that plays in the browser, opens in Glyph and works with yt-dlp; off, it copies the song's own link on its platform and lists as a share code.

### Security

- The glib 0.18 and lru 0.12 libraries, both with published security advisories, are gone. Linux no longer needs GTK or WebKit: the official YouTube and SoundCloud player opens in the browser there, and the .deb/.rpm packages stop depending on GTK 3 and WebKitGTK.
- The self-updater uses `zip` 9.5.1 (critical advisory GHSA-m665-v7pm-7grj), and library sync uses `chacha20poly1305` 0.11 (same encryption, existing libraries stay readable).

### Fixed

- macOS: all text shows again. The macOS builds were made without GPUI's text system, so every label, title and value was blank while icons and controls still drew.
- Songs behind YouTube's bot check play again with the built-in r-dlp (r-dlp 0.2.2): its visitor check failed over HTTP/2, so these songs either failed or fell back to the much slower yt-dlp.
- A song clicked right after the start, before Glyph had finished connecting, now plays as soon as it is ready instead of showing "Backend offline" and doing nothing. A search typed in that moment runs again by itself.
- YouTube through the Glyph server: when the server answers without YouTube audio for a song that should come from YouTube (for example with "Use YouTube only"), this computer tries itself with r-dlp before the song counts as not found.

### Changed

- Home appears with the last session's recommendations, popular songs and new releases right away; the fresh rows replace them as they arrive.
- Recommendations load their seed songs side by side, and "New from artists you follow" loads four artists at a time instead of one after another with a pause each.
- Settings › Playback › Sources is split into Search and YouTube, in the order things happen. The switch that turns YouTube and SoundCloud on or off now says so (it was labelled like a player fallback), and the texts no longer call yt-dlp the default.
- Playback errors about YouTube are shown in the app's language instead of an English error message.

## 0.10.1 - 2026-11-02

### Fixed

- Android: the first-start tour's buttons and live illustrations respond to taps again; sideways swipes still turn the page.
- Android: the tour covers the screen fully instead of letting the home screen show through.

## 0.10.0 - 2026-11-02

### Added

- First-start tour: after the splash on a fresh install (desktop and Android), seven short pages introduce search, the library, sound, lyrics, sync and Connect, and colour themes, each with a small live illustration to try out. Arrow keys, Enter and Escape on desktop, swipes on phones; Settings › About › Introduction shows it again.
- A single song link (Spotify, YouTube including Shorts and live links, Deezer) pasted into the search bar adds that song to Liked Songs.
- Android: Glyph appears in the share sheet. Shared song and playlist links, or plain text such as a song name, open like text pasted into the search bar.
- Settings › Playback: "Skip songs that can't play" (on by default) and "Search longer", which tries more videos and other search wordings before a song counts as not found.
- Deleted playlists can be removed from the trash for good.

### Changed

- Local YouTube playback tries the next good matches when the best video will not play and remembers the one that worked.
- The built-in YouTube search retries once after a dropped connection and pauses for one minute only after three failures in a row, instead of ten minutes after the first.

## 0.9.1 - 2026-10-26

### Fixed

- Mobile offline status links directly to Downloads; unavailable songs are dimmed while downloaded, local and fully cached audio remains playable. Search distinguishes unavailable sources from empty results and offers a retry.
- Mobile playlists expose the existing song menu and reuse song data and sort order between frames; covers read only the songs needed for their mosaic.
- Android stops submitting frames when the activity loses focus, keeping the playback task loop responsive for background track preloading and crossfades.
- Touch dragging keeps sliders, equalizer bands, scrollbars and the profile image crop moving beyond the initial gesture threshold.
- Mobile sheets and swipeable rows keep following the finger after moving away from the gesture's starting point.
- Mouse-wheel control works on settings sliders, equalizer bands and mini-player bars, while seek and volume bars keep their configured step sizes.

## 0.9.0 - 2026-10-25

### Added

- **Local files**: Library › Local files plays music from folders on your computer (MP3, FLAC, OGG, M4A, WAV), browsable by folder, artist, album or as one list with its own search. Files play where they are; nothing is copied or uploaded. Tags and embedded covers are read once and only read again when a file changes.
- **Zen mode**: only the cover and the player bar, without sidebar and lyrics. Z, the new button in Now Playing or its view switch turn it on; Esc or the same key ends it.
- **Change every keyboard shortcut**: Settings › About › Shortcuts lists all shortcuts and mouse gestures; click one and press the new key (Esc cancels, Del removes the key, a key another shortcut had moves over). New shortcuts: volume up / down (Ctrl+↑ / ↓), mute (M), like the playing song (Ctrl+Shift+L), shuffle (Ctrl+S), repeat (Ctrl+R), queue (Ctrl+J).
- **Mouse wheel on the player bar**: scrolling over the seek bar jumps 5 s per notch, over the volume 5 %; both steps can be changed or switched off in Settings › Playback › Player.
- **Download button and shortcut in Now Playing**: saves the playing song (Ctrl+D by default); the button can be switched off, the key changed.
- **Choose the download folder** in Settings › Storage. Existing downloads move along; your own files in that folder are never touched or deleted. A finished download's message has a "Show in folder" button (can be switched off).
- **Equalizer: bass and headroom**: an extra bass shelf around 90 Hz and a headroom slider that lowers the level before the equalizer so boosts do not clip.
- **Favourite background visualizer**: Settings › Appearance › Background visualizer keeps one glow shape instead of a new one per song.
- **Text size**: Settings › Appearance › Text size (small to extra large).
- **AI assistants can look things up in the docs**: Glyph's MCP server has two more tools, `docs_search` and `docs_read`, that search and read docs.glyph.my. They are always allowed, whatever the assistant may do otherwise, because they read nothing of yours.

### Changed

- Settings › Sources › "Search" is now "Online search via: This device / Glyph server", so it no longer reads as a search of your own files.
- Lyrics hidden with Ctrl+L stay hidden after a restart (Settings › Playback › Player › Lyrics in Now Playing).

### Fixed

- Changing the download folder preserves the originals until the new index is saved and waits for downloads and freshness checks.
- Closing Settings cancels shortcut recording; local-file playback follows the selected folder and filter, and folder changes during a scan trigger a fresh scan.
- Artist pages said "No songs found" while their albums could be opened and played: songs credited as "Artist - Topic" or together with other artists were not matched, and an artist the search does not know now shows the songs of their latest releases.

## 0.8.0 - 2026-10-23

### Security

- Release files are verified and signed together before publication. Concurrent builds cannot overwrite archives or checksums of a published release.

### Added

- **"?" for songs nobody rated**: YouTube does not say whether a song is explicit. Glyph now looks YouTube results up at Deezer (on the server when search runs there, otherwise from this device); a song found there shows its "E" or nothing, a song found nowhere shows "?" (hover: whether it is explicit cannot be told). "Hide explicit songs" also hides the "?" songs.

- **End-to-end encrypted library**: liked songs, playlists, albums, artists, history, statistics, settings and API keys leave the device encrypted with a key only your devices hold, so the server stores what it cannot read. There is nothing new to remember: signing in with your password opens the library, a new device gets the key through its pairing code or, on the official server, from your other devices. While an account has no password the server keeps the key, so losing a device never loses the library; setting a password replaces that key with one the server never sees. Playlists you show on your profile stay readable, because the server shows them to others. Update every device: older versions do not read encrypted items.
- **Transparency page**: Settings › Server › Transparency lists what the server you use can see (library, API keys, searches and playback, profile, device control, Jam, AI assistants, IP address and ids). Glyph works this out from what it sends itself, not from what the server says. Glyph warns at once when a server does something that only makes sense to read your data: a sign-in salt that would reveal a key, changed encrypted entries, a replaced or removed key, changed pairing messages.
- **What AI assistants may do**: Settings › Integrations › AI assistants now has None, Read or Write for three areas: playback and search, playlists and likes, and listening statistics. Assistants only see the tools you allow, and Glyph refuses every other call, on this computer and through the server. New installs start with Write for playback, Read for playlists and None for statistics, so a song title that tries to instruct an assistant cannot delete or change your playlists.

### Changed

- **Sign-in on other servers stays in the app**: on a server other than the official one, Glyph offers the password form and a pairing code. That server's own sign-in page opens only after a warning, because a modified server could read the password there. The official server keeps its browser page.
- **Pairing codes have four more characters** on servers that support it. The server never sees them; they let the approving device hand the library's key to the new one.
- **Signed updates**: the in-app updater installs a release only when its checksum list carries a valid signature by the Glyph release key for this exact version. Releases without one are shown but not installed; install them by hand if you trust their source.
- Songs that reach you from other people (a Jam host's queue, shared playlist codes, public profiles) lose covers from unknown image hosts, links outside known music sites and malformed ids before Glyph shows or plays them.

### Fixed

- **A modified server could read synced API keys**: it could hand out a sign-in salt that turned the key sent at sign-in into the key that encrypted the API keys. The key that protects your data now comes from a separate derivation that no sign-in salt can match, and Glyph warns when a server tries.
- Plugin setup and permission texts (service keys, lyrics, audio spectrum) are translated into every language Glyph speaks; outside English and German they showed in English.

### Fixed

- Android keeps background playback active while buffering, reports loading separately from playback and avoids redundant media-notification updates.

## 0.7.0 - 2026-10-23

Plugins and extensions, Glyph starting with your computer, real installers on macOS and Linux, and steadier playback on phones.

### Added

- **Plugin extensions** can supply song lyrics, read the audio spectrum, adjust the local equalizer, edit the local queue and show live progress rows. Service keys are set up per plugin and saved in secure storage; plugins that require a key wait for setup. Plugin calls and queues are bounded, direct access to Glyph servers and private networks is blocked, and account, server, provider and update policies remain controlled by Glyph.

- **Plugins**: Settings › Plugins installs colour themes that people publish on GitHub. Listed themes come from the glyphmusic/plugins index, community themes from every repository with the topic glyph-plugin. Plugins are made by other people, not by Glyph, so before the first install of a plugin Glyph asks you to confirm that you install it at your own risk. Glyph loads both straight from GitHub on your device, without the Glyph server. Search the catalog (forgiving, so typos still match), order it by most stars, recently updated or name, and see each plugin's GitHub stars. Installed themes appear in Settings › Appearance. Click a plugin to see its details and colours. Plugins update automatically when the same repository publishes a newer version (Settings › Plugins › Update automatically, on by default). **Install in Glyph** on glyph.my/plugins opens Glyph on that plugin, ready to install (`glyph://plugin/<id>`).
- **Extensions**: plugins can now change far more than colours. An extension can rename any text in Glyph, hide settings rows, add its own page under Settings › Plugins, add sections to Glyph's settings pages and entries to the song menu, and run its own code. The code runs in a sandbox (WebAssembly, with a time and memory budget, stopped after repeated errors) and uses only what its permissions allow: playback and the queue, your library, search, Glyph's settings (never keys, passwords or the server address) and the web hosts it names. Before installing, Glyph lists everything a plugin may do, and asks again when an update wants more. Plugins with code install only from the listed index. Switch any extension off without removing it; anything a plugin adds to Glyph names the plugin.
- **For plugin makers**: drop a folder with a `glyph-plugin.json` (and its `.wasm`) into Glyph's plugins folder and press Settings › Plugins › Plugins folder › Reload to try it before publishing; Reload also restarts its code, and the plugin's page shows what the code logged. Guide and API reference: docs.glyph.my/plugins.
- **Start with your computer** (Windows, macOS, Linux): Settings › System starts Glyph when you sign in. Choose whether it opens its window or waits in the background with an icon in the system tray (macOS: in the Dock). Click the tray icon to open Glyph; its menu also has Play / Pause, Next, Previous and Quit.
- **Glyph installs as a real app on macOS and Linux**: macOS gets a `.dmg` with Glyph.app to drag into Applications, Linux a `.deb` and an `.rpm` that put Glyph into the app launcher and uninstall through the package manager. The portable archives stay. Glyph.app updates itself in place; with the Linux packages, Settings › About links to the new package. If you used an archive before, the launcher entry Glyph made for it is removed, so Glyph is not listed twice.
- **Uninstalling on Windows asks about your data**: delete all app data (downloaded songs, library, playlists, settings, sign-in, caches), only the downloaded songs and caches, or keep everything. The installer also comes in German now.

### Changed

- **Device bans on servers**: the app sends a hardware id, a SHA-256 of the computer's or phone's machine id with a Glyph-only salt, so a server operator can ban a device and the ban survives reinstalling. The machine id itself never leaves the device.
- **New installs play YouTube from this computer with r-dlp**: search still goes through the Glyph server, but YouTube playback starts on "Local" with r-dlp, which needs nothing installed. Existing settings stay as they are.
- **Phone volume keys control the speaker you play on**: while a network device (TV, speaker, Cast, AirPlay, MPD) plays, volume up and down set its volume, also from the lock screen.
- **Pause and volume on network devices react at once**: commands no longer wait behind the device's status checks, and a burst of volume presses goes out as one change.

### Fixed

- **Phone playback in the background no longer stops between songs**: the app stays awake while it finds and loads the next song, and while a network device plays.
- **Scrolling and dragging on phones follow your finger**: a short swipe no longer flings the list at full speed, scrolling stops and coasts like in other Android apps, and taps and swipes no longer stop working after a touch got lost.
- **Playback goes on after the sound output changes**: plugging headphones in or out, or Bluetooth connecting, used to leave the player silently stuck.

## 0.6.1 - 2026-10-22

Devices that follow each other at once, a player that skips songs it cannot play, and a phone app that handles more like one.

### Changed

- **Your devices update instantly**: when you control another signed-in Glyph, a new song, pause, volume or a jump shows up within a moment instead of after several seconds. Glyph also checks in with the server far less often while the live connection is up.
- **A song that cannot play no longer stops the music**: Glyph skips it with a short note and goes on with the next one (after five in a row it stops and says so).
- **Undo after removing**: taking a song out of a playlist, Liked Songs, Recently played or Downloads, and deleting a playlist, shows a toast with an "Undo" button.
- **Sleep timer fades out**: the music gets quieter over the last 30 seconds instead of stopping abruptly; the volume is back when you play again.
- **Radio after a list goes on from it**: when the queue ends with radio on, the new songs are based on the last few songs, join the end of the queue (so "previous" still goes back into the list) and leave out what just played. Every radio also starts faster.
- **Calmer search results**: once results have been on screen for a moment, the top three stay put while more sources answer, so the row you are about to click does not jump away. A song that comes in again with better details moves to its right place, and long result lists rank faster.
- **Shuffle with repeat all mixes every round anew** instead of playing the same shuffled order again, and a round never starts with the song that just ended.
- **Phone lists keep their name in view**: scrolled past the heading, the top bar shows the list's name (and a play button for songs).
- **Long-press menu on phones**: one song header and no Play or Open rows; submenus open as their own sheet with a back arrow.
- **Sheets follow your finger**: pull a sheet down, also straight on from the long press, and let go to close it. The queue and Connect also close from their list.
- Tapping the artist in Now Playing opens their page.
- Searches you leave without picking a result stay in recent searches as text.
- **Text fields edit like everywhere else**: Ctrl+Left/Right (Option on macOS) jump by words, Ctrl+Backspace/Delete remove a word, Shift+Home/End select to the start or end, a double click selects a word and a triple click everything, and Ctrl+Z / Ctrl+Shift+Z (or Ctrl+Y) undo and redo.

### Fixed

- Smart shuffle always puts recently played songs at the end.
- The search history only remembers songs you picked from the search results, not songs started by radio or the play button while the search page was open.
- Sleep timer "end of this song" no longer lets the next song play for a moment before it pauses.
- Android: editing a search field that already has text no longer wipes it.

## 0.6.0 - 2026-10-21

A phone app that feels like one, updates inside Android and smarter search.

### Added

- **Now Playing as a sheet on phones**: it slides up over the page; lyrics open full screen, the queue and Connect as bottom sheets.
- **Swipe gestures on phones**: swipe the mini player, list rows and the side menu.
- **Updates inside the Android app**: Settings > About downloads the new APK, checks it and hands it to Android's installer, no detour over GitHub. The first time, Android asks you to allow Glyph to install apps.
- **Cover and add button in the Android media controls**: the notification and lock screen show the song's cover behind the controls, and a new add button puts the song into Liked Songs (a check once it is there).
- **Smoother switching**: every page change, settings page and sub-tab, search filter, the queue / Connect / "Add songs" panel and its tabs now fade in softly instead of cutting over, and the player's sort and volume menus fade out when they close.

### Changed

- **Better search results**: songs released in your country rank a little higher (nothing is filtered out), artists you searched for count as interests, proper releases rise above uploads without cover or length, and "Artist - Song" uploads no longer push an artist's own releases down.
- Home cards use as few columns as they need, so no card sits alone in a row.
- On large windows the Now Playing cover (and its seek bar) grows up to 360 px.
- Covers that do not load within 4 seconds show the placeholder instead of shimmering forever.
- Phone layout: more even spacing, home cards in two columns, settings rows only wrap when label and control would collide, and Liked Songs explains how to like a song.
- The settings window is taller, so the menu fits with a category open.
- Glyph speaks 8 more languages completely (missing texts filled in).

### Fixed

- The Android app no longer heats up the phone after a few minutes of use: the screen is only redrawn when something changes (at most 60 times a second unless you touch it), the background glow runs at a lower rate, and Now Playing, downloads and the app in the background stop redrawing or polling at full speed.
- Touch scrolling on phones follows only the direction you swipe, so cover rows no longer drift sideways while the page scrolls.
- No stuck highlights after a tap, page titles are no longer cut short, the artist bar stays readable once the photo scrolls away, and empty lists no longer show play buttons.

## 0.5.0 - 2026-10-21

Glyph on your phone, AirPlay, a sleep timer and your library on every device.

### Added

- **Glyph for Android** (preview): the same app on your phone, with a layout made for small screens and playback that keeps going in the background with a media notification. Download `glyph-<version>-android.apk` from the release and install it (it is not in the Play Store yet).
- **AirPlay**: speakers and receivers that speak classic AirPlay (AirPort Express, AV receivers, shairport-sync and many AirPlay speakers) play from the Connect panel. Glyph streams the song itself (lossless, 44.1 kHz) with volume, pause, seek and the song title on the device. Devices that need pairing (newer HomePods, Apple TV) are not supported yet.
- **Your devices in Connect**: other Glyph apps signed in to the same account show up in Connect. Control their playback or move your current queue over to them.
- **Sleep timer**: the timer button in the player bar and Now Playing pauses after 15, 30, 45, 60 or 90 minutes, or at the end of the current song.
- **Sort lists** by title, artist, album or length (sort button on a list page). The choice is remembered per list, and playing follows the order you see.
- **Radio from anything**: "Start radio" on a playlist, album, artist or song mixes songs similar to several songs of the list and spreads out the artists.
- **New from artists you follow** on Home: their releases from the last eight weeks.
- **Your year in Glyph** (with listening statistics on): Statistics > "Your 2026 in Glyph" shows listening time, top artist, favourite hour, day and month and your top songs, which you can save as a playlist or share as a link.

### Changed

- Your account keeps your listening history, recommendations, list choices and statistics. When you sign in, Glyph offers to merge what you did as a guest; signing out switches to the guest library without deleting downloads.
- Playlists can stay on this computer or sync with your account; the playlist page shows which.
- Jam: on glyph.my, changes reach everyone the moment they happen instead of within a few seconds.
- Jam uses less CPU and data, and the jam panel shows the first 20 queued songs ("Show more" for the rest).

## 0.4.1 - 2026-10-20

A small polish release for windows and dialogs.

### Fixed

- Settings and dialogs no longer cover the title bar. You can now move the window and use its buttons while a dialog is open.
- The approval prompt for AI assistants now looks like every other dialog in the app.

## 0.4.0 - 2026-10-20

The big one: bring your music over from other services, a smarter queue, spatial audio and seven new languages.

### Added

- **Transfer music** (Settings > Transfer music, or Library > Transfer music). No login, nothing to set up. From Spotify, copy your liked songs or a playlist in the Spotify app (Ctrl+A, Ctrl+C) and press Paste; from YouTube Music, paste a playlist link or use a Google Takeout file; Deezer and SoundCloud come from a public profile, Last.fm from your user name. It runs in the background, picks up again after a restart, and importing a list twice only adds the new songs.
- **New playlist from a link**: paste a Spotify, Deezer, SoundCloud, YouTube, Apple Music, Bandcamp or Last.fm link instead of typing songs. Playlist files (CSV, Spotify export, M3U, XSPF) work from the same dialog. Pasting a link into search does the same.
- **Up next**: songs you add with "Play next" or "Add to queue" get their own section that always plays first. Click any queued song to jump there.
- **Shuffle styles** (Settings > Playback, or right-click Shuffle): smart shuffle spreads out artists and holds back songs you just heard; fully random is, well, fully random.
- **Spatial audio**: choose Mono, Stereo or Spatial. Spatial keeps 5.1/7.1 surround positions and renders them for headphones.
- **Play on another computer** running Music Player Daemon (MPD), with Glyph as the remote.
- **Listening statistics** (opt-in): time listened, plays, skips, top artists and songs, favourite hours and days. Synced between your devices; turning them off deletes them.
- **Discord Rich Presence** (Settings > Integrations, off by default): show the current song and cover on your Discord profile.
- **AI assistants** can control Glyph (play, queue, search, playlists, likes, lyrics), either locally or through your account with an approval in the app.
- **Lyrics search**: songs found only through their lyrics show up in an "In lyrics" section.
- Right-click menus on the player controls for quick options like mini player style, repeat mode, seeking and output device.
- Artist pages show the full discography, verified badges and an animated equalizer on the playing song.
- Followed artists appear in the sidebar; right-click to hide one.
- Settings > Support > Docs opens the new documentation at docs.glyph.my.
- New languages: Español, Français, Italiano, Polski, Português, Türkçe, Українська.

### Changed

- Lyrics keep the current line centred and glide smoothly from line to line. You can pick another lyrics version and adjust the timing in a new options panel.
- Spotify and YouTube links work without any API keys.
- YouTube search is much faster. You can choose between the built-in r-dlp (default) and yt-dlp.
- Search waits until you stop typing.
- The background animation slows down while Glyph is in the background (you can switch this off), and the window title shows the playing song.

### Fixed

- Server downloads retry short hiccups and fall back to another quality instead of failing.
- "Add to playlist" menus stay on screen and say "No playlists yet" when empty; long playlist names wrap.
- Scrolling on list pages, the playlist info column and the queue panel on the lyrics page.
- Playing an artist only adds the artist to "Recently played", not every song.

## 0.3.0 - 2026-10-19

### Fixed

- Some streamed songs showed a length of 0:00. They now keep their real duration.

### Changed

- Works with servers that only allow signed-in accounts (Glyph Server 0.3.0).

## 0.2.5 - 2026-10-19

More to discover on artist pages.

### Added

- Artists show up in "Recently played" when you play from their page.
- Similar artists at the bottom of every artist page.
- An artist's liked songs and full release list get their own pages.
- The download button tells you how many songs of a list are already saved and how a running download is going.

### Changed

- The radio switch in the queue is greyed out, with an explanation, when the server can't suggest songs.

### Fixed

- Lyrics still load when the server can't fetch them; the app looks them up itself instead of showing an error.

## 0.2.4 - 2026-10-19

Better downloads.

### Added

- **Only YouTube** option in the source settings, for when you want YouTube and nothing else.
- Downloads now share one queue (five at a time by default) that adapts to your connection speed.

### Changed

- YouTube downloads use the same path as playback, so what plays is what you download.

### Fixed

- Two downloads running at once could overwrite each other's temporary files.

## 0.2.3 - 2026-10-19

A smoother, lighter app.

### Added

- Move through song lists with the keyboard.

### Fixed

- Hover, tooltips and sliders no longer get mixed up between the main window and the mini player.
- Editing a playlist on two devices at once no longer loses changes.
- Glow animations keep running while you move the window.
- Russian artist names with separators are split correctly.

### Changed

- Lower memory use: artwork and metadata caches have a size limit, and large libraries no longer slow down long lists.
- Smoother audio with less work on the playback thread.
- The audio stream cache now shows up in the storage settings.

## 0.2.2 - 2026-10-18

Playback starts faster and stops stuttering.

### Added

- **Share links**: when signed in, copy short Glyph links for songs, artists and playlists, with previews. Shared playlists open as a preview you can add to your library.
- Glyph warms up the start of songs you hover, lists you open and the next songs in the queue, so they start instantly (respects data saver).

### Changed

- Downloaded songs play straight away without touching the network. Updated audio is fetched in the background and only swapped in once it's complete and verified.
- Streaming starts playing as soon as the first bytes arrive, also after seeking, and keeps what it has received for replays.
- The next song in the queue preloads earlier, and the seek bar stays where you put it while buffering.
- The playlist editor's Save button only lights up when something actually changed.
- Releases come with a single checksum file. Older versions need one manual update to adopt it.

### Fixed

- Pauses at chunk boundaries while streaming.
- Playback on Windows under load or while minimized.
- Audio devices that accept a stream but never play it no longer load forever; Glyph retries and tells you if the device doesn't respond.
- Playback through proxies that switch between partial and full responses.
- Clicking outside Settings closes it instead of clicking whatever is underneath.
- More space above the queue panel.

## 0.2.1 - 2026-10-18

### Added

- **Choose where YouTube plays from** (Playback > Sources > YouTube playback): your own computer (yt-dlp) or the server. Set per device.
- A proper Windows installer with a Start menu shortcut and uninstaller. Updates replace the existing app instead of installing a second copy.

### Fixed

- Search, playback, profiles and devices failing with "HTTP 400" when signed in.
- Devices and profiles stuck on "loading"; they now show an error and a retry button.
- The app showing up under the wrong name in Windows.

## 0.2.0 - 2026-10-18

The first stable release for every platform.

### Added

- Builds for Windows, macOS (Intel and Apple Silicon) and Linux (x64 and ARM64).

### Changed

- Refreshed interface, playlist controls, profile pictures and mini player.
- Steadier playback: smarter buffering, loudness levelling and recovery from network trouble.
- Better account sync and library activity.

### Fixed

- Missing images, favicon and download page on the website.

## 0.1.0 - 2026-10-17

### Added

- The first public release: search, play, lyrics, library and playlists, with optional account sync.
