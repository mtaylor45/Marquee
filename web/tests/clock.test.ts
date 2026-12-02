import { test } from 'node:test';
import assert from 'node:assert/strict';
import { detectEdge, estimate, sample } from '../src/lib/clock.ts';

test('clock offset prefers low-RTT samples', () => {
  const s = [sample(0, 1005, 10), sample(100, 1106, 112), sample(200, 1400, 600), sample(300, 1305, 310)];
  const e = estimate(s)!;
  assert.ok(Math.abs(e.offset - 1000) <= 1, String(e.offset));
});

test('edge detection', () => {
  assert.equal(detectEdge([10, 11, 10, 12, 11, 80, 90]), 5);
  assert.equal(detectEdge([10, 11, 10, 12]), -1);
});
