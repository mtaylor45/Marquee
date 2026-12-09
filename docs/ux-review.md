# Creating a show: UX review

A review of the path from a fresh install to a show that runs on its own,
with suggested improvements. Items marked **Done** are in this change. The
rest are proposals, roughly in order of value for the effort.

## The path today

1. **Devices → Add a device**: pick the ecosystem, connect, pick the model,
   draw where it is. Good: a guided four-step wizard.
2. **Calibrate** (optional): phone camera and microphone measure delays.
3. **Sequences → Generate from a song**: queue a job for the Python worker,
   then edit the result in the timeline.
4. **Schedule**: build a playlist, then a time slot that plays it.
5. **Settings**: location (for sunset) and Music Assistant.

### Where people get stuck

| Problem | Effect |
|---|---|
| Nothing says where to start or what is left to do. The navigation is in no particular order. | New users wander between pages. |
| Generating said "Job queued" and nothing else. Nothing showed whether the worker was running, and only one job was visible at a time. | It looks broken. If the worker isn't running, nothing ever happens and nothing says why. |
| Schedule days were typed as raw RRULE text (`FREQ=WEEKLY;BYDAY=FR,SA`). Start offsets were a bare number whose sign meant before or after. Playlists couldn't be reordered. | Scheduling, the last step to an automatic show, was the hardest one. |
| The editor had no undo, and nothing warned before leaving with unsaved edits. | Fear of experimenting, and lost work. |
| The editor's "What each light will do" lanes only refreshed on save. | You couldn't check what a change does on slow lights before saving it. |
| Settings asked for a Music Assistant player id and typed latitude/longitude. | Hard to find values by hand. |

## Done in this change

- **Setup checklist on the Show page.** It's worked out from the project:
  lights, a sequence, location and a working schedule are the required steps;
  music and calibration are optional. It always points to the next step with
  one button. The optional steps can be hidden.
- **Navigation follows the workflow.** Show, Sequences and Schedule (everyday
  work) come before Devices, Yard, Calibrate and Settings (one-time setup).
- **Generation queue.**
  - Every job is listed with its state (waiting, generating, ready, failed),
    how long it has waited or run, and its error.
  - Queued jobs can be cancelled and finished ones cleared.
  - The form resets after each song, so several songs can be queued in a row.
  - The worker now sends a heartbeat. If it isn't running, the page says so
    and shows how to start it.
  - A warning appears when the name you've chosen belongs to an existing
    sequence (generated effects get replaced; your edits are kept).
- **Sequence list** has Edit and Play next to each sequence.
- **Schedule without RRULE.**
  - Day chips (*Every day*, Mon–Sun), season month chips and an optional last
    night replace the rule text.
  - Start and end are "N min before/after sunset" or a clock time.
  - Each time slot has a one-line summary ("Every day in Nov and Dec, 15 min
    after sunset until 22:00 …").
  - *Set up an evening show* creates a working playlist and time slot in one
    click.
  - Playlists can be reordered and shuffled, and *Add all the others* adds
    every remaining sequence.
  - An *Unsaved changes* marker and a leave-page warning guard edits.
  - Rules the chips can't show stay editable as text.
- **Editor.**
  - Undo and Redo buttons; Ctrl/Cmd+Z, Ctrl+Shift+Z and Ctrl+S.
  - A warning before leaving with unsaved edits.
  - The light lanes preview the unsaved working copy, through a new
    `POST /api/preview`.
  - The Play button says it plays the saved version while there are unsaved
    edits.
- **Settings.** Pick the scheduled-show speaker from a list, and fill the
  location from the device (*Use this device's location*).

## Follow-up: create, read, update and delete everywhere

Every list a person builds in the UI can now be created, opened, changed,
saved and deleted from the UI:

| Thing | Create | Change | Delete |
|---|---|---|---|
| Sequences | Generate, import, or *Start from scratch* (`POST /api/sequences`) | Editor; *More → Rename* (`POST …/rename`, updates playlists); *Duplicate* | *More → Delete* (`DELETE /api/sequences/:name`); takes it out of playlists, refused while it is playing |
| Layers in a sequence | *Add layer* | Click the layer name: name, blend, opacity, move up or down | *Delete layer* (asks first when it has effects) |
| Effects | *Add* on a layer, scenes | Inspector, drag | *Delete effect* |
| Scenes | *Scenes → New scene*, *Duplicate* | *Edit* (your own scenes only; built-in ones are copied first) | *Delete*, after showing which sequences used it |
| Devices | *Add a light* | *Edit* (name, address), mode, enable | *Remove* |
| Light and speaker delays | Calibrate | Measure again | *Saved measurements → Reset to estimate / Forget* |
| Playlists, time slots | Schedule | Schedule | *Remove* |
| Song analysis | Generate | — | *Clear* on a finished job |

Not covered: layout groups have no editor (they come from imports), and
Settings is one record that is changed, not deleted.

## Further suggestions

### High value

1. **One "New show" flow.** Song → look (automatic or a scene) → generate →
   "Add to tonight's show". This chains Sequences and Schedule so a first show
   needs only one page.
2. **Push job updates over the WebSocket** instead of polling. Show a small
   global "2 generating" indicator in the header with a toast when one is ready.
3. **Show only the settings that apply to the selected effect** in the
   inspector. Today every effect shows `speed`, `cycles`, `width`, `density`,
   `decay` and `hz`. The parameter list already exists in
   `marquee_render::scene::PARAMS`; serve it from `/api/effects`. Show
   brightness as a percentage slider and times in seconds rather than ms.
4. **A timeline row per light (or group) inside each layer.** Overlapping
   effects for different lights now stack in one row and hide each other. A
   fixture filter would help large yards.
5. **Play the working copy** from the editor without saving: the engine
   already renders from a `Sequence`.
6. **Manage sequences:** *done in the follow-up below* (rename, duplicate,
   delete, start from scratch). Still open: show song, length and
   last-edited time in the list, which needs list metadata from the API.

### Medium

7. A "Load the demo" button in empty states, instead of telling people to run
   `marquee demo`.
8. Explain tiers (T0–T4) where they appear, with a legend or tooltip in plain
   words ("updates 30 times a second", "on/off only").
9. A step-by-step mode for Calibrate, ordered by which lights matter most
   (slowest first).
10. Reconnect to Music Assistant when its settings change, instead of asking
    for a restart.
11. A bottom tab bar on phones. The seven-item top navigation scrolls
    sideways.
12. Make the timeline's effect resize work from the keyboard, not just
    nudging.

### Robustness noticed along the way

13. Request bodies are capped at axum's 2 MB default. Very large sequences
    will fail to save, preview or apply scenes. Raise the limit for those
    routes.
14. Job ids are `<ms>-<name>`, so two requests for the same name within one
    millisecond overwrite each other. Add a random suffix.
15. The old schedule page bound the end time's `hhmm` even when the end was
    sunset-relative. The new editor replaces the anchor object instead.
