import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { apply, configure, decide, relayDecision } from '../index.ts';

const cue = (level: number, preset: number | null = null) => ({ kind: 'cue' as const, level, preset, color: { r: 255, g: 255, b: 255 } });

test('cue → preset mapping and relay hysteresis', () => {
  assert.deepEqual(decide(cue(100, 7)), { on: true, effect: 7 });
  assert.deepEqual(decide(cue(0)), { on: false, effect: null });
  assert.equal(decide({ kind: 'frame', cells: [{ r: 128, g: 0, b: 0 }] }).effect, 5);
  assert.equal(relayDecision(undefined, cue(80)), true);
  assert.equal(relayDecision(true, cue(20)), null, 'stays on inside the band');
  assert.equal(relayDecision(true, cue(5)), false);
});

async function fakeLumitunes() {
  const calls: string[] = [];
  const srv = createServer((req, res) => {
    let b = '';
    req.on('data', (c) => (b += c));
    req.on('end', () => { calls.push(`${req.url} ${b} ${req.headers.authorization ?? ''}`.trim()); res.end('{}'); });
  });
  await new Promise<void>((r) => srv.listen(0, '127.0.0.1', () => r()));
  const { port } = srv.address() as { port: number };
  return { calls, srv, base: `http://127.0.0.1:${port}` };
}

test('light: power and effect, skipping no-ops', async () => {
  const { calls, srv, base } = await fakeLumitunes();
  await apply('lt', base, cue(80, 3));
  await apply('lt', base, cue(80, 3));
  await apply('lt', base, { kind: 'blackout' });
  srv.close();
  assert.deepEqual(calls, ['/api/light/power {"on":true}', '/api/light/effect {"n":3}', '/api/light/power {"on":false}']);
});

test('outlet: uses the connection URL and token from config', async () => {
  const { calls, srv, base } = await fakeLumitunes();
  configure('outlet-4', { channel: 'relay:4', url: base, token: 'tk' });
  await apply('outlet-4', '', cue(90));
  await apply('outlet-4', '', { kind: 'blackout' });
  srv.close();
  assert.deepEqual(calls, ['/api/relays/4 {"on":true} Bearer tk', '/api/relays/4 {"on":false} Bearer tk']);
});
