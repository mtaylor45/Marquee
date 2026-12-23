// Thin REST client. The bearer token (if the server needs one) lives in localStorage.
export function token(): string {
  try { return localStorage.getItem('marquee-token') ?? ''; } catch { return ''; }
}

export function setToken(t: string): void {
  try {
    if (t) localStorage.setItem('marquee-token', t);
    else localStorage.removeItem('marquee-token');
  } catch { /* private mode: the token lasts until the tab closes */ }
}

/** An API error that keeps the HTTP status (401 means the token is missing or wrong). */
export class ApiError extends Error {
  status: number;
  constructor(message: string, status: number) {
    super(message);
    this.status = status;
  }
}

/** Called once per 401 so the app can ask for the access token. */
let onUnauthorized: (() => void) | null = null;
export function whenUnauthorized(fn: () => void): void {
  onUnauthorized = fn;
}

export async function api<T = any>(path: string, init: RequestInit & { json?: unknown } = {}): Promise<T> {
  const headers: Record<string, string> = { ...(init.headers as Record<string, string>) };
  const t = token();
  if (t) headers.authorization = `Bearer ${t}`;
  let body = init.body;
  if (init.json !== undefined) {
    headers['content-type'] = 'application/json';
    body = JSON.stringify(init.json);
  }
  const res = await fetch(path, { ...init, headers, body });
  const text = await res.text();
  const data = text ? (() => { try { return JSON.parse(text); } catch { return text; } })() : null;
  if (!res.ok) {
    if (res.status === 401) onUnauthorized?.();
    throw new ApiError(data?.error ?? `${res.status} ${res.statusText}`, res.status);
  }
  return data as T;
}

export type Rgb = { r: number; g: number; b: number };
export const hex = (c: Rgb) => '#' + [c.r, c.g, c.b].map((v) => v.toString(16).padStart(2, '0')).join('');
export const rgb = (h: string): Rgb => ({ r: parseInt(h.slice(1, 3), 16), g: parseInt(h.slice(3, 5), 16), b: parseInt(h.slice(5, 7), 16) });
export const fmtTime = (ms: number) => {
  const s = Math.max(0, ms) / 1000;
  return `${Math.floor(s / 60)}:${(s % 60).toFixed(1).padStart(4, '0')}`;
};
