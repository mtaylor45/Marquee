// Marquee plugin SDK (TypeScript). See docs/plugin-sdk.md.
// Uses only erasable TypeScript syntax so Node >= 22.18 runs it directly.
import { createInterface } from 'node:readline';

export interface Rgb { r: number; g: number; b: number }

export type Command =
  | { kind: 'frame'; cells: Rgb[] }
  | { kind: 'keyframe'; cells: Rgb[]; transition_ms: number }
  | { kind: 'cue'; level: number; preset: number | null; color: Rgb }
  | { kind: 'blackout' };

export interface Handlers {
  describe(): unknown;
  apply(deviceId: string, address: string, cmd: Command): Promise<void> | void;
  discover?(timeoutMs: number): Promise<unknown> | unknown;
  pair?(device: unknown, params: unknown): Promise<unknown> | unknown;
  capabilities?(device: unknown): Promise<unknown> | unknown;
  open?(device: unknown): Promise<unknown> | unknown;
  close?(device: unknown): Promise<unknown> | unknown;
  snapshot?(device: unknown): Promise<unknown> | unknown;
  restore?(device: unknown, state: unknown): Promise<unknown> | unknown;
  health?(device: unknown): Promise<unknown> | unknown;
  measure?(device: unknown, pattern: unknown): Promise<unknown> | unknown;
}

/** Mean colour (cue colour scaled by level) for whole-light devices. */
export function meanColor(cmd: Command): Rgb {
  if (cmd.kind === 'blackout') return { r: 0, g: 0, b: 0 };
  if (cmd.kind === 'cue') {
    const k = cmd.level / 100;
    return { r: Math.round(cmd.color.r * k), g: Math.round(cmd.color.g * k), b: Math.round(cmd.color.b * k) };
  }
  const n = Math.max(cmd.cells.length, 1);
  const s = cmd.cells.reduce((a, c) => ({ r: a.r + c.r, g: a.g + c.g, b: a.b + c.b }), { r: 0, g: 0, b: 0 });
  return { r: Math.floor(s.r / n), g: Math.floor(s.g / n), b: Math.floor(s.b / n) };
}

/** Level 0..100 for dimmers / preset devices. */
export function levelPct(cmd: Command): number {
  if (cmd.kind === 'cue') return cmd.level;
  const c = meanColor(cmd);
  return Math.round((Math.max(c.r, c.g, c.b) * 100) / 255);
}

type Emit = (msg: unknown) => void;

/** Latest-wins delivery per device so a slow device never queues stale commands. */
export class Applier {
  private pending = new Map<string, { address: string; cmd: Command }>();
  private busy = false;
  private h: Handlers;
  private emit: Emit;
  constructor(h: Handlers, emit: Emit) { this.h = h; this.emit = emit; }

  submit(deviceId: string, address: string, cmd: Command): void {
    this.pending.set(deviceId, { address, cmd });
    if (!this.busy) void this.drain();
  }

  async drain(): Promise<void> {
    this.busy = true;
    while (this.pending.size) {
      const [id, { address, cmd }] = this.pending.entries().next().value as [string, { address: string; cmd: Command }];
      this.pending.delete(id);
      try {
        await this.h.apply(id, address, cmd);
        this.emit({ jsonrpc: '2.0', method: 'event', params: { type: 'sent', device_id: id, at_ms: performance.now() } });
      } catch (e) {
        process.stderr.write(`apply ${id} failed: ${(e as Error).message}\n`);
      }
    }
    this.busy = false;
  }
}

export async function handle(h: Handlers, line: string, applier?: Applier): Promise<unknown | null> {
  let req: { id?: unknown; method?: string; params?: Record<string, any> };
  try { req = JSON.parse(line); } catch (e) {
    return { jsonrpc: '2.0', id: null, error: { code: -32700, message: (e as Error).message } };
  }
  const p = req.params ?? {};
  const dev = p.device;
  const isNotification = req.id === undefined || req.id === null;
  try {
    let result: unknown = null;
    switch (req.method) {
      case 'describe': result = h.describe(); break;
      case 'apply':
        if (applier) applier.submit(p.device_id ?? '', p.address ?? '', p.command);
        else await h.apply(p.device_id ?? '', p.address ?? '', p.command);
        break;
      case 'discover': result = (await h.discover?.(p.timeout_ms ?? 3000)) ?? []; break;
      case 'pair':
        if (!h.pair) throw new Error('pairing not supported');
        result = await h.pair(dev, p.params ?? {}); break;
      case 'capabilities': result = (await h.capabilities?.(dev)) ?? {}; break;
      case 'open': result = (await h.open?.(dev)) ?? {}; break;
      case 'close': result = (await h.close?.(dev)) ?? {}; break;
      case 'snapshot': result = (await h.snapshot?.(dev)) ?? null; break;
      case 'restore': result = (await h.restore?.(dev, p.state)) ?? {}; break;
      case 'health': result = (await h.health?.(dev)) ?? { ok: true }; break;
      case 'measure':
        if (!h.measure) throw new Error('measure not supported');
        result = await h.measure(dev, p.pattern); break;
      default: throw new Error(`method not found: ${req.method}`);
    }
    return isNotification ? null : { jsonrpc: '2.0', id: req.id, result };
  } catch (e) {
    if (isNotification) { process.stderr.write(`${req.method} failed: ${(e as Error).message}\n`); return null; }
    return { jsonrpc: '2.0', id: req.id, error: { code: -32000, message: (e as Error).message } };
  }
}

/** Serve on stdin/stdout until stdin closes. */
export function serve(h: Handlers): void {
  const emit: Emit = (m) => process.stdout.write(JSON.stringify(m) + '\n');
  const applier = new Applier(h, emit);
  const rl = createInterface({ input: process.stdin });
  rl.on('line', async (line) => {
    if (!line.trim()) return;
    const r = await handle(h, line, applier);
    if (r) emit(r);
  });
}
