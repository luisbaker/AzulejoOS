// SPDX-License-Identifier: MIT
//! Where the phone is, from the satellites. The chip only runs while an app
//! asks, and stops by itself a minute after the last one stops.
//!
//! ```no_run
//! let watch = azulejo::position::watch(|p| if let Some(at) = p.at { println!("{}, {}", at.latitude, at.longitude) });
//! // it ends when `watch` is dropped
//! ```

/// Asks the owner before anything uses this: `Permission::Position`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position {
    /// Degrees, north and east positive.
    pub latitude: f64,
    pub longitude: f64,
    /// Metres that it may be off by, roughly.
    pub accuracy: f64,
    /// Metres above the sea.
    pub altitude: Option<f64>,
    /// Metres each second.
    pub speed: Option<f64>,
    /// Degrees from north, while moving.
    pub heading: Option<f64>,
}

/// Sent about once a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    /// Not there while it is still looking, which can take minutes indoors.
    pub at: Option<Position>,
    /// Satellites it is using.
    pub satellites: u32,
}

/// Ends the watch when dropped.
pub struct Watch(#[cfg(unix)] std::os::unix::net::UnixStream);

#[cfg(unix)]
const SOCKET: &str = "/run/omamobile-gnss/nmea.sock";

/// Calls `f` from another thread until the watch is dropped. `None`: this
/// phone has nothing to find it with.
#[cfg(unix)]
pub fn watch(mut f: impl FnMut(Progress) + Send + 'static) -> Option<Watch> {
    use std::io::BufRead;
    let stream = std::os::unix::net::UnixStream::connect(SOCKET).ok()?;
    let lines = std::io::BufReader::new(stream.try_clone().ok()?);
    std::thread::spawn(move || {
        let mut reader = Reader::default();
        for line in lines.split(b'\n').map_while(Result::ok) {
            if let Some(p) = std::str::from_utf8(&line).ok().and_then(|l| reader.line(l.trim())) { f(p) }
        }
    });
    Some(Watch(stream))
}
#[cfg(not(unix))]
pub fn watch(_: impl FnMut(Progress) + Send + 'static) -> Option<Watch> { None }

#[cfg(unix)]
impl Drop for Watch {
    fn drop(&mut self) { let _ = self.0.shutdown(std::net::Shutdown::Both); }
}

/// The chip speaks in lines (NMEA 0183): one has the place, another the speed.
#[derive(Default)]
struct Reader { speed: Option<f64>, heading: Option<f64> }

impl Reader {
    fn line(&mut self, line: &str) -> Option<Progress> {
        let (body, sum) = line.strip_prefix('$')?.rsplit_once('*')?;
        if u8::from_str_radix(sum, 16).ok()? != body.bytes().fold(0, |a, b| a ^ b) { return None }
        let part: Vec<&str> = body.split(',').collect();
        let number = |i: usize| part.get(i).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        match part[0].get(2..)? {
            "RMC" => {
                let good = part.get(2) == Some(&"A");
                self.speed = number(7).filter(|_| good).map(|knots| knots * 0.514444);
                // standing still, the direction is only noise
                self.heading = number(8).filter(|_| self.speed.is_some_and(|s| s > 0.5));
                None
            }
            "GGA" => {
                let at = (|| {
                    if number(6)? < 1. { return None }
                    Some(Position {
                        latitude: degrees(part.get(2)?, part.get(3)?, 90.)?,
                        longitude: degrees(part.get(4)?, part.get(5)?, 180.)?,
                        // the satellites' spread times a phone's usual error
                        accuracy: (number(8)? * 5.).max(3.),
                        altitude: number(9),
                        speed: self.speed,
                        heading: self.heading,
                    })
                })();
                Some(Progress { at, satellites: number(7).unwrap_or(0.) as u32 })
            }
            _ => None,
        }
    }
}

/// "3842.1234","N": 38 degrees and 42.1234 minutes.
fn degrees(value: &str, side: &str, most: f64) -> Option<f64> {
    let value: f64 = value.parse().ok()?;
    let whole = (value / 100.).trunc();
    let d = whole + (value - whole * 100.) / 60.;
    let d = match side { "N" | "E" => d, "S" | "W" => -d, _ => return None };
    (d.is_finite() && d.abs() <= most).then_some(d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(body: &str) -> String { format!("${body}*{:02X}", body.bytes().fold(0, |a, b| a ^ b)) }

    #[test]
    fn reads_a_place() {
        let mut r = Reader::default();
        assert_eq!(r.line(&line("GPRMC,120000.00,A,3842.3380,N,00908.3580,W,10.0,90.5,261226,,,A")), None);
        let p = r.line(&line("GPGGA,120000.00,3842.3380,N,00908.3580,W,1,09,1.2,15.0,M,50.0,M,,")).unwrap();
        let at = p.at.unwrap();
        assert!((at.latitude - 38.70563).abs() < 1e-5 && (at.longitude + 9.13930).abs() < 1e-5, "{at:?}");
        assert_eq!((p.satellites, at.accuracy, at.altitude, at.heading), (9, 6., Some(15.), Some(90.5)));
        assert!((at.speed.unwrap() - 5.14444).abs() < 1e-6);
    }

    #[test]
    fn still_looking_and_broken_lines() {
        let mut r = Reader::default();
        assert_eq!(r.line(&line("GPGGA,120000.00,,,,,0,05,21.5,,M,,M,,")), Some(Progress { at: None, satellites: 5 }));
        assert_eq!(r.line("$GPGGA,120000.00,3842.3380,N,00908.3580,W,1,09,1.2,15.0,M,50.0,M,,*00"), None);
        assert_eq!(r.line(&line("GPGGA,1,9942.0,N,00908.0,W,1,09,1.2,15.0,M,50.0,M,,")).unwrap().at, None);
        for junk in ["", "$", "$*", "$é*00", "$GP*17", "PGLOR"] { assert_eq!(r.line(junk), None, "{junk}"); }
    }
}
