import { test } from 'node:test';
import assert from 'node:assert/strict';
import { describeSummary, findScene, groupScenes, motionLabel, sectionList, type Scene, type Theme } from '../src/lib/scenes.ts';

const c = (name: string, hex: string) => ({ id: name.toLowerCase(), name, hex, rgb: { r: 0, g: 0, b: 0 } });
const scene = (id: string, name: string, category: string, mood: string[], colors: string[]): Scene => ({
  id, key: `t:${id}`, name, category, mood, description: '', choreography: '', palette: colors.map((n) => c(n, '#000000')),
  unlit: [], motion: 0.5, brightness: { default: 0.8 }, roles: {}, applications: [], notes: [],
});
const theme: Theme = {
  id: 't', name: 'T', version: 1, description: '', source: 'builtin',
  categories: [{ id: 'scenes', name: 'Scenes' }, { id: 'houses', name: 'Houses' }],
  scenes: [
    scene('great-hall', 'Christmas in the Great Hall', 'scenes', ['Festive'], ['Cranberry', 'Evergreen']),
    scene('hedwigs-flight', "Hedwig's Flight", 'scenes', ['Celestial'], ['Midnight', 'Moonlight']),
    scene('house-ravenclaw', 'Ravenclaw', 'houses', ['Wise'], ['Sapphire', 'Bronze']),
  ],
};

test('scenes are grouped by category in catalog order', () => {
  const g = groupScenes(theme, '');
  assert.deepEqual(g.map((x) => [x.name, x.scenes.map((s) => s.id)]), [
    ['Scenes', ['great-hall', 'hedwigs-flight']],
    ['Houses', ['house-ravenclaw']],
  ]);
});

test('search matches names, moods and colour names, ignoring apostrophes and case', () => {
  assert.deepEqual(groupScenes(theme, 'hedwigs').flatMap((g) => g.scenes.map((s) => s.id)), ['hedwigs-flight']);
  assert.deepEqual(groupScenes(theme, 'FESTIVE').flatMap((g) => g.scenes.map((s) => s.id)), ['great-hall']);
  assert.deepEqual(groupScenes(theme, 'bronze').map((g) => g.name), ['Houses']);
  assert.deepEqual(groupScenes(theme, 'tinsel'), []);
  assert.deepEqual(groupScenes(undefined, ''), []);
});

test('findScene by namespaced key', () => {
  assert.equal(findScene([theme], 't:house-ravenclaw')?.scene.name, 'Ravenclaw');
  assert.equal(findScene([theme], 't:nope'), null);
  assert.equal(findScene([theme], 'x:great-hall'), null);
});

test('motion is described in words, not as a rate', () => {
  assert.equal(motionLabel(0.1), 'Nearly still');
  assert.equal(motionLabel(0.9), 'Lively');
});

test('confirmation summary', () => {
  assert.equal(
    describeSummary({ recolored: 0, restyled: 0, removed: 4, clipped: 1, added: 12, kept_locked: 1, skipped: [] }),
    'This will replace 4 effects, shorten 1 effect at the edges, add 12 scene effects. 1 locked (hand-edited) effect will be kept as it is.',
  );
  assert.equal(describeSummary({ recolored: 0, restyled: 0, removed: 0, clipped: 0, added: 0, kept_locked: 0, skipped: [] }), 'Nothing in this scope would change.');
});

test('section list mirrors the server ordering', () => {
  const seq = { duration_ms: 30000, timing_tracks: [{ kind: 'sections', marks: [
    { start_ms: 10000, label: 'chorus' }, { start_ms: 0, label: 'intro' }, { start_ms: 20000, end_ms: 20000, label: 'empty' }, { start_ms: 25000, label: 'outro' },
  ] }] };
  assert.deepEqual(sectionList(seq).map((s) => [s.index, s.label, s.start_ms, s.end_ms]), [
    [0, 'intro', 0, 10000], [1, 'chorus', 10000, 20000], [2, 'outro', 25000, 30000],
  ]);
  assert.deepEqual(sectionList({ duration_ms: 1, timing_tracks: [] }), []);
});
