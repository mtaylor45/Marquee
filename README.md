# Marquee

A self-hosted light show sequencer and show server that works with any
light ecosystem. Marquee plays sequenced, music-synced shows across
**every** light you own. That includes pixel controllers, Hue, LIFX, Govee,
WLED, Caséta, LiteTunes and anything Home Assistant can reach. It makes each
light land on the beat by knowing how fast it can change and how late it
reacts.

It imports and exports xLights files (`.xsq`, `xlights_rgbeffects.xml`,
`xlights_networks.xml`, `.xtiming`, `.fseq`) but contains no xLights code.

> Not affiliated with xLights, Philips Hue/Signify, LIFX, Govee, Lutron,
> Sylvania/LEDVANCE or Music Assistant. Vendor protocols are used for
> interoperability.

![The Show page while a sequence plays: the light strip along the top shows what each light is doing right now](docs/screenshots/show.png)

* [Features](#features)
* [Screenshots](#screenshots)
* [Install](#install): [try it without lights](#try-it-without-lights) · [Docker](#docker-compose) · [native](#native-install) · [updating](#updating)
* [Configure](#configure)
* [Create your first show](#create-your-first-show)
* [Repository layout](#repository-layout) · [Tests](#tests) · [License](#license)

## Features

### Why another sequencer

xLights assumes every output is a fast, uniform DMX/pixel channel. Consumer
lights are not:
* Hue Entertainment streams to lamps at about 25 Hz.
* LIFX wants at most 20 messages a second.
* Govee drops packets while it is busy.
* Nanoleaf caps external control at 10 Hz.
* Hue REST manages about 10 commands a second per bridge.
* A Caséta dimmer can take over a second to react.

Marquee's core is built around that:

* **Capability tiers.** Every device gets a tier, from T0 (raw stream) to
  T4 (scene only).
* **Degradation compiler.** The same effect becomes whatever each tier can
  show:
  * full frames
  * paced frames that keep the beat peaks
  * keyframes using the light's own transitions, simplified with
    Ramer–Douglas–Peucker and snapped to the beat
  * or one decision per song section
* **Latency-offset scheduling.** Each device gets its commands early, by
  its measured latency. Commands go through per-device *and* per-bridge
  token buckets, and a queue that keeps only the latest command.
* **Strobe safety.** Flashing is limited to 4 Hz by default, with a hard
  cap of 8 Hz, applied after degradation.

### What you can do today

The web app has five tabs: **Show**, **Sequences**, **Scenes**, **Schedule**
and **Lights**. On a phone they sit in a tab bar at the bottom; on a wider
screen they move to a sidebar. Settings is behind the gear. A red **Stop**
button is on every screen: one tap blacks out every light and pauses the
schedule, and the message that follows has a **Turn back on** button. The
look follows a "Liquid Glass" style: glass only for controls and navigation,
the lights' own colours as the content, dark and light themes, and Solid
glass and Reduce motion options in Settings (`docs/ui.md`).

| Area | What it does |
|---|---|
| **Show** | The server's clock and a countdown to the next scheduled show, with any reason a scheduled show couldn't play. Play now for a whole playlist (with *Next song*) or a single sequence, a progress bar you can seek, and a stop button for the show. **Share guest link** (top right) copies a link to a view-only page (`/guest`) for neighbours and visitors: what's playing, the next song, and this week's show times. It needs no token and has no controls or links into the app. A live strip of every light at the top, and a capsule above the tab bar on every screen while something is playing. A getting-started checklist for new projects. |
| **Sequences from a song** | Pick a song from your music folder (searchable). The analysis worker finds beats, bars, sections, onsets and, optionally, stems and lyrics. It then lays out effects each light can actually show. A queue shows progress and warns when the worker is not running. |
| **Timeline editor** | Timing tracks and layers (name, blend, opacity, order). 13 effects that you drag to move and resize. Palettes, brightness ramps, beat snapping, undo/redo and keyboard nudging. A live preview of what every light will do, before you save. Anything you edit is locked and survives regeneration. |
| **Scenes** | Ready-made palettes with choreography for a whole sequence, a song section, a time range or one effect. The *Christmas at Hogwarts* collection ships built in. You can create, edit, duplicate and delete your own scenes (`docs/themes.md`). |
| **Manage everything** | Sequences can be started from scratch, renamed (playlists follow), duplicated and deleted. Devices, playlists, schedules and calibrations can all be created, changed and removed from the UI. |
| **Schedule** | Playlists, plus time slots that start at a clock time or around sunset or sunrise. Pick days and season months, a last night, a hard curfew and the speaker for that slot's music. Scheduled shows play each song on the speaker with the lights following; Stop during a slot holds the schedule until the slot ends (or *Turn schedule back on*). |
| **Lights** | A card for every light, with its live colours, tier, delay and a **Test** button; details open in a side panel. An **Add a light** wizard: ecosystem, connect or pair, pick the device and its catalog model, then draw where it is on the house. Network discovery, mode switching, and on or off for shows. Ecosystems and models are JSON in `catalog/` (`docs/ecosystems.md`). |
| **Calibrate** | From the Lights tab. Point a phone camera at a light to measure its delay, synced to the server clock over the WebSocket. A microphone and click track measure speaker delay. Saved measurements can be reset. |
| **Music** | With Music Assistant connected, the song plays on any speaker it controls. The lights lock to that speaker, follow pause, seek and stop, and correct for its measured delay (`docs/show-mode.md`). Songs come from `<project>/audio/`, which can be a read-only mount of your whole library (`docs/music-library.md`). |
| **Home Assistant** | A custom integration (HACS-style) with a media player, playlist and sequence selects, a show-mode switch, master brightness, sensors and an emergency stop (`ha-integration/`). |
| **About and updates** | In Settings. The running version and build, a check for new commits on GitHub, and an **Update** button that pulls, rebuilds and restarts Marquee from the web app (native installs with the update service). |
| **AI and MCP** | An MCP endpoint at `/mcp` lets an LLM read the layout and analysis, add effects, apply scenes and check what each light will do. Locked effects are never touched. |
| **Interop** | Import and export `.xsq`. Import xLights layouts and networks, and `.xtiming` timing tracks. Render to FSEQ v1/v2 for pixel controllers. |
| **Plugins** | Out-of-process drivers over JSON-RPC (Rust, Python and TypeScript SDKs). Bundled: Caséta LEAP, Home Assistant entities and LiteTunes (`docs/plugin-sdk.md`). |

Supported directly: Govee LAN (colorwc, razer, ptReal), LIFX LAN (bulbs and
multizone), Hue Entertainment (DTLS), WLED, DDP and sACN pixel controllers.
Through plugins: Lutron Caséta, LiteTunes, and any light or switch in Home
Assistant.

Planned, not built yet: Matter (and through it Google Home, Alexa and Apple
Home), MQTT, FPP upload, moving heads. See `docs/roadmap.md` for the full
status.

## Screenshots

These were taken from the demo project (`marquee demo`) running with
`--dry-run`, so no real lights were driven.

| | |
|---|---|
| ![Sequence list with rename, duplicate and delete, plus generate, start from scratch and import](docs/screenshots/sequences.png) **Sequences**: generate from a song, start from scratch, import, rename, duplicate or delete | ![Timeline editor with timing tracks, two generated layers and per-light preview lanes](docs/screenshots/editor.png) **Editor**: timing tracks, layers, effects and a preview of what each light will do |
| ![Scene library showing the Christmas at Hogwarts collection](docs/screenshots/scenes.png) **Scenes**: browse built-in scenes and your own | ![Scene editor with colours, motion, brightness per role and effects](docs/screenshots/scene-editor.png) **Scene editor**: colours, motion, brightness per part of the yard, effects |
| ![Schedule with a sunset time slot for November to January](docs/screenshots/schedule.png) **Schedule**: sunset or clock start, days, season and curfew | ![Device list with tier, latency and calibration status](docs/screenshots/devices.png) **Devices**: tier, latency, test, edit, enable and remove |
| ![Add a device wizard, step one: choose the ecosystem](docs/screenshots/add-device.png) **Add a device**: ecosystem, connect, device, placement | ![Calibration page with camera, speaker delay and saved measurements](docs/screenshots/calibrate.png) **Calibrate**: light and speaker delays |
| ![Settings with Music Assistant, location, flashing limit and master brightness](docs/screenshots/settings.png) **Settings**: music, location and safety | |

<img src="docs/screenshots/phone-show.png" alt="The Show page on a phone while a sequence plays" width="300">

The whole UI works on a phone, which is also how the camera and microphone
calibration run.

## Install

Marquee has two parts:

* **`marquee`**: the show server. This is one Rust binary that serves the
  web app, the API, the WebSocket and the MCP endpoint. It runs the
  schedule and drives the lights.
* **`marquee-worker`**: the Python song-analysis worker. It is only needed
  to generate sequences from songs. It shares the project folder with the
  server.

The server must be on the **same network segment as the lights**. Govee and
LIFX discovery, sACN multicast, mDNS and WLED audio sync use multicast or
broadcast, and those don't cross Docker bridge networks or routed VLANs. On
Docker, that means `network_mode: host`.

Requirements to build from source:

| | |
|---|---|
| Rust | `rustup`. The toolchain (1.100.1) is pinned in `rust-toolchain.toml` and installs itself. |
| Node.js | 22.18 or newer. It builds the web app and runs the TypeScript LiteTunes plugin. |
| Python | 3.10 or newer, for the worker and the Caséta and Home Assistant plugins. |
| OS | Linux. The Docker images are Debian bookworm, and the native steps below are for Debian/Ubuntu. |

### Try it without lights

```sh
git clone https://github.com/mtaylor45/Marquee.git && cd Marquee
cargo build --release -p marquee-server
(cd web && npm ci && npm run build)
./target/release/marquee -p ./project demo           # example front-yard plan + a 32 s sequence
./target/release/marquee -p ./project explain demo   # what each light will actually do
./target/release/marquee -p ./project serve --dry-run
# open http://localhost:8070
```

`--dry-run` logs what would be sent instead of driving devices. To generate
sequences from songs too:

```sh
python3 -m venv .venv-worker
.venv-worker/bin/pip install './worker[audio]'     # add [full] for stems and lyrics (~4 GB of models)
cp song.mp3 project/audio/
.venv-worker/bin/marquee-worker watch --project ./project
```

The worker picks up jobs you start on the **Sequences** page. You can also
run one directly with
`marquee-worker generate project/audio/song.mp3 --project ./project --name "My song"`.

### Docker Compose

```sh
cd deploy
MARQUEE_TOKEN=$(openssl rand -hex 24) TZ=America/New_York \
  docker compose up -d --build
```

* `marquee-core` runs with host networking on port 8070. Its project lives
  in the `marquee-data` volume at `/data`. The bundled plugins and Node 22
  are in the image.
* `marquee-worker` analyses songs from the same volume. Set
  `WORKER_EXTRAS=full` to build it with stems and lyrics.
* To use your own music library, mount it read-only at `/data/audio` on
  both services.
* USB DMX: uncomment the `devices:` line and install
  `deploy/99-marquee-dmx.rules`.

`deploy/stack.yml` is a Docker Swarm variant. `deploy/nginx.conf.example`
puts Marquee behind HTTPS. HTTPS is needed for the phone camera, the
microphone and installing the app. See `docs/deploy.md` for firewall and
VLAN notes.

### Native install

This assumes a Debian/Ubuntu host. Use the same paths, or change them in the
unit files.

```sh
# 1. A service user that owns the code and the project.
sudo useradd --system --home-dir /opt/marquee --create-home --shell /bin/bash marquee
sudo mkdir -p /var/lib/marquee/project && sudo chown -R marquee: /var/lib/marquee
sudo apt install -y build-essential pkg-config libssl-dev python3-venv python3-pip git

# 2. Build as that user (install rustup and Node 22 for it first).
sudo -iu marquee
git clone https://github.com/mtaylor45/Marquee.git src && cd src
cargo build --release -p marquee-server
(cd web && npm ci && npm run build)
python3 -m venv .venv-worker && .venv-worker/bin/pip install './worker[audio]'
.venv-worker/bin/pip install pylutron-caseta   # only for Lutron Caséta (see below)
exit

# 3. Run both as services, plus the update service the About page uses.
#    (Name the files: your shell may not be allowed to list /opt/marquee.)
sudo cp /opt/marquee/src/deploy/systemd/{marquee.service,marquee-worker.service,marquee-update.service,marquee-update.path} /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable --now marquee marquee-worker marquee-update.path
curl -s http://localhost:8070/api/health
```

`deploy/systemd/` has example units for the server, the worker and updates
(see [Updating](#updating)). They are
a starting point; check the paths against your host. The Caséta plugin runs
with `python3` by default. If you installed `pylutron-caseta` into the venv
as above, point the plugin at it in the project's `settings.json`:

```json
"plugins": {"leap": {"command": "/opt/marquee/src/.venv-worker/bin/python3", "args": ["/opt/marquee/src/drivers/leap/marquee_leap.py"]}}
```
 To protect the API,
add `MARQUEE_TOKEN` (see [Configure](#configure)). Logs:
`journalctl -u marquee -f`.

### Updating

An update is a pull, a rebuild and a restart; your project folder is not
touched. `scripts/update.sh` does the pull and rebuild (the server, the web
app, and the worker when it changed), and `marquee-update.service` runs it
and then restarts Marquee. Install the update service once:

```sh
sudo cp /opt/marquee/src/deploy/systemd/{marquee-update.service,marquee-update.path} /etc/systemd/system/
sudo systemctl daemon-reload && sudo systemctl enable --now marquee-update.path
```

The server finds its checkout from its working directory, which
`marquee.service` already sets, so an existing `marquee.service` works as is.

Then either:

* **From the web app:** **About** shows the running build and checks
  GitHub for new commits. When there are some, press **Update**. The page
  shows each step, Marquee restarts at the end and the page reloads on the
  new version. It is refused while a show is playing.
* **From a shell:** `sudo systemctl start marquee-update` does the same and
  waits until it's done (`journalctl -u marquee-update` for the log).
  `scripts/update.sh --check` only reports whether anything is new.

How it works: the server runs as `marquee` and can't restart itself, so
**Update** writes `<project>/update/request`. `marquee-update.path` sees the
file and starts the service, which writes its progress to
`<project>/update/status.json` and `update.log` for the page. A build that
fails leaves the running version alone. The checkout must have no local
changes to tracked files. If `cargo` or `npm` live somewhere a service can't
see, set `PATH` in `/etc/marquee/update.env`.

Without the update service, by hand:

```sh
sudo -iu marquee
cd ~/src && git pull
cargo build --release -p marquee-server
(cd web && npm ci && npm run build)
.venv-worker/bin/pip install './worker[audio]'
exit
sudo systemctl restart marquee marquee-worker
```

With Docker: `git pull && docker compose up -d --build` in `deploy/`. The
About page shows the version there but doesn't offer **Update**.

## Configure

### Server options

Every option is a command-line flag or an environment variable.

| Variable | Flag | Default | What |
|---|---|---|---|
| `MARQUEE_PROJECT` | `-p`, `--project` | `./project` | Project folder (devices, layout, sequences, audio, settings) |
| `MARQUEE_LISTEN` | `--listen` | `0.0.0.0:8070` | Address and port for the web app and API |
| `MARQUEE_WEB` | `--web` | `./web/build` | Built web app to serve at `/` |
| `MARQUEE_TOKEN` | `--token` | none | Bearer token required for the API. Home Assistant and MCP clients send it. Recommended whenever other people share the network. |
| `MARQUEE_DRY_RUN` | `--dry-run` | off | Log output instead of driving real devices |
| `MARQUEE_DRIVERS` | | `./drivers` | Where the bundled plugins live |
| `MARQUEE_SRC` | | working directory | The git checkout Marquee was built from, for the About page's update check |
| `MARQUEE_CATALOG` | | none | An extra catalog folder (ecosystems, models, scene collections) shared by several projects |
| `RUST_LOG` | | | Log level, e.g. `info` or `marquee_server=debug` |
| `TZ` | | host | Server time zone, used for the schedule when Settings leaves the time zone unset |

### In the app

Most configuration happens in the web app and is saved in the project
folder:

1. **Settings → Location and safety.** Set your latitude and longitude, or
   use *Use this device's location*, so sunset times are right. Choose the
   **time zone** (that button fills it in too): clock times, sunset times
   and the show clock use it, with daylight saving. Left unset, Marquee uses
   the server's time zone. Many Linux servers run on UTC, and then the app
   warns you and suggests the browser's zone. Set the
   flashing limit (4 per second by default, never above 8) and the master
   brightness.
2. **Settings → Music Assistant** (optional). Enter Music Assistant's
   address and a long-lived token, and choose the **default speaker**.
   Scheduled shows play their music there unless a time slot picks another,
   and *Play now* starts with it selected. Changes apply without a restart. If speakers can't reach Marquee by its guessed address, set
   *Address speakers use to reach Marquee* (e.g.
   `http://192.168.1.10:8070`).
3. **Devices → Add a device.** Connect each ecosystem once. Hue and Caséta
   pair with the bridge button, Home Assistant needs a token, LiteTunes
   needs the lumitunes address. Then add lights. Govee needs *LAN Control*
   turned on in the Govee Home app. Secrets are stored in the project's
   `connections.json`.
4. **Calibrate.** Measure each light, slowest first, and each speaker. Until
   then, lights use an estimate for their type.

### From the command line

```sh
marquee setup catalog                       # ecosystems and models
marquee setup connect home-assistant url=http://ha:8123 token=…
marquee setup discover govee                # what an ecosystem offers, with suggested models
marquee setup apply examples/plans/front-yard.json  # add devices, placements and groups from a plan
marquee setup address roof 192.168.10.59    # set an address when discovery can't cross VLANs
marquee discover --add                      # find Govee and LIFX lights on the LAN
marquee import-layout xlights_rgbeffects.xml
marquee import-xsq "My show.xsq" "My show"
marquee render "My song" --out my-song.fseq  # FSEQ for T0/T1 pixel controllers
```

Every command takes `-p <project>`. `marquee <command> --help` lists the
options. `docs/my-yard.md` walks through a real yard end to end.

### Project folder

| Path | What |
|---|---|
| `devices.json`, `layout.json` | Lights, their tiers and timing, and where they are |
| `sequences/*.mqseq` | Sequences (JSON) |
| `playlists.json`, `schedules.json`, `settings.json` | Show schedule and settings |
| `connections.json` | Ecosystem credentials. Keep this private. |
| `audio/` | Songs. A read-only mount of your library works. |
| `analysis/` | Song analysis cache and the worker's job queue |
| `catalog/` | Your own models, ecosystems and scenes (`catalog/themes/my-scenes.json`) |
| `render/` | Rendered output |

Back up the project folder and you have backed up the show.

### Home Assistant

Copy `ha-integration/custom_components/marquee` into Home Assistant's
`config/custom_components/`, restart Home Assistant, then add the *Marquee*
integration with the server address (e.g. `http://marquee:8070`) and
`MARQUEE_TOKEN`. It provides:
* a media player
* sequence and playlist selects
* a show-mode switch
* master brightness
* now-playing and next-show sensors
* an emergency stop button

### MCP

Point an MCP client at `http://<host>:8070/mcp` (JSON-RPC over HTTP POST),
with `Authorization: Bearer <MARQUEE_TOKEN>` when a token is set. The tools
are:
* `get_layout`, `list_sequences`, `get_analysis`
* `add_effects`, `render_preview`, `get_frame_stats`
* `list_themes`, `get_scene`, `apply_scene`

## Create your first show

1. **Devices → Add a device** for each light. Draw where it sits on the
   house.
2. **Sequences → Generate from a song.** Pick a song, optionally a scene,
   and generate. Or **Start from scratch** and build it by hand.
3. Open it in the editor. Change what you like; your edits are locked, so
   regenerating keeps them. **Save changes.**
4. **Show → Play** to try it, with music on a speaker if Music Assistant is
   connected.
5. **Schedule.** Put sequences in a playlist and add a time slot, such as
   "15 min after sunset until 22:00, November to January, never after
   22:30".
6. **Calibrate** the slow lights and the speaker so everything lands on the
   beat.

The Show page's checklist tracks these steps.

## Repository layout

| Path | What |
|---|---|
| `core/crates/marquee-model` | Devices, capabilities, tiers, timing profiles, layout, `.mqseq` sequences |
| `core/crates/marquee-fseq` | Clean-room FSEQ v1/v2 reader and writer (none/zlib/zstd, sparse ranges) |
| `core/crates/marquee-render` | 13 effects, layers and blending, device mapping, the degradation compiler, strobe policy, scenes |
| `core/crates/marquee-sched` | Timeline clock, token buckets, the latest-wins executor |
| `core/crates/marquee-drivers` | DDP, WLED realtime and audio sync, sACN, Govee (colorwc/razer/ptReal), LIFX LAN, Hue Entertainment (DTLS), discovery, simulators, plugin host |
| `core/crates/marquee-interop` | xLights `.xsq`, rgbeffects, networks and `.xtiming` |
| `core/crates/marquee-server` | The `marquee` binary: REST, WebSocket, MCP, playback engine, calendar and sunset scheduler, Music Assistant client |
| `sdk/{rust,python,ts}` | Plugin SDKs (JSON-RPC over stdio); see `docs/plugin-sdk.md` |
| `catalog/` | Ecosystems, device models and scene collections (data, overridable per project) |
| `examples/plans/` | Setup plans: devices, placements and groups, applied with `marquee setup apply` |
| `drivers/` | Out-of-process plugins: `lumitunes` (TS; light, outlets, speaker), `leap` (Caséta; dimmers, plugs, switches), `ha-entity` (Home Assistant lights and switches) |
| `worker/` | Python analysis worker and auto-sequencer |
| `web/` | SvelteKit web app (installable as a PWA) |
| `ha-integration/` | HACS custom integration |
| `deploy/` | Dockerfiles, Compose, Swarm stack, Nginx, systemd units (server, worker, updates), udev |
| `scripts/` | `update.sh` (pull and rebuild), `e2e.sh` |
| `docs/` | Architecture, devices, latency, file formats, deployment, roadmap, scenes, UX review |

## Tests

```sh
cargo test --workspace                 # Rust: unit, simulator and API tests
(cd worker && python -m unittest discover -s tests)
(cd web && npm test) ; (cd sdk/ts && npm test) ; (cd drivers/lumitunes && npm test)
scripts/e2e.sh                          # worker → Rust render → FSEQ
```

## License

MIT. xLights and xSchedule are GPL-3.0. They are used only as external
programs (e.g. `xLights --headless` as a validation oracle), never linked or
ported. See `docs/licensing.md`.
