// SPDX-License-Identifier: MIT
//! Days and months in the phone's language. Weeks start on Monday.

use chrono::{Datelike, NaiveDate};

use crate::lang::tr;

pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const SHORT_DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
// May is as long as its short form, which some languages write in another way.
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May (long)", "June", "July", "August", "September", "October", "November", "December"];

/// 0 is Monday.
pub fn day(n: usize) -> String { tr(DAYS[n % 7]) }
pub fn short_day(n: usize) -> String { tr(SHORT_DAYS[n % 7]) }
/// 0 is January.
pub fn month(n: usize) -> String { tr(MONTHS[n % 12]).trim_end_matches(" (long)").into() }

/// "Friday, 25 December".
pub fn long(d: NaiveDate) -> String {
    tr("{day}, {n} {month}").replace("{day}", &day(d.weekday().num_days_from_monday() as usize)).replace("{n}", &d.day().to_string()).replace("{month}", &month(d.month0() as usize))
}
/// "December 2026".
pub fn month_year(d: NaiveDate) -> String { tr("{month} {year}").replace("{month}", &month(d.month0() as usize)).replace("{year}", &d.year().to_string()) }
/// "25 Dec", and the year when it isn't this one.
pub fn short(d: NaiveDate) -> String {
    let text = format!("{} {}", d.day(), tr(&d.format("%b").to_string()));
    if d.year() == chrono::Local::now().year() { text } else { format!("{text} {}", d.year()) }
}
