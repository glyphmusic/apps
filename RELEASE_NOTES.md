# Glyph 0.19.8 - 2026-12-16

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
