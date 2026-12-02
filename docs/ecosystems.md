# Ecosystems, the device catalog and adding devices

Marquee has no product-specific code paths. A device is added in four steps,
each driven by data:

1. **Ecosystem**: the app or hub the light lives in today (Govee, Philips
   Hue, LIFX, WLED, pixel controllers, Lutron Caséta, Home Assistant,
   LiteTunes via lumitunes). Defined in `catalog/ecosystems.json`.
2. **Connect**: credentials or pairing, if the ecosystem needs them. These are
   stored in `<project>/connections.json` (mode 0600). They are merged into
   each device's config only at runtime, so `devices.json` never holds secrets.
3. **Device and model**: discovery lists what the ecosystem offers and
   suggests a catalog model for each item. You can also add a device by hand.
   Models live in `catalog/models/*.json` and in `<project>/catalog/models/`.
4. **Placement**: a point, a straight run or a run with corners, drawn on the
   front view of the house. Marquee spreads the device's render points along
   the shape.

For models that may or may not support a mode (Govee per-segment streaming,
`razer`), a fifth step sends a red/green/blue test so you can confirm what
works.

The same flow is available as an API (`/api/catalog`,
`/api/ecosystems/:id/{connect,discover,resolve}`, `/api/devices/add`,
`PATCH`/`DELETE /api/devices/:id`, `/api/devices/:id/probe`) and as a CLI
(`marquee setup catalog|connect|discover|resolve|apply`).

## Setup plans

A plan (`examples/plans/front-yard.json`) lists devices (catalog model,
placement, optional `"address": "discover"`) and groups. Apply it with
`marquee setup apply plan.json`. Then run `marquee setup resolve govee` (or the
matching button on the Devices page) to fill in the addresses of lights found
on the network, matched by model in plan order.

## Ecosystem notes

| Ecosystem | Connect | Discovery | How it's driven |
|---|---|---|---|
| Govee | Turn on *LAN Control* per light in the Govee Home app | Multicast scan, matched by SKU | In-process UDP: `razer` (per segment, T1), `ptreal` (per segment, paced, T2) or `colorwc` (whole light, T2) |
| Philips Hue | Bridge IP + link button | Entertainment areas | DTLS streaming, T1 |
| LIFX | — | Broadcast | LAN protocol |
| WLED / pixel controllers | — | Manual | DDP / realtime / sACN, T0 |
| Lutron Caséta | Bridge IP + the button on the back (plugin pairs via `pylutron-caseta`) | Bridge device list | `plugin:leap`, T4. Plugs and switches are on/off with hysteresis and at least 2 s between switches |
| Home Assistant | URL + long-lived token | `light.*` and `switch.*` entities, matched by colour mode | `plugin:ha-entity`, T3 lights / T4 switches. Use ZHA or Z2M group entities for Zigbee |
| LiteTunes (lumitunes) | lumitunes URL (+ token) | Light, six outlets, speaker | `plugin:lumitunes`. Light = 10 built-in effects; outlets = on/off with a 2 s minimum |

## Google Home, Alexa, Apple Home, Matter (planned)

These are listed in the catalog as *planned*, and the wizard shows them as
"Coming later". The realistic route to all of them is **Matter multi-admin**:

* Matter devices can belong to several controllers at once. You share a
  device from Apple Home, Google Home or Alexa ("Turn on pairing mode" /
  "Linked Matter apps & services") and get a pairing code. Marquee would act
  as its own Matter controller and join the device with that code.
* Plan: a `plugin:matter` built on the open-source Matter controller stack
  (e.g. python-matter-server / CHIP SDK). It would cover commissioning with a
  pairing code, listing endpoints (on/off, level, colour), and control through
  the OnOff, LevelControl and ColorControl clusters with native transition
  times. Expect T3 timing (Thread and Wi-Fi Matter lights aren't built for
  streaming).
* **Google Home** offers no supported local API for another app to control
  its non-Matter devices. Only Matter devices shared from Google Home are in
  reach.
* **Alexa's** smart-home APIs let Alexa control other systems, not the
  reverse. Only Matter devices shared from Alexa are in reach.
* **Apple Home**: Matter accessories through multi-admin. HomeKit-only
  accessories would need a HomeKit controller (HAP), and HomeKit lets an
  accessory pair with only one controller, so it would have to be removed
  from Apple Home first. That is a poor trade, so it's lower priority.

Until `plugin:matter` exists, Matter devices work today through Home
Assistant's Matter integration and the Home Assistant ecosystem. This is the
fallback for the Govee H8066 spotlight if it doesn't answer Govee LAN
discovery: it is Matter-certified, and no LAN-control listing was found for it.

## Adding your own models

Write `<project>/catalog/models/<anything>.json` (same fields as the bundled
files; see `catalog/README.md`), or `POST /api/catalog/models`. A model with
the same `id` as a bundled one replaces it.
