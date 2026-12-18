# Glyph design

Rules for every screen of the desktop app. Reference look: Liner
(screenshots in `../docs/refs/`). When in doubt, compare against them.

## The app is alive

Glyph should feel animated, never static. Nothing appears, disappears or
moves in a single frame.

- **Things move, they don't jump.** Panels slide in and out (queue, player
  bar), groups fold open and shut (settings sub-tabs), lists make room when
  something is dragged over them, and items glide to their new place when the
  order changes.
- **Every press answers.** Buttons give feedback on click: transport
  controls shrink a little and spring back, toggles pop and fill, and icons
  that change state (`Icon.svelte`) morph smoothly from the old glyph into the
  new one.
- **Text arrives.** Titles and labels decode in from ASCII noise; covers
  rise out of an ASCII shimmer while they load.
- **Short and eased.** 150 to 350 ms, ease-out. Motion supports the action,
  it never makes the user wait.
- **Calm when idle.** Only the background glow and small accents keep moving
  on their own; nothing blinks for attention.
- Target 60 fps with Full effects and 24 fps in Performance mode on both
  desktop and phone. Keep the glow and its characters on the same frame.
- Respect reduced motion where the platform asks for it.

Implementation helpers: `Slide` (app.rs) for in/out panels,
`widgets::press` / `press_k` for button pops, `reveal_k` + `decode` for text,
and register any running animation in the app's frame loop
(`app.rs`, "keep rendering while ...") so frames keep coming.

## Corner radii

Use only these four tokens from `glyph-ui/src/app.css` across desktop, compact,
Music and Liquid Glass. Do not add a radius, hardcode pixel corners in a
component, or introduce a different scale for a single screen.

| Token | Size | Use |
| --- | --- | --- |
| `--corner-sm` | 4 px | Small icons, badges, thumbnails up to 48 px |
| `--corner-control` | 6 px | Buttons, inputs, navigation, menu rows |
| `--corner-md` | 8 px | Album covers, cards, menus |
| `--corner-lg` | 12 px | Dialogs, sheets, large panels |

Use `var(...)` in CSS. For numeric props use 4, 6, 8 or 12 via `cornerPx`.
Match placeholders and overlays to their content. Step down for inset
surfaces. Use `0` on flush edges and `inherit` for matching layers.
Keep artist pictures, avatars, play and adjacent save buttons, verified
badges, colour swatches, dots, spinners, switches (track and knob) and rails
fully round.
Theme scaling and animation interpolation may vary these values at runtime.

## Look

- Flat UI. Gradients and glow only in the page background; panels, text and
  buttons are flat: no shadows, no glow, no coloured borders.
- No outlines: menus, panels, dialogs and settings have no border. They stand
  out by a solid (not see-through) fill. Settings blur the page behind them.
- Errors are shown as a calm card (round alert icon, plain sentence, details
  folded away, try again), never as a raw line of text.
- ASCII is an accent only: the background raster, skeleton shimmer, and the
  optional ASCII cover (the real cover drawn in characters).
- **Never use bracketed ASCII labels like `[ BADGE ]`, `[ PREVIEW 0:30 ]`, or
  `[ STATUS ]` anywhere in the UI.** Use clean, flat pills/badges or plain
  labels in normal Inter text (title/sentence case, no square brackets).
- **No ALL-CAPS text.** Section labels, tags, badges, toasts and status lines
  are written normally (no `text-transform: uppercase`, no `.toUpperCase()`
  for display text, no wide letter-spacing). Only short forms (API, MP3, EQ),
  codes the user types and key names stay upper case.
- Everything else is a normal polished desktop UI: Glyph's own round icons
  (`docs/ICONS.md`), Inter, small sizes (about 13.5 px body).
- One accent colour, the pink. Text stays readable on the glow.
- Toggleable things show their state in the icon itself: filled when on.
- Centre things properly; keep spacing tight and consistent.
- **Even edge insets for nested controls.** When a button, clear `x`, badge or
  keycap sits at the edge of an input, chip or bar, its right/left edge inset
  must equal its top/bottom inset (`(innerHeight - controlHeight) / 2`), never
  wider on one side than the other (e.g. a 22 px clear button inside a 32 px
  field gets 5 px right padding, or 4 px when the field has a 1 px border).
- Settings are split into categories (modal with a left nav), never one long
  page.

## Performance

- Build only what is on screen. Long lists use `widgets::virtual_rows`
  (fixed row height, off-screen rows are empty space).
- Scrolling must stay smooth with hundreds of rows.

## Pattern: drag to reorder

Lists the user can order (queue, own playlists, provider priority) are
reordered by dragging the row itself, never with up/down arrows.

- The real row is picked up and follows the cursor (a drag view that looks
  like the row: same height, cover, title; flat lighter surface, no shadow).
- Its place in the list stays empty (the row is hidden, not removed, so the
  list keeps its height).
- The rows between the old and the new place glide one row aside to open a
  gap where it will land. They ease there (about 60 ms time constant), they
  never jump.
- Dropping moves it there; letting go elsewhere puts it back.

Code: `widgets::drag_shift(key, i, Some((from, slot)), pitch)` gives each
row its eased offset; the list's `on_drag_move` turns the cursor's y into
`slot = floor((y - list_top) / pitch)`, `on_drop` commits the move. The
queue (`views::queue_panel`) and playlists (`lists::list_view`, `SongDrag`)
are the reference implementations. Register the animation in the app's
keep-rendering check (`drag_shift_running`).
