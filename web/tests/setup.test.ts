import { test } from 'node:test';
import assert from 'node:assert/strict';
import { nextStep, setupSteps, type SetupState } from '../src/lib/setup.ts';

const empty: SetupState = { devices: [], sequences: [], schedules: [], playlists: [], settings: { latitude: 40, longitude: -75 }, music: { configured: false, players: [] } };

test('a new project starts with adding lights', () => {
  const steps = setupSteps(empty);
  assert.ok(steps.every((s) => !s.done));
  assert.equal(nextStep(steps)?.id, 'lights');
});

test('speakers alone do not count as lights', () => {
  const steps = setupSteps({ ...empty, devices: [{ config: { kind: 'audio' } }] });
  assert.equal(steps[0].done, false);
});

test('a schedule only counts when it plays something', () => {
  const base = { ...empty, schedules: [{ enabled: true, playlist: 'p' }] };
  assert.equal(setupSteps({ ...base, playlists: [{ id: 'p', items: [] }] }).find((s) => s.id === 'schedule')!.done, false);
  assert.equal(setupSteps({ ...base, playlists: [{ id: 'p', items: [{ kind: 'sequence', name: 'x' }] }] }).find((s) => s.id === 'schedule')!.done, true);
  assert.equal(setupSteps({ ...base, schedules: [{ enabled: false, playlist: 'p' }], playlists: [{ id: 'p', items: [{}] }] }).find((s) => s.id === 'schedule')!.done, false);
});

test('optional steps come after the required ones', () => {
  const s: SetupState = {
    devices: [{ config: {}, timing: {} }], sequences: ['a'], schedules: [{ enabled: true, playlist: 'p' }],
    playlists: [{ id: 'p', items: [{}] }], settings: { latitude: 51.5, longitude: -0.1 }, music: { configured: false, players: [] },
  };
  assert.equal(nextStep(setupSteps(s))?.id, 'music');
  const all = setupSteps({ ...s, music: { configured: true, players: [{ latency_ms: 120 }] } });
  assert.equal(nextStep(all), null);
});
