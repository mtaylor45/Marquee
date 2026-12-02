import { test } from 'node:test';
import assert from 'node:assert/strict';
import { autoThreshold, clickDelays, detectClicks } from '../src/lib/clicks.ts';

test('detects clicks and measures their delay', () => {
  const sr = 8000;
  const x = new Float32Array(sr * 4);
  for (let i = 0; i < x.length; i++) x[i] = (Math.sin(i) * 0.01);
  // Clicks scheduled at 1000, 2000, 3000 ms, heard 120 ms late.
  for (const t of [1120, 2120, 3120]) {
    const s = Math.round((t / 1000) * sr);
    for (let j = 0; j < 40; j++) x[s + j] = 0.8 * Math.exp(-j / 8) * (j % 2 ? -1 : 1);
  }
  const heard = detectClicks(x, sr, 0, autoThreshold(x));
  assert.equal(heard.length, 3);
  const d = clickDelays(heard, 1000, 1000, 3);
  assert.deepEqual(d.map(Math.round), [120, 120, 120]);
});

test('long speaker delays (AirPlay-like) are not aliased', () => {
  // Clicks every 3 s from 2 s; heard 2.1 s late.
  assert.deepEqual(clickDelays([4100, 7100, 10100], 2000, 3000, 6), [2100, 2100, 2100]);
  assert.deepEqual(clickDelays([500, 1950, 99000], 2000, 3000, 6), [-50], 'only plausible clicks count');
});
