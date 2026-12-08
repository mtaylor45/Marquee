import { test } from 'node:test';
import assert from 'node:assert/strict';
import { describeAnchor, describeRule, formatRule, parseRule } from '../src/lib/rrule.ts';

test('daily and weekly rules round-trip', () => {
  for (const r of ['FREQ=DAILY', 'FREQ=WEEKLY;BYDAY=FR,SA', 'FREQ=DAILY;BYMONTH=1,11,12', 'FREQ=WEEKLY;BYDAY=FR,SA;UNTIL=20261231']) {
    const p = parseRule(r);
    assert.equal(p.advanced, false, r);
    assert.equal(formatRule(p), r);
  }
});

test('the demo rule reads as a season', () => {
  const p = parseRule('FREQ=DAILY;BYMONTH=11,12,1');
  assert.deepEqual(p.months, [11, 12, 1]);
  assert.equal(describeRule(p), 'Every day in Jan, Nov and Dec');
  assert.equal(formatRule(p), 'FREQ=DAILY;BYMONTH=1,11,12');
});

test('day sets have friendly names', () => {
  assert.equal(describeRule(parseRule('FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR')), 'Weekdays');
  assert.equal(describeRule(parseRule('FREQ=WEEKLY;BYDAY=SU,SA')), 'Weekends');
  assert.equal(describeRule(parseRule('FREQ=WEEKLY;BYDAY=FR,SA;UNTIL=20261231')), 'Every Fri and Sat, until 2026-12-31');
  assert.equal(describeRule(parseRule('FREQ=WEEKLY')), 'Never (no days chosen)');
  assert.equal(formatRule({ days: ['MO', 'TU', 'WE', 'TH', 'FR', 'SA', 'SU'], months: [], until: '' }), 'FREQ=DAILY');
});

test('rules this editor cannot show are flagged', () => {
  assert.equal(parseRule('FREQ=MONTHLY').advanced, true);
  assert.equal(parseRule('FREQ=DAILY;COUNT=3').advanced, true);
  assert.equal(parseRule('FREQ=WEEKLY;BYDAY=1FR').advanced, true);
});

test('anchors in words', () => {
  assert.equal(describeAnchor({ kind: 'sunset', offset_min: 15 }), '15 min after sunset');
  assert.equal(describeAnchor({ kind: 'sunset', offset_min: -30 }), '30 min before sunset');
  assert.equal(describeAnchor({ kind: 'sunrise', offset_min: 0 }), 'at sunrise');
  assert.equal(describeAnchor({ kind: 'clock', hhmm: '18:00' }), '18:00');
});
