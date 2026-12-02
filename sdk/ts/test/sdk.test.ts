import { test } from 'node:test';
import assert from 'node:assert/strict';
import { handle, levelPct, meanColor, type Command } from '../src/index.ts';

test('describe, apply notification and errors', async () => {
  const got: Command[] = [];
  const h = { describe: () => ({ name: 't' }), apply: (_: string, __: string, c: Command) => { got.push(c); } };
  assert.deepEqual(await handle(h, '{"jsonrpc":"2.0","id":1,"method":"describe"}'), { jsonrpc: '2.0', id: 1, result: { name: 't' } });
  assert.equal(await handle(h, '{"jsonrpc":"2.0","method":"apply","params":{"device_id":"x","command":{"kind":"blackout"}}}'), null);
  assert.equal(got[0].kind, 'blackout');
  const err = await handle(h, '{"jsonrpc":"2.0","id":2,"method":"pair"}') as { error: { message: string } };
  assert.match(err.error.message, /not supported/);
});

test('colour helpers', () => {
  assert.deepEqual(meanColor({ kind: 'cue', level: 50, preset: 1, color: { r: 200, g: 100, b: 0 } }), { r: 100, g: 50, b: 0 });
  assert.equal(levelPct({ kind: 'frame', cells: [{ r: 255, g: 0, b: 0 }] }), 100);
});
