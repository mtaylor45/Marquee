# Scenes and themes

A **theme collection** is a named set of **scenes**. A scene is a palette
plus a description of how it should move: which effects it uses when a song
is calm or lifts, how bright each part of the yard should be, and how much
motion there is. Marquee ships one collection, **Christmas at Hogwarts**
(`catalog/themes/christmas-at-hogwarts.json`): eight principal scenes and the
four house scenes.

Scenes are a starting point, not a new kind of effect. Applying one writes
ordinary effects into the sequence (`color_wash`, `wave`, `twinkle`, ...), so
everything you can do to an effect today still works afterwards, the file
format does not change, and a sequence that used a scene plays exactly the
same if the scene is later edited or removed.

## Where scenes show up

* **Sequences → Generate from a song.** Under *Colours*, choose
  *Automatic* (as before) or *A theme scene*. With a scene, the generator
  uses the scene's exact colours. Tick *Use the scene's effects, brightness
  and motion* to also use the rest of the scene; otherwise only the palette changes and the
  generator's choreography stays the same. When a song title matches one of
  the collection's song hints (for example *Hedwig's Theme* → *Hedwig's
  Flight*), the form suggests that scene; nothing is picked for you.
* **Timeline editor → Scene library.** Pick a scene and apply it to:
  1. the selected effect (also reachable from the inspector's *Choose scene
     colours…*),
  2. one analysed song section,
  3. a time range (type it or set it from the playhead; it is drawn on the
     timeline), or
  4. the entire sequence,

  optionally limited to one fixture or group. Anything bigger than one
  effect shows what will change ("This will replace 12 effects, add 30 scene
  effects. 3 locked effects will be kept") and waits for *Confirm*. The
  result is unsaved until *Save changes*, like any other edit.
* **REST and MCP** (below).

Browsing and applying never send anything to lights. Only *Play* does.

## Palette only or full scene

| | Palette only | Full scene |
|---|---|---|
| Effect types, timing, targets, parameters | kept | replaced inside the scope |
| Colours | scene palette (per role, per light's ability) | same |
| Brightness and motion | kept | scene's levels, shaped by song sections |
| Effects crossing the edge of a range | left alone and listed | clipped (or split) at the edge |
| Locked (hand-edited) effects | kept unless *Also replace locked* | kept unless *Also replace locked*; new effects avoid their time |

Full scene expands per light and per song section:

* **Sections**: `intro`, `verse`, `bridge` and `outro` use the scene's
  *calm* look; `buildup`, `chorus` and `drop` use its *lift* look. Intros
  fade in, outros fade out, buildups rise.
* **Light ability (tier)**: pixel lights (T0/T1) get the full look plus the
  optional *sparkle* layer (blend add, 70 %, not in intros and outros).
  Lights that update a few times a second (T2) get a colour wash paced to the
  scene's motion (a gentle pulse in lively choruses). Slow lights (T3) get a
  very slow wash, and scene/preset lights (T4) one steady colour per section.
  On/off-only lights get a plain `on` and never a colour.
* **Motion** becomes effect settings (wash cycles, wave speed, chase and
  meteor cycles per bar, twinkle rate, pulse decay). It is never a strobe.

Scenes never flash: the schema rejects `strobe`, `shimmer` and other
flashing or abrupt effects, and full-scene generation does not add strobes
even when the project allows them.

## Lighting roles

A scene can colour parts of the yard differently: the roofline carries the
main palette, uplighting a deeper wash, pathways and entrance lanterns a
quiet steady light. Tell Marquee which lights play which part in the
editor's *Scene library → Lighting roles*, or in `layout.json`:

```json
"roles": {
  "roofline": ["roof"],
  "architectural_uplighting": ["wash"],
  "pathway": ["path"],
  "entrance_lantern": ["sconces"],
  "seasonal_decoration": ["strings"]
}
```

Values are fixture or group ids. A fixture may have only one role, and
saving a layout with an unknown role, an unknown id or a fixture in two
roles is refused. Lights with no role use the scene's main palette at its
default brightness. Roles are never guessed from device names.

Pathway and entrance-lantern lights stay restrained in every scene: a flat
level, a slow wash or a steady colour, no sparkle.

## Provenance

Effects a scene wrote carry an optional `scene` field:

```json
"scene": {"theme": "christmas-at-hogwarts", "scene": "great-hall", "name": "Christmas in the Great Hall", "version": 1}
```

It is a record only. The inspector shows it ("From scene: …"), and nothing
reads it to render. Older Marquee versions ignore it.

## Your own scenes

The **Scenes** page (`/scenes`) creates, edits, duplicates and deletes your
own scenes. They are saved in the project as
`<project>/catalog/themes/my-scenes.json` (collection *My scenes*), which is
made the first time you save one and removed when its last scene is
deleted.

* Built-in scenes, and scenes from `$MARQUEE_CATALOG`, are read-only.
  *Duplicate and edit* copies one into *My scenes* with its colours, looks
  and role palettes.
* Any collection under `<project>/catalog/themes/` can be edited from the
  page, including files you dropped there by hand.
* Every save goes through the same checks as a hand-written file (below),
  so a scene that saves is one the generator and the editor can use.
  Flashing effects are refused.
* Deleting a scene never changes a sequence: effects are copied into the
  sequence when a scene is applied, and the scene name on them is only a
  record. The page lists the sequences that used a scene before you
  confirm.

## Adding or changing a collection

Collections load from, later overriding earlier by `id`:

1. the bundled `catalog/themes/*.json` (compiled into the binary),
2. `$MARQUEE_CATALOG/themes/*.json` if set,
3. `<project>/catalog/themes/*.json`: drop a file here, no rebuild needed.

A file that fails validation is skipped and reported in the `problems` list
of `GET /api/themes`; the rest still load.

```json
{
  "schema": 1,
  "id": "my-collection",
  "name": "My Collection",
  "version": 1,
  "description": "What it is for.",
  "categories": [{"id": "scenes", "name": "Scenes"}],
  "colors": {
    "deep-red": {"name": "Deep red", "hex": "#8B0000"},
    "gold": {"name": "Gold", "hex": "#D4AF37"}
  },
  "scenes": [{
    "id": "red-and-gold",
    "name": "Red and Gold",
    "category": "scenes",
    "mood": ["warm"],
    "description": "One line for the picker.",
    "choreography": "How it should feel.",
    "palette": ["deep-red", "gold"],
    "motion": 0.4,
    "brightness": {"default": 0.8, "roofline": 0.8, "architectural_uplighting": 0.6, "pathway": 0.4, "entrance_lantern": 0.5},
    "roles": {"pathway": ["gold"]},
    "looks": {
      "calm": {"type": "color_wash"},
      "lift": {"type": "wave", "params": {"wavelength": 0.5}},
      "sparkle": {"type": "twinkle", "params": {"density": 0.1}, "colors": ["gold"]}
    }
  }],
  "songs": [{"title": "Some Song", "scene": "red-and-gold"}]
}
```

Rules (checked by `ThemeCollection::check` and `marquee_render::scene::check`):

* `schema` is 1. Ids are unique within the file. Colour ids are referenced,
  never inlined, so each colour has one name and one hex (`#RRGGBB`).
* `palette` is the colour order shown and used. `unlit` (optional) lists
  palette colours that stand for "dark" (Hufflepuff's charcoal): they are
  used only between brighter colours on pixel lights, never as a fill.
* `motion` and every `brightness` value are 0–1. `brightness.default` is
  used for lights with no role.
* `roles` (optional) gives a role its own palette; missing roles use
  `palette`.
* `looks.calm` and `looks.lift` are required, `looks.sparkle` optional. Each
  is an effect from the list below with only the listed parameters, within
  range. Brightness is set by the scene, not by a look.

| Effect | Parameters |
|---|---|
| `on` | — |
| `color_wash` | `cycles` 0.05–16 |
| `fade` | `from`, `to` 0–1 |
| `chase` | `width` 0.01–1, `cycles` 0.1–64, `reverse` |
| `twinkle` | `density` 0–1, `rate` 0.05–6 |
| `bars` | `bands` 1–32, `speed` −4–4 |
| `pulse` | `decay` 0.5–12, `bpm` 20–300 |
| `wave` | `wavelength` 0.05–4, `speed` −4–4 |
| `meteor` | `tail` 0.01–1, `cycles` 0.1–64 |

Bump `version` when you change a scene; effects keep the version they were
made with in their provenance.

After editing the bundled collection, regenerate the worker's golden file
so the Python tests match the Rust expansion:

```sh
UPDATE_FIXTURES=1 cargo test -p marquee-render worker_style_fixture
```

## API

| | |
|---|---|
| `GET /api/themes` | All collections with colours resolved (`{id, name, hex, rgb}`), role palettes and looks, plus `roles` and `problems` |
| `GET /api/themes/:id` | One collection (404 if unknown) |
| `GET /api/themes/recommend?title=` | Scenes whose song hints match a title (a list, empty when none match) |
| `POST /api/themes/apply` | Body: `{sequence, scene: "theme:scene", mode: "palette"\|"full", scope, targets?, replace_locked?}`. Scope is `{kind: "effect", effect}`, `{kind: "section", index}`, `{kind: "range", start_ms, end_ms}` or `{kind: "sequence"}`. Returns `{sequence, summary}`; saves nothing. |
| `DELETE /api/themes/:id` | Delete a project collection (403 for built-in ones) |
| `POST /api/themes/:id/scenes` | Body: a scene (`{name, mood, description, choreography, colors: [{name, hex}], extra_colors, unlit, motion, brightness, roles, looks, notes}`; colours as hexes). Creates `my-scenes` on first use. Returns `{key}` (`theme:scene`). 403 for read-only collections, 400 with the reason when the scene fails the checks. |
| `PUT /api/themes/:id/scenes/:scene` | Replace a scene in a project collection. Same body. |
| `DELETE /api/themes/:id/scenes/:scene` | Delete it. Returns `{deleted, collection_removed}`. |
| `GET /api/themes/:id/scenes/:scene/usage` | `{sequences}` whose effects came from that scene |
| `POST /api/analyze` | Accepts `scene` and `scene_mode` (`palette` or `full`) alongside the song. `scene` and `palette` together are an error. |

MCP tools: `list_themes`, `get_scene {scene}`, and `apply_scene {sequence,
scene, mode, scope | section, targets}`. MCP changes are saved, go into
*AI scene (mcp)* layers, and never touch locked effects (`replace_locked` is
ignored for MCP).

## How it is built

The catalog and its validation live in `marquee_model::theme`. Scene
expansion lives in one place, `marquee_render::scene`: the editor and MCP
call it directly, and for generation the server resolves the scene into a
per-light, per-section style that it writes into the worker's job file, so
the Python generator places effects on beats and sections but never
re-implements scene rules.
