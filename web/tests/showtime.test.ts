import { test } from 'node:test';
import assert from 'node:assert/strict';
import { fmtClock, fmtDate, fmtOffset, fmtSpan, fmtWhen } from '../src/lib/showtime.ts';

const EST = -300;
// 2026-12-09 19:42:05 EST
const now = Date.UTC(2026, 11, 10, 0, 42, 5);

test('clock in the server time zone', () => {
  assert.equal(fmtClock(now, EST), '7:42 PM');
  assert.equal(fmtClock(now, EST, true), '7:42:05 PM');
  assert.equal(fmtClock(Date.UTC(2026, 11, 10, 5, 3), EST), '12:03 AM');
  assert.equal(fmtClock(Date.UTC(2026, 11, 10, 17, 0), EST), '12:00 PM');
  assert.equal(fmtDate(now, EST), 'Wednesday, Dec 9');
  assert.equal(fmtOffset(EST), 'UTC−5');
  assert.equal(fmtOffset(330), 'UTC+5:30');
});

test('spans', () => {
  assert.equal(fmtSpan(20_000), 'less than a minute');
  assert.equal(fmtSpan(45 * 60_000), '45 min');
  assert.equal(fmtSpan((2 * 60 + 14) * 60_000), '2 h 14 min');
  assert.equal(fmtSpan(3 * 3600_000), '3 h');
  assert.equal(fmtSpan(3 * 86400_000), '3 days');
});

test('when, by the server calendar day', () => {
  const at = (d: number, h: number, m: number) => Date.UTC(2026, 11, d, h - EST / 60, m);
  assert.equal(fmtWhen(at(9, 21, 0), now, EST), 'today at 9:00 PM');
  assert.equal(fmtWhen(at(10, 16, 58), now, EST), 'tomorrow at 4:58 PM');
  assert.equal(fmtWhen(at(11, 16, 58), now, EST), 'Fri at 4:58 PM');
  assert.equal(fmtWhen(at(25, 17, 0), now, EST), 'Dec 25 at 5:00 PM');
});
