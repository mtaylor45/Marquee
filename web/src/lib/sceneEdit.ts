// The scene editor's form model (unit-tested). The server turns this into
// collection colours and validates it again (`/api/themes/:id/scenes`).
import type { Scene, Theme } from './scenes.ts';

export type NamedColor = { name: string; hex: string };
export type LookInput = { type: string; params: Record<string, unknown>; colors: string[] };
export type SceneInput = {
  name: string; mood: string[]; description: string; choreography: string;
  colors: NamedColor[]; extra_colors: NamedColor[]; unlit: string[];
  motion: number; brightness: Record<string, number>; roles: Record<string, string[]>;
  looks: { calm: LookInput; lift: LookInput; sparkle: LookInput | null };
  notes: string[];
};

/** Effects a scene may use (never anything that flashes). */
export const SCENE_EFFECTS: { id: string; name: string }[] = [
  { id: 'color_wash', name: 'Colour wash' },
  { id: 'wave', name: 'Wave' },
  { id: 'chase', name: 'Chase' },
  { id: 'bars', name: 'Bars' },
  { id: 'pulse', name: 'Pulse' },
  { id: 'meteor', name: 'Meteor' },
  { id: 'twinkle', name: 'Twinkle' },
  { id: 'fade', name: 'Fade' },
  { id: 'on', name: 'Steady' },
];

export const BRIGHTNESS_KEYS: { id: string; name: string }[] = [
  { id: 'default', name: 'Lights without a role' },
  { id: 'roofline', name: 'Roofline' },
  { id: 'architectural_uplighting', name: 'Uplighting' },
  { id: 'pathway', name: 'Pathway' },
  { id: 'entrance_lantern', name: 'Entrance lanterns' },
  { id: 'seasonal_decoration', name: 'Decorations' },
];

const HEX = /^#[0-9a-f]{6}$/i;

export function blankScene(): SceneInput {
  return {
    name: '', mood: [], description: '', choreography: '',
    colors: [{ name: 'Warm white', hex: '#FFD9A0' }, { name: 'Deep red', hex: '#8B1A1A' }],
    extra_colors: [], unlit: [], motion: 0.4,
    brightness: { default: 0.8, pathway: 0.45, entrance_lantern: 0.55 },
    roles: {},
    looks: { calm: { type: 'color_wash', params: {}, colors: [] }, lift: { type: 'wave', params: {}, colors: [] }, sparkle: { type: 'twinkle', params: { density: 0.1 }, colors: [] } },
    notes: [],
  };
}

/** Editor input from a scene as `/api/themes` serves it. Colours used by
 * looks or roles but not the palette come along as `extra_colors`. */
export function fromScene(scene: Scene, theme: Theme, copyName = false): SceneInput {
  const all = theme.colors ?? {};
  const hexOf = (id: string) => (all[id]?.hex ?? scene.palette.find((c) => c.id === id)?.hex ?? '').toUpperCase();
  const colors = scene.palette.map((c) => ({ name: c.name, hex: c.hex.toUpperCase() }));
  const inPalette = new Set(colors.map((c) => c.hex));
  const extra: NamedColor[] = [];
  const need = (id: string) => {
    const hex = hexOf(id);
    if (hex && !inPalette.has(hex) && !extra.some((e) => e.hex === hex)) extra.push({ name: all[id]?.name ?? hex, hex });
    return hex;
  };
  const look = (l: any): LookInput => ({ type: l.type, params: { ...(l.params ?? {}) }, colors: (l.colors ?? []).map(need).filter(Boolean) });
  const roles: Record<string, string[]> = {};
  for (const [r, cs] of Object.entries(scene.roles ?? {})) roles[r] = cs.map((c) => need(c.id));
  return {
    name: copyName ? `${scene.name} (copy)` : scene.name,
    mood: [...scene.mood],
    description: scene.description,
    choreography: scene.choreography,
    colors,
    extra_colors: extra,
    unlit: scene.unlit.map(hexOf).filter(Boolean),
    motion: scene.motion,
    brightness: { ...scene.brightness },
    roles,
    looks: {
      calm: look(scene.looks!.calm),
      lift: look(scene.looks!.lift),
      sparkle: scene.looks!.sparkle ? look(scene.looks!.sparkle) : null,
    },
    notes: [...(scene.notes ?? [])],
  };
}

/** Problems to fix before saving (the server checks again). */
export function problems(s: SceneInput): string[] {
  const out: string[] = [];
  if (!s.name.trim()) out.push('Give the scene a name.');
  if (!s.colors.length) out.push('Add at least one colour.');
  s.colors.forEach((c, i) => { if (!HEX.test(c.hex)) out.push(`Colour ${i + 1} is not a colour like #1A2B3C.`); });
  if (s.colors.length && s.colors.every((c) => s.unlit.includes(c.hex.toUpperCase()))) out.push('At least one colour must be lit.');
  return out;
}

/** Changing an effect type drops settings that belonged to the old one. */
export function setLookType(l: LookInput, type: string): LookInput {
  return l.type === type ? l : { type, params: type === 'twinkle' ? { density: 0.1 } : {}, colors: l.colors };
}

/** Removing a colour also removes it from dark, role and look choices. */
export function removeColor(s: SceneInput, index: number): SceneInput {
  const hex = s.colors[index]?.hex.toUpperCase();
  const still = (h: string) => h.toUpperCase() !== hex || s.colors.some((c, i) => i !== index && c.hex.toUpperCase() === hex);
  const roles: Record<string, string[]> = {};
  for (const [r, hs] of Object.entries(s.roles)) {
    const kept = hs.filter(still);
    if (kept.length) roles[r] = kept;
  }
  const look = (l: LookInput) => ({ ...l, colors: l.colors.filter(still) });
  return {
    ...s,
    colors: s.colors.filter((_, i) => i !== index),
    unlit: s.unlit.filter(still),
    roles,
    looks: { calm: look(s.looks.calm), lift: look(s.looks.lift), sparkle: s.looks.sparkle ? look(s.looks.sparkle) : null },
  };
}
