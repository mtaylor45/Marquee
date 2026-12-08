// Generation queue helpers (unit-tested).
export type Job = {
  job: string; sequence: string; state: 'queued' | 'running' | 'done' | 'error' | string;
  error?: string | null; created_at?: number | null; started_at?: number | null; finished_at?: number | null;
};

/** "3 min", "45 s", "2 h". */
export function ago(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  if (s < 60) return `${s} s`;
  if (s < 3600) return `${Math.round(s / 60)} min`;
  return `${Math.round(s / 3600)} h`;
}

/** One phrase for a job's progress, relative to `now` (seconds). */
export function describeJob(j: Job, now: number): string {
  if (j.state === 'queued') return j.created_at ? `waiting ${ago(now - j.created_at)}` : 'waiting';
  if (j.state === 'running') return j.started_at ? `running for ${ago(now - j.started_at)}` : 'running';
  const t = j.finished_at ?? j.created_at;
  const took = j.finished_at && j.started_at ? `, took ${ago(j.finished_at - j.started_at)}` : '';
  return t ? `Finished ${ago(now - t)} ago${took}` : 'Finished';
}
