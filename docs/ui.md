# Web app design

The web app (`web/`) follows the Lightwright "Liquid Glass" style guide.
The core idea: **the content is the colour, the glass is the control.**
In Marquee the content is what your lights are doing, so lit colour on the
dark stage is the only saturated colour on screen. Everything else is
neutral, with amber (the Light product line) for the one main button on
each screen and for switches and sliders.

## Where things are

| Tab | What's there |
|---|---|
| Show | Live strip of every light, what's playing, the clock and next show, set-up checklist, play a playlist or sequence now. Share guest link in the toolbar. |
| Sequences | Being generated, your sequences (play, edit, rename, duplicate, delete). **New** opens a panel: from a song, blank, or import from xLights. The editor opens full screen; effect, layer, song and scene library open as panels. |
| Scenes | The scene library. Picking a scene opens its details; New scene and Edit open the scene editor as a panel. |
| Schedule | Time slots (when) and playlists (what plays). Save is in the toolbar. |
| Lights | A card per light with its live colours. Details (mode, on/off, rename, remove) open in a panel. **Calibrate** and **Add** are in the toolbar. |
| Settings (gear) | Appearance (Theme, Glass, Reduce motion), Music Assistant, location and time zone, brightness and flashing limit, About and updates, sign out. |

The guest page (`/guest`) stands alone: no tabs, no Stop, no token.

## Layout

* Under 900 px: a floating tab bar at the bottom with the red Stop button
  beside it, the page's actions top right, and panels as sheets above the
  tab bar.
* From 900 px: a sidebar on the left, Stop top right, panels on the right
  (372 px, 440 px for wide ones). From 1200 px the page makes room for the
  panel instead of being covered.
* One panel at a time. Escape, the close button or tapping outside closes it.

## Rules followed

* Glass (`.glass`, `.glass-thick`) only on the tab bar, sidebar, toolbar,
  now-playing capsule, menus and panels. Never on cards or rows, never glass
  inside glass (controls inside a panel use a flat fill).
* At most four blurred surfaces on screen.
* One tinted (`.btn-prominent`) button per view.
* Status is always a word with an icon (`.status`), never colour alone.
* A light Marquee hasn't sent anything to yet is drawn as an outline, not a
  guessed colour.
* Dark and light themes are both complete; high-contrast values apply
  automatically when the system asks for more contrast.
* No raw hex in components except on the stage (lit colours, unlit outlines).
* System fonts only, no web fonts. Phosphor icons (MIT) from one sprite,
  `static/icons.svg`: fill for places and objects, bold for actions. No emoji.

## Files

| File | What it is |
|---|---|
| `web/src/lib/styles/lightwright.css` | Tokens, glass and components from the guide (Appendix A). |
| `web/static/lightwright-ui.js` | Applies theme, glass and motion before the first paint (Appendix B). |
| `web/src/lib/styles/marquee.css` | App shell and page patterns, built only from the tokens. |
| `web/src/lib/ui.svelte.ts` | Toolbar actions, the open panel, and app-wide messages. |
| `web/src/lib/Panel.svelte` | The sheet / side panel. |
| `web/src/lib/Icon.svelte` | One icon from the sprite. |
| `web/src/lib/YardStrip.svelte` | The live strip on the Show tab. |
| `web/src/lib/appearance.svelte.ts` | Settings → Appearance. |

When you change files the offline shell caches (`static/sw.js` `SHELL`),
bump `CACHE` so phones pick up the new version.
