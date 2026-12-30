//! Offline sky for the viewer's device. The zone names and representative
//! coordinates are the same ones used by the browser. Never use a remote
//! checkout's clock or location.
//!
//! Compact adaptation of `SunCalc` 2.1.4 (see assets/campfire/LICENSE). The
//! largest terms of Meeus' lunar series suffice at the artwork's resolution.

use std::{collections::HashMap, f64::consts::PI, sync::LazyLock};

#[derive(Clone, Copy, Debug)]
pub(super) struct Sky {
    pub(super) local_minute: u16,
    pub(super) sun_altitude: f64,
    pub(super) moon_altitude: f64,
    pub(super) moon_azimuth: f64,
    pub(super) fraction: f64,
    pub(super) waxing: bool,
    pub(super) latitude: f64,
    pub(super) rising: bool,
    /// Signed distance from solar noon in half-daylight intervals.
    pub(super) progress: f64,
}

pub(super) fn now() -> Sky {
    let local = jiff::Zoned::now();
    at(
        local.timestamp().as_second(),
        local.time_zone().iana_name().unwrap_or_default(),
        local.offset().seconds() / 60,
    )
}

pub(super) fn at(epoch_seconds: i64, zone: &str, offset_minutes: i32) -> Sky {
    static ZONES: LazyLock<HashMap<&str, [f64; 2]>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../assets/campfire/zones.json"))
            .unwrap_or_default()
    });
    // Fixed-offset zones have no reference city. Match the browser's
    // equatorial approximation of 15 degrees per UTC offset hour.
    let [latitude, longitude] = ZONES
        .get(zone)
        .copied()
        .unwrap_or([0., f64::from(offset_minutes) / 4.]);

    // Days since J2000 noon. Sidereal time uses UT, orbits use TT (about
    // 75 seconds ahead for the present era).
    let days = (epoch_seconds as f64 - 946728000.) / 86400.;
    let t = (days + 75. / 86400.) / 36525.;
    let meridian = (280.46061837 + 360.98564736629 * days + longitude).to_radians();
    let phi = latitude.to_radians();
    let tilt = (23.439291 - 0.0130042 * t).to_radians();
    let anomaly = (357.52911 + 35999.05029 * t).to_radians();
    let solar_lon = (280.46646
        + 36000.76983 * t
        + (1.914602 - 0.004817 * t) * anomaly.sin()
        + 0.019993 * (2. * anomaly).sin()
        + 0.000289 * (3. * anomaly).sin()
        - 0.00569
        - 0.00478 * (125.04 - 1934.136 * t).to_radians().sin())
    .to_radians();
    let sun = horizontal(meridian, phi, tilt, solar_lon, 0.);
    let (lon, lat, distance) = lunar_coordinates(t, anomaly);
    let moon = horizontal(meridian, phi, tilt, lon, lat);
    let parallax = (6378.14 / distance * moon.altitude.cos()).asin();
    let elongation = (lat.cos() * (lon - solar_lon).cos()).clamp(-1., 1.).acos();
    let incidence = elongation
        .sin()
        .atan2(distance / 149598000. - elongation.cos());

    // Hour angle at sunrise/set, including the disc radius and refraction.
    // At polar latitudes a crossing may not exist on the requested day.
    let crossing = ((-0.833_f64).to_radians().sin() - phi.sin() * sun.declination.sin())
        / (phi.cos() * sun.declination.cos());
    let progress = if (-1.0..1.0).contains(&crossing) {
        (sun.hour_angle / crossing.acos()).clamp(-1., 1.)
    } else {
        0.5_f64.copysign(sun.hour_angle)
    };

    Sky {
        local_minute: (epoch_seconds.div_euclid(60) + i64::from(offset_minutes)).rem_euclid(1440)
            as u16,
        latitude,
        sun_altitude: apparent_degrees(sun.altitude),
        moon_altitude: apparent_degrees(moon.altitude - parallax),
        moon_azimuth: moon.azimuth.to_degrees().rem_euclid(360.),
        fraction: f64::midpoint(1., incidence.cos()),
        waxing: (lon - solar_lon).sin() > 0.,
        rising: sun.hour_angle < 0.,
        progress,
    }
}

struct Position {
    declination: f64,
    hour_angle: f64,
    altitude: f64,
    azimuth: f64,
}

// Convert ecliptic longitude and latitude to the observer's sky. All
// internal angles are in radians, with azimuth clockwise from north.
fn horizontal(meridian: f64, phi: f64, tilt: f64, lon: f64, lat: f64) -> Position {
    let ra = (lon.sin() * tilt.cos() - lat.tan() * tilt.sin()).atan2(lon.cos());
    let declination = (lat.sin() * tilt.cos() + lat.cos() * tilt.sin() * lon.sin()).asin();
    let h = (meridian - ra + PI).rem_euclid(2. * PI) - PI;
    let altitude = (phi.sin() * declination.sin() + phi.cos() * declination.cos() * h.cos())
        .clamp(-1., 1.)
        .asin();
    let azimuth = PI
        + h.sin()
            .atan2(h.cos() * phi.sin() - declination.tan() * phi.cos());
    Position {
        declination,
        hour_angle: h,
        altitude,
        azimuth,
    }
}

