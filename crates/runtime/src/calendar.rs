//! Counting with dates.

use std::fmt::{self, Display, Formatter};

use crate::{DAYS, Date, Fault, MONTHS, Offset, Result, Zone};

pub const DAY: i64 = 24 * 60 * 60 * 1000;

/// The first day of the Gregorian calendar in `java.util`, 1582-10-15. Dates
/// before it are those of the Julian calendar there.
pub const CUTOVER: i64 = -141_427;

/// The milliseconds of later days do not fit into a `long`.
pub const MAX_DAY: i64 = 100_000_000_000;

pub fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_of_month(year: i32, month: u8) -> u8 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// A date whose day is the last of the month if the month is shorter.
pub fn clamped(year: i32, month: u8, day: u8) -> Date {
    let day = day.min(days_of_month(year, month));
    Date { year, month, day }
}

/// The days from 1970-01-01 to a date.
pub fn epoch_day(date: Date) -> i64 {
    // Years that start in March have their leap day at the end.
    let month = (i64::from(date.month) + 9) % 12;
    let year = i64::from(date.year) - i64::from(month >= 10);
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
    days + (month * 306 + 5) / 10 + i64::from(date.day) - 1 - 719_468
}

pub fn from_epoch_day(days: i64) -> Date {
    let days = days + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let year = year + era * 400 + i64::from(month >= 10);
    Date {
        year: year as i32,
        month: ((month + 2) % 12 + 1) as u8,
        day: day as u8,
    }
}

/// The day of the week, where Monday is 0.
pub fn day_of_week(date: Date) -> u8 {
    (epoch_day(date) + 3).rem_euclid(7) as u8
}

/// The days from 1970-01-01 to a date of the Julian calendar.
fn julian_day(date: Date) -> i64 {
    let month = (i64::from(date.month) + 9) % 12;
    let year = i64::from(date.year) - i64::from(month >= 10);
    365 * year + year.div_euclid(4) + (month * 306 + 5) / 10 + i64::from(date.day) - 1 - 719_470
}

/// The date of a day for the classes of `java.util`. The year before 1 is 0.
pub fn from_old_day(days: i64) -> Date {
    if days >= CUTOVER {
        return from_epoch_day(days);
    }
    let days = days + 719_470;
    let (era, day) = (days.div_euclid(1461), days.rem_euclid(1461));
    let year = (day - day / 1460) / 365;
    let day = day - 365 * year;
    let month = (5 * day + 2) / 153;
    Date {
        year: (year + era * 4 + i64::from(month >= 10)) as i32,
        month: ((month + 2) % 12 + 1) as u8,
        day: (day - (153 * month + 2) / 5 + 1) as u8,
    }
}

/// The day of a date for the classes of `java.util`, which also take months and days
/// that do not exist. January is 0.
pub fn old_day(year: i64, month: i64, day: i64) -> i64 {
    let first = Date {
        year: (year + month.div_euclid(12)) as i32,
        month: month.rem_euclid(12) as u8 + 1,
        day: 1,
    };
    let days = epoch_day(first) + day - 1;
    if days >= CUTOVER {
        days
    } else {
        julian_day(first) + day - 1
    }
}

pub fn is_near_cutover(day: i64) -> bool {
    (day - CUTOVER).abs() < 15
}

pub(crate) fn too_far() -> Box<Fault> {
    Fault::unsupported("dates this far away")
}

/// A time on a local clock in milliseconds since 1970 for the classes of `java.util`. The
/// time of the day can be more or less than a day.
pub fn local(day: i64, clock: i64) -> Result<i64> {
    // Java counts such hours from a day of the other calendar there.
    if !(0..DAY).contains(&clock) && is_near_cutover(day) {
        return Err(Fault::unsupported("adding hours to days in October 1582"));
    }
    if day.abs() > MAX_DAY {
        return Err(too_far());
    }
    Ok(day * DAY + clock)
}

/// A time in milliseconds since 1970 as the classes of `java.util` show it in a time zone.
#[derive(Debug)]
pub struct OldTime<'a> {
    /// The year before 1 is 0.
    pub date: Date,
    /// The days since 1970-01-01.
    pub day: i64,
    /// The milliseconds since midnight.
    pub clock: i64,
    pub offset: Offset,
    zone: &'a Zone,
}

impl<'a> OldTime<'a> {
    pub fn new(millis: i64, zone: &'a Zone) -> Self {
        let offset = zone.offset_at(millis.div_euclid(1000));
        // Java ends in the year 292278994, so this only changes the last hours of it.
        let local = millis.saturating_add(i64::from(offset.seconds) * 1000);
        let day = local.div_euclid(DAY);
        Self {
            date: from_old_day(day),
            day,
            clock: local.rem_euclid(DAY),
            offset,
            zone,
        }
    }

    pub fn hour(&self) -> i64 {
        self.clock / 3_600_000
    }

    pub fn minute(&self) -> i64 {
        self.clock / 60_000 % 60
    }

    pub fn second(&self) -> i64 {
        self.clock / 1000 % 60
    }

    /// The day of the week, where Sunday is 0.
    pub fn day_of_week(&self) -> usize {
        (self.day + 4).rem_euclid(7) as usize
    }

    /// The year as Java writes it, where 1 is also the year before 1.
    pub fn year_of_era(&self) -> i32 {
        if self.date.year < 1 {
            1 - self.date.year
        } else {
            self.date.year
        }
    }

    /// The text in messages that Java formats, such as `1/31/24, 9:05\u{202f}PM`.
    pub fn short_text(&self) -> String {
        let hour = (self.hour() + 11) % 12 + 1;
        let half = if self.hour() < 12 { "AM" } else { "PM" };
        format!(
            "{}/{}/{:02}, {hour}:{:02}\u{202f}{half}",
            self.date.month,
            self.date.day,
            self.year_of_era() % 100,
            self.minute()
        )
    }

    /// The short name of the time zone.
    pub fn zone_name(&self) -> &'a str {
        &self.zone.names[usize::from(self.offset.is_daylight_saving)]
    }

    /// The short name of the time zone in the text of a date format.
    pub fn zone_name_in_format(&self) -> &'a str {
        self.zone.name_in_format(self.offset)
    }
}

/// `MON` for Monday, but with small letters after the first.
pub fn short_name(name: &str) -> String {
    name[..1].to_owned() + &name[1..3].to_ascii_lowercase()
}

/// Writes what `Date.toString()` returns.
impl Display for OldTime<'_> {
    fn fmt(&self, out: &mut Formatter<'_>) -> fmt::Result {
        let day_name = short_name(DAYS[(self.day_of_week() + 6) % 7]);
        let month = short_name(MONTHS[usize::from(self.date.month) - 1]);
        let (hour, minute, second) = (self.hour(), self.minute(), self.second());
        write!(
            out,
            "{day_name} {month} {:02} {hour:02}:{minute:02}:{second:02} {} {}",
            self.date.day,
            self.zone_name(),
            self.year_of_era()
        )
    }
}
