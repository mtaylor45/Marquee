//! Schedule evaluation: RRULE subset + clock/solar anchors + curfew.

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Weekday};

use marquee_model::schedule::TimeAnchor;
use marquee_model::Schedule;

use crate::solar::sun_times_utc;

#[derive(Debug, Clone, Copy)]
pub struct Site {
    pub lat: f64,
    pub lon: f64,
    /// Local offset from UTC in minutes on the evaluated date.
    pub utc_offset_min: i32,
}

fn parse_hhmm(s: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M").ok()
}

fn weekday(code: &str) -> Option<Weekday> {
    Some(match code {
        "MO" => Weekday::Mon,
        "TU" => Weekday::Tue,
        "WE" => Weekday::Wed,
        "TH" => Weekday::Thu,
        "FR" => Weekday::Fri,
        "SA" => Weekday::Sat,
        "SU" => Weekday::Sun,
        _ => return None,
    })
}

/// Does the RRULE subset include `date`? Supports FREQ=DAILY|WEEKLY,
/// BYDAY, UNTIL=YYYYMMDD and a DTSTART-less "from" via `BYMONTH`.
pub fn rrule_matches(rrule: &str, date: NaiveDate) -> bool {
    let mut freq = "DAILY";
    let mut byday: Option<Vec<Weekday>> = None;
    let mut until: Option<NaiveDate> = None;
    let mut bymonth: Option<Vec<u32>> = None;
    for part in rrule.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        match k {
            "FREQ" => freq = v,
            "BYDAY" => byday = Some(v.split(',').filter_map(weekday).collect()),
            "UNTIL" => until = NaiveDate::parse_from_str(&v[..8.min(v.len())], "%Y%m%d").ok(),
            "BYMONTH" => bymonth = Some(v.split(',').filter_map(|m| m.parse().ok()).collect()),
            _ => {}
        }
    }
    if until.map(|u| date > u).unwrap_or(false) {
        return false;
    }
    if let Some(m) = &bymonth {
        if !m.contains(&date.month()) {
            return false;
        }
    }
    match freq {
        "DAILY" => byday.map(|d| d.contains(&date.weekday())).unwrap_or(true),
        "WEEKLY" => byday.map(|d| d.contains(&date.weekday())).unwrap_or(false),
        _ => false,
    }
}

/// Local time-of-day (minutes) for an anchor on `date`.
pub fn anchor_minutes(a: &TimeAnchor, date: NaiveDate, site: Site) -> Option<f64> {
    match a {
        TimeAnchor::Clock { hhmm } => {
            parse_hhmm(hhmm).map(|t| t.signed_duration_since(NaiveTime::MIN).num_minutes() as f64)
        }
        TimeAnchor::Sunset { offset_min } => sun_times_utc(date, site.lat, site.lon)
            .map(|(_, s)| s + site.utc_offset_min as f64 + *offset_min as f64),
        TimeAnchor::Sunrise { offset_min } => sun_times_utc(date, site.lat, site.lon)
            .map(|(r, _)| r + site.utc_offset_min as f64 + *offset_min as f64),
    }
}

/// Is `sched` active at local time `now`? Windows may cross midnight.
pub fn active(sched: &Schedule, now: NaiveDateTime, site: Site) -> bool {
    if !sched.enabled {
        return false;
    }
    let mins = now
        .time()
        .signed_duration_since(NaiveTime::MIN)
        .num_minutes() as f64;
    if let Some(c) = sched.curfew.as_deref().and_then(parse_hhmm) {
        let cm = c.signed_duration_since(NaiveTime::MIN).num_minutes() as f64;
        // Curfew applies from the curfew time until 06:00.
        let blocked = if cm >= 360.0 {
            mins >= cm || mins < 360.0
        } else {
            mins >= cm && mins < 360.0
        };
        if blocked {
            return false;
        }
    }
    let check = |date: NaiveDate, offset: f64| -> bool {
        if !rrule_matches(&sched.rrule, date) {
            return false;
        }
        let (Some(s), Some(e)) = (
            anchor_minutes(&sched.start, date, site),
            anchor_minutes(&sched.end, date, site),
        ) else {
            return false;
        };
        let e = if e <= s { e + 1440.0 } else { e };
        let m = mins + offset;
        m >= s && m < e
    };
    check(now.date(), 0.0)
        || now
            .date()
            .pred_opt()
            .map(|d| check(d, 1440.0))
            .unwrap_or(false)
}

/// Highest-priority active schedule.
pub fn current(scheds: &[Schedule], now: NaiveDateTime, site: Site) -> Option<&Schedule> {
    scheds
        .iter()
        .filter(|s| active(s, now, site))
        .max_by_key(|s| s.priority)
}

