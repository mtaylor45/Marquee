// Server-clock display and "next show" wording for the show page
// (unit-tested). Times are shown in the server's time zone, because that is
// the clock the schedule runs on, whatever device is looking.

const MIN = 60_000;
const DAY = 24 * 60 * MIN;
const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** A Date whose UTC fields read as the server's wall clock. */
const wall = (ms: number, offsetMin: number) => new Date(ms + offsetMin * MIN);

/** "7:42 PM", or "7:42:05 PM" with seconds. */
export function fmtClock(ms: number, offsetMin: number, seconds = false): string {
  const d = wall(ms, offsetMin);
  const h = d.getUTCHours();
  const m = String(d.getUTCMinutes()).padStart(2, '0');
  const s = seconds ? `:${String(d.getUTCSeconds()).padStart(2, '0')}` : '';
  return `${h % 12 || 12}:${m}${s} ${h < 12 ? 'AM' : 'PM'}`;
}

/** "Wednesday, Dec 9". */
export function fmtDate(ms: number, offsetMin: number): string {
  const d = wall(ms, offsetMin);
  const day = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'][d.getUTCDay()];
  return `${day}, ${MONTHS[d.getUTCMonth()]} ${d.getUTCDate()}`;
}

/** "45 min", "2 h 14 min", "3 days"; under a minute is "less than a minute". */
export function fmtSpan(ms: number): string {
  if (ms < MIN) return 'less than a minute';
  const mins = Math.floor(ms / MIN);
  if (mins < 60) return `${mins} min`;
  const h = Math.floor(mins / 60);
  if (h < 48) return mins % 60 ? `${h} h ${mins % 60} min` : `${h} h`;
  return `${Math.round(ms / DAY)} days`;
}

/** "today at 4:58 PM", "tomorrow at 4:58 PM", "Fri at 4:58 PM", "Dec 18 at 4:58 PM". */
export function fmtWhen(atMs: number, nowMs: number, offsetMin: number): string {
  const day = (ms: number) => Math.floor((ms + offsetMin * MIN) / DAY);
  const diff = day(atMs) - day(nowMs);
  const d = wall(atMs, offsetMin);
  const label =
    diff === 0 ? 'today'
    : diff === 1 ? 'tomorrow'
    : diff < 7 ? WEEKDAYS[d.getUTCDay()]
    : `${MONTHS[d.getUTCMonth()]} ${d.getUTCDate()}`;
  return `${label} at ${fmtClock(atMs, offsetMin)}`;
}

/** "EST" style abbreviation is not portable; show "UTC−5" from the offset. */
export function fmtOffset(offsetMin: number): string {
  const sign = offsetMin < 0 ? '−' : '+';
  const a = Math.abs(offsetMin);
  return `UTC${sign}${Math.floor(a / 60)}${a % 60 ? `:${String(a % 60).padStart(2, '0')}` : ''}`;
}
