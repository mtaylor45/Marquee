// Placement helpers for the Add device wizard (unit-tested).
export type P = { x: number; y: number; z?: number };
export type Placement =
  | { geometry: 'point'; at: P }
  | { geometry: 'line'; from: P; to: P }
  | { geometry: 'polyline'; points: P[] };

/** Apply a click at `p` to the placement being drawn. */
export function addClick(geometry: Placement['geometry'], pts: P[], p: P): P[] {
  if (geometry === 'point') return [p];
  if (geometry === 'line') return pts.length >= 2 ? [p] : [...pts, p];
  return [...pts, p];
}

export function toPlacement(geometry: Placement['geometry'], pts: P[]): Placement | null {
  if (geometry === 'point') return pts.length ? { geometry, at: pts[0] } : null;
  if (geometry === 'line') return pts.length >= 2 ? { geometry, from: pts[0], to: pts[1] } : null;
  return pts.length >= 2 ? { geometry, points: pts } : null;
}

export function slug(s: string): string {
  return s.toLowerCase().normalize('NFKD').replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 40) || 'device';
}

export function uniqueId(base: string, taken: string[]): string {
  let id = base;
  for (let i = 2; taken.includes(id); i++) id = `${base}-${i}`;
  return id;
}

/** Round to 0.1 m so clicks give tidy coordinates. */
export const snapM = (v: number) => Math.round(v * 10) / 10;
