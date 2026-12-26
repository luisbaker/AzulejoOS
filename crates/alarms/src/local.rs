// SPDX-License-Identifier: MIT
//! Local wall-clock times, for alarms that repeat on days of the week.

/// The first time after `after_s` that is `hour:minute` on one of `days`
/// (Monday first), in the phone's own time zone.
#[cfg(unix)]
pub fn next(after_s: u64, hour: u8, minute: u8, days: &[bool; 7]) -> Option<u64> {
    #[allow(deprecated)] // a note about musl; its type is the right one here
    let base = libc::time_t::try_from(after_s).ok()?;
    // SAFETY: both pointers live through the calls, and all zeroes is a valid tm.
    unsafe {
        // The time zone can change while the service runs.
        tzset();
        let mut now: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&base, &mut now).is_null() { return None }
        for ahead in 0..=8 {
            let mut at: libc::tm = std::mem::zeroed();
            (at.tm_year, at.tm_mon, at.tm_mday) = (now.tm_year, now.tm_mon, now.tm_mday + ahead);
            (at.tm_hour, at.tm_min, at.tm_isdst) = (i32::from(hour), i32::from(minute), -1);
            let t = libc::mktime(&mut at);
            if t > base && days[(at.tm_wday as usize + 6) % 7] { return u64::try_from(t).ok() }
        }
    }
    None
}

#[cfg(unix)]
extern "C" {
    fn tzset();
}

#[cfg(not(unix))]
pub fn next(after_s: u64, hour: u8, minute: u8, days: &[bool; 7]) -> Option<u64> {
    let today = after_s / 86_400;
    (today..=today + 8).find_map(|day| {
        let t = day * 86_400 + u64::from(hour) * 3600 + u64::from(minute) * 60;
        // The first day of 1970 was a Thursday.
        (t > after_s && days[((day + 3) % 7) as usize]).then_some(t)
    })
}