/// The next time a show starts after `now` (looking up to two weeks ahead),
/// and the schedule that starts it. A start blocked by curfew doesn't count.
pub fn next_start(
    scheds: &[Schedule],
    now: NaiveDateTime,
    site: Site,
) -> Option<(NaiveDateTime, &Schedule)> {
    let mut best: Option<(NaiveDateTime, &Schedule)> = None;
    for day in 0..=14 {
        let date = now.date() + chrono::Duration::days(day);
        for s in scheds.iter().filter(|s| s.enabled) {
            if !rrule_matches(&s.rrule, date) {
                continue;
            }
            let Some(m) = anchor_minutes(&s.start, date, site) else {
                continue;
            };
            // Shows run on whole minutes (a sunset at 16:50.1 starts at
            // 16:51), so that's when this one starts.
            let at = date.and_time(NaiveTime::MIN) + chrono::Duration::minutes(m.ceil() as i64);
            if at <= now || !active(s, at, site) {
                continue;
            }
            if best.map(|(b, _)| at < b).unwrap_or(true) {
                best = Some((at, s));
            }
        }
        if best.is_some() {
            break; // later days can't be earlier
        }
    }
    best
}

/// The windows of each enabled time slot starting on `date`, in minutes
/// after that midnight (the end can pass 1440 for shows that run past
/// midnight), cut short by the curfew. For an at-a-glance week view.
pub fn windows_on(scheds: &[Schedule], date: NaiveDate, site: Site) -> Vec<(&Schedule, f64, f64)> {
    let mut out = Vec::new();
    for s in scheds
        .iter()
        .filter(|s| s.enabled && rrule_matches(&s.rrule, date))
    {
        let (Some(a), Some(b)) = (
            anchor_minutes(&s.start, date, site),
            anchor_minutes(&s.end, date, site),
        ) else {
            continue;
        };
        let a = a.ceil(); // shows run on whole minutes
        let mut b = if b <= a { b + 1440.0 } else { b.ceil() };
        if let Some(c) = s.curfew.as_deref().and_then(parse_hhmm) {
            let cm = c.signed_duration_since(NaiveTime::MIN).num_minutes() as f64;
            // Blocked from the curfew until 06:00 the next morning.
            let (from, to) = if cm >= 360.0 {
                (cm, 1800.0)
            } else {
                (cm + 1440.0, 1800.0)
            };
            if a >= from && a < to {
                continue;
            }
            if b > from && a < from {
                b = from;
            }
        }
        if b > a {
            out.push((s, a, b));
        }
    }
    out.sort_by(|x, y| x.1.total_cmp(&y.1));
    out
}

