#!/usr/bin/env node
// Marquee driver: Sylvania LiteTunes through the lumitunes server.
//
// One Marquee device per channel (device.config.channel):
//   "light"     — the LiteTunes light: on/off + its 10 built-in effects
//   "relay:<n>" — one of the six outlets: on/off with hysteresis and at
//                 least 2 s between switches (spares the relay)
//   "speaker"   — show audio; nothing to do per frame
// The lumitunes URL and token come from the LiteTunes connection, merged
// into device.config at runtime (address may be empty).
//
// LiteTunes reports no state, so state here is optimistic.
import { serve, levelPct, type Command } from '../../sdk/ts/src/index.ts';

const MIN_SPACING_MS = 500;
const RELAY_MIN_TOGGLE_MS = 2000;
const ON_AT = 30;
const OFF_AT = 15;

type Cfg = { channel?: string; url?: string; token?: string };
const devices = new Map<string, Cfg>();
const lastSent = new Map<string, number>();
const lightState = new Map<string, { on: boolean; effect: number }>();
const relayState = new Map<string, { on: boolean; at: number }>();

export function configure(id: string, cfg: Cfg): void { devices.set(id, cfg); }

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

/** On/off with hysteresis; returns the new state or null for "no change". */
export function relayDecision(prev: boolean | undefined, cmd: Command): boolean | null {
  const lvl = cmd.kind === 'blackout' ? 0 : levelPct(cmd);
  const want = prev ? lvl >= OFF_AT : lvl >= ON_AT;
  return want === prev ? null : want;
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

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function apply(deviceId: string, address: string, cmd: Command): Promise<void> {
  const cfg = devices.get(deviceId) ?? {};
  const base = address || cfg.url;
  if (!base) throw new Error(`${deviceId}: no lumitunes address; connect LiteTunes first`);
  const channel = cfg.channel ?? 'light';
  if (channel === 'speaker') return;

  if (channel.startsWith('relay:')) {
    const n = Number(channel.slice(6));
    if (!(n >= 1 && n <= 6)) throw new Error(`${deviceId}: bad outlet ${channel}`);
    const prev = relayState.get(deviceId);
    const on = relayDecision(prev?.on, cmd);
    if (on === null) return;
    if (prev && cmd.kind !== 'blackout') {
      const wait = prev.at + RELAY_MIN_TOGGLE_MS - Date.now();
      if (wait > 0) await sleep(wait);
    }
    await post(base, `/api/relays/${n}`, { on }, cfg.token);
    relayState.set(deviceId, { on, at: Date.now() });
    return;
  }

  const wait = (lastSent.get(deviceId) ?? 0) + MIN_SPACING_MS - Date.now();
  if (wait > 0) await sleep(wait);
  const want = decide(cmd);
  const prev = lightState.get(deviceId) ?? { on: false, effect: 0 };
  if (want.on !== prev.on) await post(base, '/api/light/power', { on: want.on }, cfg.token);
  if (want.on && want.effect !== null && want.effect !== prev.effect) await post(base, '/api/light/effect', { n: want.effect }, cfg.token);
  lightState.set(deviceId, { on: want.on, effect: want.effect ?? prev.effect });
  lastSent.set(deviceId, Date.now());
}

if (import.meta.url === `file://${process.argv[1]}`) {
  serve({
    describe: () => ({ name: 'lumitunes', version: '0.2.0', transports: ['http'], tier: 'T4' }),
    apply,
    open: (d: any) => { configure(d.id, d.config ?? {}); return {}; },
    close: async (d: any) => {
      const cfg: Cfg = d.config ?? {};
      const base = d.address || cfg.url;
      const ch = cfg.channel ?? 'light';
      if (base && ch === 'light') await post(base, '/api/light/power', { on: false }, cfg.token).catch(() => {});
      if (base && ch.startsWith('relay:')) await post(base, `/api/relays/${ch.slice(6)}`, { on: false }, cfg.token).catch(() => {});
      lightState.delete(d.id);
      relayState.delete(d.id);
      return {};
    },
    health: async (d: any) => {
      const base = d?.address || d?.config?.url;
      const t0 = performance.now();
      const r = base ? await fetch(new URL('/api/state', base), { signal: AbortSignal.timeout(2000) }).catch(() => null) : null;
      return { ok: !!r?.ok, rtt_ms: performance.now() - t0 };
    },
  });
}
