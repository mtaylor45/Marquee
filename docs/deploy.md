# Deployment

* `marquee-core` — `network_mode: host`, pinned to the node with an 802.1Q
  sub-interface on the IoT VLAN. Required for Govee multicast discovery
  (239.255.255.250:4001, replies on :4002), sACN multicast, mDNS, SSDP, LIFX
  broadcast and WLED audio sync (239.0.0.1:11988). Run it with
  `docker compose`, not as a Swarm service, if it needs USB DMX.
* `marquee-worker` — any node, bridge network, shares the project volume
  (NFS from the QNAP works). `WORKER_EXTRAS=full` for Demucs/Whisper.
  The worker writes a heartbeat (`analysis/queue/worker.alive`) every few
  seconds; the Sequences page shows the generation queue and warns when the
  heartbeat stops. Jobs are listed at `GET /api/analyze` and can be cancelled
  or cleared with `DELETE /api/analyze/:job`.
* TLS via Nginx (`deploy/nginx.conf.example`): the PWA service worker and
  the camera wizard require HTTPS; WebSocket upgrade must be enabled.
* Set `MARQUEE_TOKEN`; Home Assistant and MCP clients use it as a bearer token.

## UniFi

* Enable IGMP snooping / mDNS reflector for the IoT VLAN as appropriate.
* Allow IoT → core: UDP 4002 (Govee replies), UDP 56700 (LIFX), UDP 2100
  (Hue DTLS), TCP 443 to the Hue bridge, TCP 8081 to Caséta.
* Allow core → Music Assistant :8095.

## Plugins

The bundled plugins (`leap`, `ha-entity`, `lumitunes`) start automatically
from `$MARQUEE_DRIVERS` (`/opt/marquee/drivers` in the image). The image
includes `pylutron-caseta` and Node 22 for them. To override a command line,
set it in `settings.json`:

```json
"plugins": {
  "lumitunes": {"command": "node", "args": ["/opt/marquee/drivers/lumitunes/index.ts"]},
  "leap": {"command": "python3", "args": ["/opt/marquee/drivers/leap/marquee_leap.py"]},
  "ha-entity": {"command": "python3", "args": ["/opt/marquee/drivers/ha-entity/marquee_ha_entity.py"]}
}
```