/// When the show that is on at `now` ends (no schedule active any more),
/// to the minute; `None` if nothing is on.
pub fn active_until(scheds: &[Schedule], now: NaiveDateTime, site: Site) -> Option<NaiveDateTime> {
    current(scheds, now, site)?;
    let mut t = now.date().and_hms_opt(now.hour(), now.minute(), 0)? + chrono::Duration::minutes(1);
    for _ in 0..(36 * 60) {
        if current(scheds, t, site).is_none() {
            return Some(t);
        }
        t += chrono::Duration::minutes(1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sched(start: TimeAnchor, end: TimeAnchor, rrule: &str, curfew: Option<&str>) -> Schedule {
        Schedule {
            id: "s".into(),
            playlist: "p".into(),
            rrule: rrule.into(),
            start,
            end,
            priority: 0,
            curfew: curfew.map(String::from),
            enabled: true,
            player: None,
        }
    }

    fn at(d: &str, t: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("{d} {t}"), "%Y-%m-%d %H:%M").unwrap()
    }

    const SITE: Site = Site {
        lat: 39.95,
        lon: -75.17,
        utc_offset_min: -300,
    };

    #[test]
    fn sunset_window() {
        let s = sched(
            TimeAnchor::Sunset { offset_min: 15 },
            TimeAnchor::Clock {
                hhmm: "22:00".into(),
            },
            "FREQ=DAILY",
            None,
        );
        assert!(!active(&s, at("2026-12-02", "16:30"), SITE));
        assert!(active(&s, at("2026-12-02", "17:00"), SITE));
        assert!(!active(&s, at("2026-12-02", "22:01"), SITE));
    }

    #[test]
    fn weekly_and_until_and_curfew() {
        let s = sched(
            TimeAnchor::Clock {
                hhmm: "18:00".into(),
            },
            TimeAnchor::Clock {
                hhmm: "01:00".into(),
            },
            "FREQ=WEEKLY;BYDAY=FR,SA;UNTIL=20261231",
            Some("23:00"),
        );
        // 2026-12-04 is a Friday.
        assert!(active(&s, at("2026-12-04", "19:00"), SITE));
        assert!(!active(&s, at("2026-12-03", "19:00"), SITE));
        assert!(!active(&s, at("2026-12-04", "23:30"), SITE), "curfew");
        assert!(!active(&s, at("2027-01-01", "19:00"), SITE), "until");
    }

    #[test]
    fn crosses_midnight() {
        let s = sched(
            TimeAnchor::Clock {
                hhmm: "22:00".into(),
            },
            TimeAnchor::Clock {
                hhmm: "02:00".into(),
            },
            "FREQ=DAILY",
            None,
        );
        assert!(active(&s, at("2026-12-03", "01:00"), SITE));
    }

    #[test]
    fn next_and_until() {
        let s = sched(
            TimeAnchor::Clock {
                hhmm: "18:00".into(),
            },
            TimeAnchor::Clock {
                hhmm: "22:00".into(),
            },
            "FREQ=WEEKLY;BYDAY=FR",
            Some("21:30"),
        );
        let all = [s];
        // Wednesday afternoon -> Friday 18:00.
        let (t, _) = next_start(&all, at("2026-12-02", "15:00"), SITE).unwrap();
        assert_eq!(t, at("2026-12-04", "18:00"));
        // During the show: next is the following Friday; it ends at the curfew.
        let (t2, _) = next_start(&all, at("2026-12-04", "19:00"), SITE).unwrap();
        assert_eq!(t2, at("2026-12-11", "18:00"));
        assert_eq!(
            active_until(&all, at("2026-12-04", "19:00"), SITE),
            Some(at("2026-12-04", "21:30"))
        );
        assert_eq!(active_until(&all, at("2026-12-04", "17:00"), SITE), None);
        // Disabled schedules never come next.
        let mut off = all[0].clone();
        off.enabled = false;
        assert!(next_start(&[off], at("2026-12-02", "15:00"), SITE).is_none());
    }

    #[test]
    fn next_sunset_start() {
        let s = sched(
            TimeAnchor::Sunset { offset_min: 15 },
            TimeAnchor::Clock {
                hhmm: "22:00".into(),
            },
            "FREQ=DAILY",
            None,
        );
        let all = [s];
        let (t, _) = next_start(&all, at("2026-12-02", "12:00"), SITE).unwrap();
        // Philadelphia sunset in early December is about 16:35 EST.
        assert_eq!(t.date(), NaiveDate::from_ymd_opt(2026, 12, 2).unwrap());
        assert!(t.hour() == 16 && (40..=59).contains(&t.minute()), "{t}");
    }

    #[test]
    fn windows_for_the_week_view() {
        let fri = sched(
            TimeAnchor::Clock {
                hhmm: "18:00".into(),
            },
            TimeAnchor::Clock {
                hhmm: "23:00".into(),
            },
            "FREQ=WEEKLY;BYDAY=FR",
            Some("22:30"),
        );
        let late = sched(
            TimeAnchor::Clock {
                hhmm: "23:00".into(),
            },
            TimeAnchor::Clock {
                hhmm: "01:00".into(),
            },
            "FREQ=DAILY",
            None,
        );
        let all = [fri, late];
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let w = windows_on(&all, d("2026-12-04"), SITE);
        let mins: Vec<(f64, f64)> = w.iter().map(|x| (x.1, x.2)).collect();
        assert_eq!(mins, vec![(1080.0, 1350.0), (1380.0, 1500.0)]);
        assert_eq!(windows_on(&all, d("2026-12-03"), SITE).len(), 1);
    }

    #[test]
    fn next_start_early_morning_sunset_vs_later_clock() {
        let evening = sched(
            TimeAnchor::Sunset { offset_min: 15 },
            TimeAnchor::Clock {
                hhmm: "22:00".into(),
            },
            "FREQ=DAILY",
            Some("22:30"),
        );
        let mut weekend = sched(
            TimeAnchor::Clock {
                hhmm: "22:00".into(),
            },
            TimeAnchor::Clock {
                hhmm: "23:30".into(),
            },
            "FREQ=WEEKLY;BYDAY=FR,SA",
            None,
        );
        weekend.id = "w".into();
        let all = [evening, weekend];
        let site = Site {
            lat: 40.0,
            lon: -75.0,
            utc_offset_min: -300,
        };
        let (t, s) = next_start(&all, at("2026-12-10", "03:36"), site).unwrap();
        assert_eq!(
            (t.date(), s.id.as_str()),
            (NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(), "s"),
            "{t}"
        );
    }
}
