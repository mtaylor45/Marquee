import { test } from 'node:test';
import assert from 'node:assert/strict';
import { applyDrag, nextId, snap, type Effect } from '../src/lib/timeline.ts';

const e: Effect = { id: 'a', type: 'on', target: 'roof', start_ms: 1000, end_ms: 2000, params: {}, palette: { colors: [] } };

test('snap', () => {
  assert.equal(snap(1040, [500, 1000, 1500], 60), 1000);
  assert.equal(snap(1100, [500, 1000, 1500], 60), 1100);
});

test('drag keeps bounds and length', () => {
  assert.deepEqual([applyDrag(e, 'move', -5000, 10000, [], 0).start_ms, applyDrag(e, 'move', -5000, 10000, [], 0).end_ms], [0, 1000]);
  assert.equal(applyDrag(e, 'end', -2000, 10000, [], 0).end_ms, 1050);
  assert.equal(applyDrag(e, 'start', 480, 10000, [1500], 50).start_ms, 1500);
  assert.equal(nextId(['u1', 'u2']), 'u3');
});
