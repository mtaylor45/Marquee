# Marquee Plugin SDK v0

Out-of-process drivers are executables that speak **JSON-RPC 2.0, one JSON
object per line, over stdin/stdout** (logs go to stderr). Marquee spawns one
process per plugin type and routes every device whose `driver` is
`plugin:<name>` to it.

Use a plugin when a driver is slow (T3/T4), needs a vendor library, or is
easier to write in Python/TypeScript. Anything faster than T2 belongs in the
Rust core (`core/crates/marquee-drivers`) or uses the binary frame channel
(phase 2: localhost UDP, same `apply` payload as CBOR).

## Methods

| Method | Kind | Params | Result |
|---|---|---|---|
| `describe` | request | – | `{name, version, transports[], config_schema}` |
| `discover` | request | `{timeout_ms}` | `[{id, address, model, name, capabilities[]}]` |
| `pair` | request | `{device, params}` | `{config}` merged into `device.config` (tokens, certs) |
| `capabilities` | request | `{device}` | `{capabilities[], tier, timing}` default profile |
| `open` | request | `{device}` | `{}` — start a session, snapshot prior state |
| `close` | request | `{device}` | `{}` — end session, restore prior state |
| `apply` | **notification** | `{device_id, address, command, deadline_ms?}` | none — must not block |
| `snapshot` | request | `{device}` | opaque state |
| `restore` | request | `{device, state}` | `{}` |
| `health` | request | `{device?}` | `{ok, rtt_ms?, drops?}` |
| `measure` | request | `{device, pattern}` | `{sent_at_ms}` (calibration hook) |

`apply` is a notification so a slow plugin can never stall the output
scheduler. Plugins should coalesce: if a newer `apply` for the same device
arrives before the previous one was delivered, drop the older one
(latest-wins), and report actual send times via an `event` notification:

```json
{"jsonrpc":"2.0","method":"event","params":{"type":"sent","device_id":"porch","at_ms":1234.5}}
```

## Commands (`command`)

```json
{"kind":"frame","cells":[{"r":255,"g":0,"b":0}]}
{"kind":"keyframe","cells":[{"r":255,"g":0,"b":0}],"transition_ms":800}
{"kind":"cue","level":60,"preset":3,"color":{"r":255,"g":160,"b":40}}
{"kind":"blackout"}
```

## SDKs

* Rust — `sdk/rust` (`marquee-plugin-sdk`): implement `Plugin`, call `serve`.
* Python — `sdk/python` (`marquee_sdk`): subclass `Plugin`, call `serve()`.
* TypeScript — `sdk/ts` (`@marquee/plugin-sdk`): pass handlers to `serve()`.

Reference plugins: `drivers/lumitunes` (TS), `drivers/leap` (Python),
`drivers/ha-entity` (Python).

## Plugin-specific methods

The Python SDK routes any other method `foo` to `rpc_foo(params)` on the
plugin, e.g. the Caséta plugin's `list_devices`. For plugs, relays and
switches, `marquee_sdk.OnOffGate` turns levels into on/off, with hysteresis
and a minimum time between switches.

Connection parameters (tokens, URLs, certificates) arrive in
`device.config` on `open`; they are never stored in `devices.json`.
