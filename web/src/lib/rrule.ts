// Friendly editing of the schedule's RRULE subset (unit-tested). The server
// understands FREQ=DAILY|WEEKLY, BYDAY, BYMONTH and UNTIL=YYYYMMDD.

export const DAYS = ['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'] as const;
export const DAY_NAMES: Record<string, string> = { MO: 'Mon', TU: 'Tue', WE: 'Wed', TH: 'Thu', FR: 'Fri', SA: 'Sat', SU: 'Sun' };
export const MONTH_NAMES = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

export type Rule = {
  /** Days of the week it runs; all seven means every day. */
  days: string[];
  /** Months it runs (1-12); empty means all year. */
  months: number[];
  /** Last date it runs (YYYY-MM-DD), or ''. */
  until: string;
  /** The rule has parts this editor can't show; edit it as text instead. */
  advanced: boolean;
};

export function parseRule(rrule: string): Rule {
  const r: Rule = { days: [...DAYS], months: [], until: '', advanced: false };
  let freq = 'DAILY';
  let byday: string[] | null = null;
  for (const part of rrule.split(';').map((x) => x.trim()).filter(Boolean)) {
    const [k, v = ''] = part.split('=');
    if (k === 'FREQ') freq = v;
    else if (k === 'BYDAY') byday = v.split(',').filter(Boolean);
    else if (k === 'BYMONTH') r.months = v.split(',').map(Number).filter((m) => m >= 1 && m <= 12);
    else if (k === 'UNTIL' && /^\d{8}/.test(v)) r.until = `${v.slice(0, 4)}-${v.slice(4, 6)}-${v.slice(6, 8)}`;
    else r.advanced = true;
  }
  if (freq !== 'DAILY' && freq !== 'WEEKLY') r.advanced = true;
  if (byday) {
    if (byday.some((d) => !(DAYS as readonly string[]).includes(d))) r.advanced = true;
    r.days = DAYS.filter((d) => byday!.includes(d));
  } else if (freq === 'WEEKLY') {
    r.days = []; // WEEKLY without BYDAY never matches on the server
  }
  return r;
}

export function formatRule(r: Pick<Rule, 'days' | 'months' | 'until'>): string {
  const days = DAYS.filter((d) => r.days.includes(d));
  const parts = days.length === 7 ? ['FREQ=DAILY'] : ['FREQ=WEEKLY', `BYDAY=${days.join(',')}`];
  if (r.months.length) parts.push(`BYMONTH=${[...r.months].sort((a, b) => a - b).join(',')}`);
  if (r.until) parts.push(`UNTIL=${r.until.replaceAll('-', '')}`);
  return parts.join(';');
}

/** "Every day", "Fri and Sat", "Weekdays" plus season and end date. */
export function describeRule(r: Rule): string {
  const days = DAYS.filter((d) => r.days.includes(d));
  let out =
    days.length === 7 ? 'Every day'
    : days.length === 0 ? 'Never (no days chosen)'
    : days.join() === 'MO,TU,WE,TH,FR' ? 'Weekdays'
    : days.join() === 'SA,SU' ? 'Weekends'
    : `Every ${listJoin(days.map((d) => DAY_NAMES[d]))}`;
  if (r.months.length) out += ` in ${listJoin([...r.months].sort((a, b) => a - b).map((m) => MONTH_NAMES[m - 1]))}`;
  if (r.until) out += `, until ${r.until}`;
  return out;
}

function listJoin(xs: string[]): string {
  return xs.length < 2 ? xs.join('') : `${xs.slice(0, -1).join(', ')} and ${xs[xs.length - 1]}`;
}

/** A time anchor in words: "15 min after sunset", "18:00". */
export function describeAnchor(a: { kind: string; hhmm?: string; offset_min?: number }): string {
  if (a.kind === 'clock') return a.hhmm || '—';
  const o = a.offset_min ?? 0;
  return o === 0 ? `at ${a.kind}` : `${Math.abs(o)} min ${o > 0 ? 'after' : 'before'} ${a.kind}`;
}
