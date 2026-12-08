// Pure helpers for the timeline editor (unit-tested).
export type Effect = {
  id: string; type: string; target: string; start_ms: number; end_ms: number;
  params: Record<string, any>; palette: { colors: { r: number; g: number; b: number }[] };
  locked?: boolean; generated_by?: string | null;
  /** Which built-in scene last set this effect (provenance only). */
  scene?: { theme: string; scene: string; name: string; version: number } | null;
};

/** Snap `t` to the nearest mark within `tolerance` ms. */
export function snap(t: number, marks: number[], tolerance: number): number {
  let best = t;
  let d = tolerance;
  for (const m of marks) {
    const dd = Math.abs(m - t);
    if (dd <= d) { d = dd; best = m; }
  }
  return best;
}

/** Move or resize keeping 50 ms minimum length and staying inside [0, duration]. */
export function applyDrag(e: Effect, mode: 'move' | 'end' | 'start', dt: number, duration: number, marks: number[], tol: number): Effect {
  const len = e.end_ms - e.start_ms;
  if (mode === 'move') {
    let s = snap(Math.round(e.start_ms + dt), marks, tol);
    s = Math.min(Math.max(0, s), duration - len);
    return { ...e, start_ms: s, end_ms: s + len };
  }
  if (mode === 'end') {
    const end = Math.min(duration, Math.max(e.start_ms + 50, snap(Math.round(e.end_ms + dt), marks, tol)));
    return { ...e, end_ms: end };
  }
  const start = Math.max(0, Math.min(e.end_ms - 50, snap(Math.round(e.start_ms + dt), marks, tol)));
  return { ...e, start_ms: start };
}

export function nextId(existing: string[]): string {
  let n = existing.length + 1;
  while (existing.includes(`u${n}`)) n++;
  return `u${n}`;
}

export function cssGradient(colors: { r: number; g: number; b: number }[]): string {
  if (!colors.length) return '#555';
  if (colors.length === 1) return `rgb(${colors[0].r},${colors[0].g},${colors[0].b})`;
  return `linear-gradient(90deg, ${colors.map((c) => `rgb(${c.r},${c.g},${c.b})`).join(', ')})`;
}
