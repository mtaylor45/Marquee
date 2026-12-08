import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ago, describeJob } from '../src/lib/jobs.ts';

test('ago rounds to a readable unit', () => {
  assert.equal(ago(4.4), '4 s');
  assert.equal(ago(125), '2 min');
  assert.equal(ago(7300), '2 h');
  assert.equal(ago(-3), '0 s');
});

test('describeJob covers every state', () => {
  assert.equal(describeJob({ job: 'a', sequence: 'A', state: 'queued', created_at: 100 }, 130), 'waiting 30 s');
  assert.equal(describeJob({ job: 'a', sequence: 'A', state: 'running', started_at: 100 }, 220), 'running for 2 min');
  assert.equal(describeJob({ job: 'a', sequence: 'A', state: 'done', started_at: 100, finished_at: 160 }, 220), 'Finished 1 min ago, took 1 min');
  assert.equal(describeJob({ job: 'a', sequence: 'A', state: 'error' }, 220), 'Finished');
});
