#!/usr/bin/env node
// Marquee driver: Sylvania LiteTunes through the lumitunes server (phase 1:
// wrap its REST API; later the UDP protocol module can be ported in).
//
// Device address = lumitunes base URL, e.g. http://lumitunes:8080
// device.config.token = optional bearer token
// device.config.relay_map = { "<marquee cell>": <relay 1..6> } (optional)
//
// LiteTunes has no state query (write-only, optimistic state) and its rate
// is unmeasured, so this plugin coalesces and enforces >= 500 ms spacing.
import { serve, levelPct, type Command } from '../../sdk/ts/src/index.ts';

const MIN_SPACING_MS = 500;
const tokens = new Map<string, string>();
const lastSent = new Map<string, number>();
const state = new Map<string, { on: boolean; effect: number }>();

export function decide(cmd: Command, presets = 10): { on: boolean; effect: number | null } {
  if (cmd.kind === 'blackout') return { on: false, effect: null };
  if (cmd.kind === 'cue') {
    if (cmd.level === 0 || cmd.preset === 0) return { on: false, effect: null };
    return { on: true, effect: cmd.preset ?? Math.max(1, Math.ceil((cmd.level / 100) * presets)) };
  }
  const lvl = levelPct(cmd);
  if (lvl < 5) return { on: false, effect: null };
  return { on: true, effect: Math.max(1, Math.ceil((lvl / 100) * presets)) };
}

async function post(base: string, path: string, body: unknown, token?: string): Promise<void> {
  const res = await fetch(new URL(path, base), {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(3000),
  });
  if (!res.ok) throw new Error(`${path}: HTTP ${res.status}`);
}

export async function apply(deviceId: string, address: string, cmd: Command): Promise<void> {
  const wait = (lastSent.get(deviceId) ?? 0) + MIN_SPACING_MS - Date.now();
  if (wait > 0) await new Promise((r) => setTimeout(r, wait));
  const want = decide(cmd);
  const prev = state.get(deviceId) ?? { on: false, effect: 0 };
  const token = tokens.get(deviceId);
  if (want.on !== prev.on) await post(address, '/api/light/power', { on: want.on }, token);
  if (want.on && want.effect !== null && want.effect !== prev.effect) await post(address, '/api/light/effect', { n: want.effect }, token);
  state.set(deviceId, { on: want.on, effect: want.effect ?? prev.effect });
  lastSent.set(deviceId, Date.now());
}

if (import.meta.url === `file://${process.argv[1]}`) {
  serve({
    describe: () => ({ name: 'lumitunes', version: '0.1.0', transports: ['http'], tier: 'T4' }),
    apply,
    capabilities: () => ({
      capabilities: [{ kind: 'onoff' }, { kind: 'presets', n: 10 }, { kind: 'relay', n: 6 }, { kind: 'audio_sink', protocol: 'dlna' }],
      tier: 'T4',
      timing: { transport_latency_ms: 300, device_response_ms: 0, jitter_ms_p95: 150, max_rate_hz: 0.5, max_inflight: 1, coalesce: true },
    }),
    open: (d: any) => {
      if (d?.config?.token) tokens.set(d.id, d.config.token);
      return {};
    },
    close: async (d: any) => {
      await post(d.address, '/api/light/power', { on: false }, tokens.get(d.id)).catch(() => {});
      state.delete(d.id);
      return {};
    },
    health: async (d: any) => {
      const t0 = performance.now();
      const r = await fetch(new URL('/api/state', d.address), { signal: AbortSignal.timeout(2000) }).catch(() => null);
      return { ok: !!r?.ok, rtt_ms: performance.now() - t0 };
    },
  });
}
