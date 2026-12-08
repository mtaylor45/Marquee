// Helpers for the song picker (unit-tested).
export type Song = { path: string; size: number; suggested_name: string };

/** Split a library path into the file name and the folder it's in. */
export function splitPath(path: string): { file: string; folder: string } {
  const i = path.lastIndexOf('/');
  return i < 0 ? { file: path, folder: '' } : { file: path.slice(i + 1), folder: path.slice(0, i) };
}

/** File name without its extension, for display. */
export function title(path: string): string {
  const { file } = splitPath(path);
  const dot = file.lastIndexOf('.');
  return dot > 0 ? file.slice(0, dot) : file;
}

export function formatSize(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(1)} MB`;
  if (bytes >= 1e3) return `${Math.round(bytes / 1e3)} KB`;
  return `${bytes} B`;
}

/** Build the search URL. */
export function searchUrl(q: string, limit = 30, refresh = false): string {
  const p = new URLSearchParams({ q: q.trim(), limit: String(limit) });
  if (refresh) p.set('refresh', 'true');
  return `/api/audio?${p}`;
}
