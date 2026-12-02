//! Sunrise / sunset (NOAA simplified algorithm), accurate to ~1–2 minutes.

use chrono::{Datelike, NaiveDate};

/// Minutes after UTC midnight of sunrise and sunset, or `None` in polar day/night.
pub fn sun_times_utc(date: NaiveDate, lat: f64, lon: f64) -> Option<(f64, f64)> {
    let n = date.ordinal() as f64;
    let gamma = 2.0 * std::f64::consts::PI / 365.0 * (n - 1.0);
    let eqtime = 229.18
        * (0.000075 + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());
    let decl = 0.006918 - 0.399912 * gamma.cos() + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();
    let lat_r = lat.to_radians();
    let zenith = 90.833f64.to_radians();
    let cos_ha = zenith.cos() / (lat_r.cos() * decl.cos()) - lat_r.tan() * decl.tan();
    if !(-1.0..=1.0).contains(&cos_ha) {
        return None;
    }
    let ha = cos_ha.acos().to_degrees();
    let sunrise = 720.0 - 4.0 * (lon + ha) - eqtime;
    let sunset = 720.0 - 4.0 * (lon - ha) - eqtime;
    Some((sunrise, sunset))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn philadelphia_december() {
        // Philadelphia, 2026-12-02: sunset ≈ 16:35 EST = 21:35 UTC.
        let (_, set) =
            sun_times_utc(NaiveDate::from_ymd_opt(2026, 12, 2).unwrap(), 39.95, -75.17).unwrap();
        assert!((set - (21.0 * 60.0 + 35.0)).abs() < 6.0, "{set}");
    }
}
