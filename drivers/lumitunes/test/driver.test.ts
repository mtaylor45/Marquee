import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { apply, decide } from '../index.ts';

test('cue → preset mapping', () => {
  assert.deepEqual(decide({ kind: 'cue', level: 100, preset: 7, color: { r: 0, g: 0, b: 0 } }), { on: true, effect: 7 });
  assert.deepEqual(decide({ kind: 'cue', level: 0, preset: null, color: { r: 0, g: 0, b: 0 } }), { on: false, effect: null });
  assert.equal(decide({ kind: 'frame', cells: [{ r: 128, g: 0, b: 0 }] }).effect, 5);
});

test('posts power and effect to the lumitunes API, skipping no-ops', async () => {
  const calls: string[] = [];
  const srv = createServer((req, res) => {
    let b = '';
    req.on('data', (c) => (b += c));
    req.on('end', () => { calls.push(`${req.url} ${b}`); res.end('{}'); });
  });
  await new Promise<void>((r) => srv.listen(0, '127.0.0.1', () => r()));
  const { port } = srv.address() as { port: number };
  const base = `http://127.0.0.1:${port}`;
  await apply('lt', base, { kind: 'cue', level: 80, preset: 3, color: { r: 1, g: 1, b: 1 } });
  await apply('lt', base, { kind: 'cue', level: 80, preset: 3, color: { r: 1, g: 1, b: 1 } });
  await apply('lt', base, { kind: 'blackout' });
  srv.close();
  assert.deepEqual(calls, ['/api/light/power {"on":true}', '/api/light/effect {"n":3}', '/api/light/power {"on":false}']);
});
