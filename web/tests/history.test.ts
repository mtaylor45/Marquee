import { test } from 'node:test';
import assert from 'node:assert/strict';
import { History } from '../src/lib/history.ts';

test('undo and redo walk the snapshots', () => {
  const h = new History();
  h.reset('a');
  h.push('b');
  h.push('b');
  h.push('c');
  assert.equal(h.undo(), 'b');
  assert.equal(h.undo(), 'a');
  assert.equal(h.undo(), null);
  assert.equal(h.redo(), 'b');
  // Pushing the state we are on is a no-op (as after an undo re-renders).
  h.push('b');
  assert.equal(h.canRedo, true);
  // A new edit drops the redo branch.
  h.push('x');
  assert.equal(h.canRedo, false);
  assert.equal(h.undo(), 'b');
});

test('history is capped', () => {
  const h = new History(3);
  for (const s of ['1', '2', '3', '4']) h.push(s);
  assert.equal(h.undo(), '3');
  assert.equal(h.undo(), '2');
  assert.equal(h.undo(), null);
});
