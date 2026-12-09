// Helpers for the scene library UI (unit-tested). The catalog, scene
// expansion and application all live on the server; this only shapes what
// `/api/themes` returns for display.

export type Color = { id: string; name: string; hex: string; rgb: { r: number; g: number; b: number } };
export type Scene = {
  id: string; key: string; name: string; category: string; mood: string[];
  description: string; choreography: string; palette: Color[]; unlit: string[];
  motion: number; brightness: Record<string, number>; roles: Record<string, Color[]>;
  applications: string[]; notes: string[];
  looks?: { calm: Look; lift: Look; sparkle?: Look | null };
};
export type Look = { type: string; params?: Record<string, unknown>; colors?: string[] };
export type Theme = {
  id: string; name: string; version: number; description: string; source: string;
  categories: { id: string; name: string }[]; scenes: Scene[];
  /** Every colour in the collection, by id. */
  colors?: Record<string, { name: string; hex: string }>;
};
export type Summary = {
  recolored: number; restyled: number; removed: number; clipped: number;
  added: number; kept_locked: number; skipped: string[];
};

const norm = (s: string) => s.toLowerCase().normalize('NFKD').replace(/[̀-ͯ'’]/g, '').trim();

/** Scenes matching a search (name, mood or colour names), grouped by the
 * theme's categories in catalog order. Empty groups are dropped. */
export function groupScenes(theme: Theme | undefined, query: string): { id: string; name: string; scenes: Scene[] }[] {
  if (!theme) return [];
  const q = norm(query);
  const hit = (s: Scene) =>
    !q || [s.name, ...s.mood, ...s.palette.map((c) => c.name)].some((t) => norm(t).includes(q));
  const cats = theme.categories.length ? theme.categories : [{ id: '', name: 'Scenes' }];
  const known = new Set(cats.map((c) => c.id));
  const groups = cats.map((c) => ({
    id: c.id,
    name: c.name,
    scenes: theme.scenes.filter((s) => (theme.categories.length ? s.category === c.id : true) && hit(s)),
  }));
  const other = theme.scenes.filter((s) => theme.categories.length && !known.has(s.category) && hit(s));
  if (other.length) groups.push({ id: 'other', name: 'Other', scenes: other });
  return groups.filter((g) => g.scenes.length);
}

/** Find a scene by its `theme:scene` key. */
export function findScene(themes: Theme[], key: string): { theme: Theme; scene: Scene } | null {
  const [t, s] = key.split(':');
  const theme = themes.find((x) => x.id === t);
  const scene = theme?.scenes.find((x) => x.id === s);
  return theme && scene ? { theme, scene } : null;
}

/** Words for relative motion, so it is never read as a speed. */
export function motionLabel(m: number): string {
  if (m < 0.15) return 'Nearly still';
  if (m < 0.3) return 'Gentle';
  if (m < 0.5) return 'Moderate';
  if (m < 0.75) return 'Flowing';
  return 'Lively';
}

export const pct = (x: number) => `${Math.round(x * 100)}%`;

export const ROLE_NAMES: Record<string, string> = {
  roofline: 'Roofline',
  architectural_uplighting: 'Uplighting',
  pathway: 'Pathway',
  entrance_lantern: 'Entrance lanterns',
  seasonal_decoration: 'Decorations',
};

/** One sentence describing what an apply will do (for the confirmation). */
export function describeSummary(s: Summary): string {
  const parts: string[] = [];
  const n = (k: number, one: string, many = `${one}s`) => `${k} ${k === 1 ? one : many}`;
  if (s.recolored) parts.push(`recolour ${n(s.recolored, 'effect')}`);
  if (s.restyled) parts.push(`restyle ${n(s.restyled, 'effect')}`);
  if (s.removed) parts.push(`replace ${n(s.removed, 'effect')}`);
  if (s.clipped) parts.push(`shorten ${n(s.clipped, 'effect')} at the edges`);
  if (s.added) parts.push(`add ${n(s.added, 'scene effect')}`);
  let out = parts.length ? `This will ${parts.join(', ')}.` : 'Nothing in this scope would change.';
  if (s.kept_locked) out += ` ${n(s.kept_locked, 'locked (hand-edited) effect')} will be kept as ${s.kept_locked === 1 ? 'it is' : 'they are'}.`;
  if (s.skipped.length) out += ` ${n(s.skipped.length, 'effect')} left alone (crossing the range edge or on/off only).`;
  return out;
}

/** Sections of a sequence for the section picker, in the same order the
 * server's `sections()` uses (sorted by start). */
export function sectionList(seq: any): { index: number; label: string; start_ms: number; end_ms: number }[] {
  const t = seq?.timing_tracks?.find((x: any) => x.kind === 'sections');
  if (!t) return [];
  const marks = [...t.marks].sort((a: any, b: any) => a.start_ms - b.start_ms);
  const out: { index: number; label: string; start_ms: number; end_ms: number }[] = [];
  marks.forEach((m: any, i: number) => {
    const next = marks[i + 1]?.start_ms ?? seq.duration_ms;
    const end = Math.min(m.end_ms ?? next, seq.duration_ms);
    if (end > m.start_ms) out.push({ index: out.length, label: m.label || 'section', start_ms: m.start_ms, end_ms: end });
  });
  return out;
}