fn apparent_degrees(altitude: f64) -> f64 {
    let h = altitude.max(0.);
    (altitude + 0.0002967 / (h + 0.00312536 / (h + 0.08901179)).tan()).to_degrees()
}

// Meeus tables 47.A and 47.B. D = elongation, M = solar anomaly,
// P = lunar anomaly, F = latitude argument. Distance is in kilometres.
fn lunar_coordinates(t: f64, m: f64) -> (f64, f64, f64) {
    let d = (297.8501921 + t * (445267.1114034 - 0.0018819 * t)).to_radians();
    let p = (134.9633964 + t * (477198.8675055 + 0.0087414 * t)).to_radians();
    let f = (93.272095 + t * (483202.0175233 - 0.0036539 * t)).to_radians();
    let lon = 218.3164477
        + t * (481267.88123421 - 0.0015786 * t)
        + 6.288774 * p.sin()
        + 1.274027 * (2. * d - p).sin()
        + 0.658314 * (2. * d).sin()
        + 0.213618 * (2. * p).sin()
        - 0.185116 * m.sin()
        - 0.114332 * (2. * f).sin()
        + 0.058793 * (2. * d - 2. * p).sin()
        + 0.057066 * (2. * d - m - p).sin()
        + 0.053322 * (2. * d + p).sin()
        + 0.045758 * (2. * d - m).sin()
        - 0.040923 * (m - p).sin()
        - 0.034720 * d.sin()
        - 0.030383 * (m + p).sin();
    let lat = 5.128122 * f.sin()
        + 0.280602 * (p + f).sin()
        + 0.277693 * (p - f).sin()
        + 0.173237 * (2. * d - f).sin()
        + 0.055413 * (2. * d - p + f).sin()
        + 0.046271 * (2. * d - p - f).sin()
        + 0.032573 * (2. * d + f).sin()
        + 0.017198 * (2. * p + f).sin();
    let distance = 385000.56
        - 20905.355 * p.cos()
        - 3699.111 * (2. * d - p).cos()
        - 2955.968 * (2. * d).cos()
        - 569.925 * (2. * p).cos();
    (lon.to_radians(), lat.to_radians(), distance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kolkata_day_and_moonrise_match_the_home_preview() {
        // 2026-12-30 in Kolkata. The waning half-moon sets during the
        // morning and doesn't reappear until about 23:37 local time.
        let afternoon = at(1798620120, "Asia/Kolkata", 330);
        assert!((afternoon.sun_altitude - 31.106).abs() < 0.02);
        assert!((afternoon.progress - 0.474).abs() < 0.002);
        assert!(!afternoon.rising);

        let evening = at(1798645380, "Asia/Calcutta", 330);
        assert!((evening.moon_altitude + 32.253).abs() < 0.15);
        assert!((evening.fraction - 0.516).abs() < 0.003);
        assert!(!evening.waxing);
        assert!(at(1798653960, "Asia/Kolkata", 330).moon_altitude < -0.3);
        assert!(at(1798654260, "Asia/Kolkata", 330).moon_altitude > 0.);
        let overnight = at(1798576200, "Asia/Kolkata", 330);
        assert!((overnight.moon_altitude - 42.23).abs() < 0.15);
        assert!((overnight.moon_azimuth - 115.).abs() < 0.15);
    }

    #[test]
    fn different_zones_follow_their_own_daylight_and_moon() {
        // SunCalc 2.1.4 reference samples using the asset's coordinates.
        let morning = at(1782815400, "America/New_York", -240);
        assert!(morning.rising);
        assert!((morning.sun_altitude - 9.667).abs() < 0.02);
        assert!((morning.progress + 0.863).abs() < 0.002);
        let evening = at(1782817200, "Australia/Sydney", 600);
        assert!(evening.latitude < 0.);
        assert!((evening.sun_altitude + 49.126).abs() < 0.02);
        assert!((evening.moon_altitude - 45.446).abs() < 0.15);
        let afternoon = at(1797321600, "Asia/Kathmandu", 345);
        assert!(afternoon.waxing);
        assert!((afternoon.fraction - 0.317).abs() < 0.003);
    }

    #[test]
    fn polar_days_and_unmapped_offsets_have_finite_positions() {
        let midnight_sun = at(1782815400, "America/Resolute", -300);
        assert!(midnight_sun.sun_altitude > 0.);
        assert!(midnight_sun.progress.abs() <= 1.);
        let unknown = at(1798620120, "Unknown", 345);
        assert_eq!(unknown.latitude, 0.);
        assert!(unknown.sun_altitude > 0.);
        assert!(at(1798620120, "Unknown", -360).sun_altitude < 0.);
    }
}
