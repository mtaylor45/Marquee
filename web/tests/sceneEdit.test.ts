import { test } from 'node:test';
import assert from 'node:assert/strict';
import { blankScene, fromScene, problems, removeColor, setLookType } from '../src/lib/sceneEdit.ts';

const theme: any = {
  id: 't', name: 'T', version: 1, description: '', source: 'builtin', categories: [],
  colors: { red: { name: 'Red', hex: '#aa0000' }, gold: { name: 'Gold', hex: '#d4af37' }, ember: { name: 'Ember', hex: '#ff6a00' } },
  scenes: [],
};
const scene: any = {
  id: 's', key: 't:s', name: 'Fire', category: 'x', mood: ['warm'], description: 'd', choreography: 'c',
  palette: [{ id: 'red', name: 'Red', hex: '#aa0000' }, { id: 'gold', name: 'Gold', hex: '#d4af37' }],
  unlit: [], motion: 0.4, brightness: { default: 0.8 },
  roles: { pathway: [{ id: 'gold', name: 'Gold', hex: '#d4af37' }] },
  looks: { calm: { type: 'color_wash' }, lift: { type: 'wave', params: { wavelength: 0.5 } }, sparkle: { type: 'twinkle', params: { density: 0.2 }, colors: ['ember'] } },
  applications: [], notes: [],
};

test('a built-in scene becomes editable input, keeping non-palette colours', () => {
  const s = fromScene(scene, theme, true);
  assert.equal(s.name, 'Fire (copy)');
  assert.deepEqual(s.colors.map((c) => c.hex), ['#AA0000', '#D4AF37']);
  assert.deepEqual(s.extra_colors, [{ name: 'Ember', hex: '#FF6A00' }]);
  assert.deepEqual(s.looks.sparkle?.colors, ['#FF6A00']);
  assert.deepEqual(s.roles.pathway, ['#D4AF37']);
  assert.deepEqual(s.looks.lift.params, { wavelength: 0.5 });
  assert.deepEqual(problems(s), []);
});

test('problems are explained', () => {
  const s = blankScene();
  assert.deepEqual(problems(s), ['Give the scene a name.']);
  s.name = 'x';
  s.colors = [{ name: 'bad', hex: 'red' }];
  assert.match(problems(s)[0], /Colour 1/);
  s.colors = [{ name: 'Black', hex: '#000000' }];
  s.unlit = ['#000000'];
  assert.deepEqual(problems(s), ['At least one colour must be lit.']);
});

test('changing type drops old settings; removing a colour cleans references', () => {
  const s = fromScene(scene, theme);
  assert.deepEqual(setLookType(s.looks.lift, 'chase').params, {});
  assert.deepEqual(setLookType(s.looks.lift, 'wave').params, { wavelength: 0.5 });
  const r = removeColor(s, 1);
  assert.deepEqual(r.colors.map((c) => c.hex), ['#AA0000']);
  assert.equal(r.roles.pathway, undefined);
});
