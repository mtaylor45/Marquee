//! Schedule evaluation: RRULE subset + clock/solar anchors + curfew.

use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Weekday};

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
}
