import { test } from 'node:test';
import assert from 'node:assert/strict';
import { addClick, slug, toPlacement, uniqueId } from '../src/lib/placement.ts';

test('drawing placements', () => {
  const a = { x: 0, y: 1 }, b = { x: 5, y: 1 }, c = { x: 9, y: 3 };
  assert.deepEqual(toPlacement('point', addClick('point', [a], b)), { geometry: 'point', at: b });
  let line = addClick('line', [], a);
  assert.equal(toPlacement('line', line), null);
  line = addClick('line', line, b);
  assert.deepEqual(toPlacement('line', line), { geometry: 'line', from: a, to: b });
  assert.deepEqual(addClick('line', line, c), [c], 'third click restarts the line');
  assert.equal(toPlacement('polyline', [a, b, c])?.geometry, 'polyline');
});

test('ids', () => {
  assert.equal(slug('Porch sconce (left)'), 'porch-sconce-left');
  assert.equal(uniqueId('roof', ['roof', 'roof-2']), 'roof-3');
});
