//! The values of `java.time` and the constants of other libraries: how they
//! look, compare and hash.

use std::fmt::{self, Display, Formatter};
use std::rc::Rc;

use crate::calendar::{epoch_day, from_epoch_day};
use crate::decimal::ROUNDING_MODES;
use crate::gregorian::Calendar;
use crate::{Class, Text, Zone, ZoneId};

/// Nanoseconds in a second.
pub const SECOND: i64 = 1_000_000_000;

const DAY: i64 = 24 * 60 * 60 * SECOND;

/// The constants of `DayOfWeek`, Monday first.
pub const DAYS: [&str; 7] = [
    "MONDAY",
    "TUESDAY",
    "WEDNESDAY",
    "THURSDAY",
    "FRIDAY",
    "SATURDAY",
    "SUNDAY",
];

/// The constants of `Month`.
pub const MONTHS: [&str; 12] = [
    "JANUARY",
    "FEBRUARY",
    "MARCH",
    "APRIL",
    "MAY",
    "JUNE",
    "JULY",
    "AUGUST",
    "SEPTEMBER",
    "OCTOBER",
    "NOVEMBER",
    "DECEMBER",
];

/// The constants of `ChronoUnit` and their text.
pub const UNITS: [(&str, &str); 16] = [
    ("NANOS", "Nanos"),
    ("MICROS", "Micros"),
    ("MILLIS", "Millis"),
    ("SECONDS", "Seconds"),
    ("MINUTES", "Minutes"),
    ("HOURS", "Hours"),
    ("HALF_DAYS", "HalfDays"),
    ("DAYS", "Days"),
    ("WEEKS", "Weeks"),
    ("MONTHS", "Months"),
    ("YEARS", "Years"),
    ("DECADES", "Decades"),
    ("CENTURIES", "Centuries"),
    ("MILLENNIA", "Millennia"),
    ("ERAS", "Eras"),
    ("FOREVER", "Forever"),
];

/// The constants of `java.util.Locale` that exist here and their text. All of
/// them format numbers and change letters in the same way.
pub const LOCALES: [(&str, &str); 3] = [("ENGLISH", "en"), ("US", "en_US"), ("ROOT", "")];

/// A value of `java.time`, or a constant of another library class.
#[derive(Debug, Clone, PartialEq)]
pub enum Time {
    /// A `LocalDate`.
    Date(Date),
    /// A `LocalTime`, as the nanoseconds since midnight.
    Clock(i64),
    /// A `LocalDateTime`.
    DateTime(Date, i64),
    /// A `Duration` in nanoseconds. Its seconds fit into a `long`.
    Duration(i128),
    Period {
        years: i32,
        /// The months, which can be more than a year.
        months: i32,
        days: i32,
    },
    /// A `DayOfWeek`, where Monday is 0.
    DayOfWeek(u8),
    /// A `Month`, where January is 0.
    Month(u8),
    /// A `ChronoUnit`, by its place in [`UNITS`].
    Unit(u8),
    /// A `RoundingMode`, by its place in [`ROUNDING_MODES`].
    Rounding(u8),
    /// A `Locale`, by its place in [`LOCALES`].
    Locale(u8),
    Formatter(Rc<DateTimeFormatter>),
    /// An `Instant` in nanoseconds since 1970.
    Instant(i128),
    ZoneId(ZoneId),
    Zoned(Rc<ZonedDateTime>),
    /// An `OffsetDateTime`, with the offset in seconds.
    OffsetDateTime(Date, i64, i32),
    /// A `java.util.Date`, as the milliseconds since 1970.
    Moment(i64),
    /// A `java.util.TimeZone`.
    Zone(Rc<Zone>),
    DateFormat(Rc<DateFormat>),
    Calendar(Rc<Calendar>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct DateTimeFormatter {
    /// The pattern, or the name of a constant. No valid pattern is such a name.
    pub pattern: Rc<str>,
    pub zone: Option<ZoneId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ZonedDateTime {
    pub date: Date,
    pub clock: i64,
    /// The offset in seconds, which is one that the zone has at this time.
    pub offset: i32,
    pub zone: ZoneId,
}

/// The nanoseconds since 1970 when a clock with this offset shows a time.
fn instant(date: Date, clock: i64, offset: i32) -> i128 {
    i128::from(epoch_day(date)) * i128::from(DAY) + i128::from(clock)
        - i128::from(offset) * i128::from(SECOND)
}

/// Compares two numbers of nanoseconds the way Java does, which returns the
/// difference within a second.
fn compare_nanos(a: i128, b: i128) -> i32 {
    let second = i128::from(SECOND);
    match a.div_euclid(second).cmp(&b.div_euclid(second)) as i32 {
        0 => (a - b) as i32,
        order => order,
    }
}

fn compare_date_times((a, x): (Date, i64), (b, y): (Date, i64)) -> i32 {
    match a.compare(b) {
        0 => x.cmp(&y) as i32,
        order => order,
    }
}

/// A `java.text.SimpleDateFormat`.
#[derive(Debug, Clone, PartialEq)]
pub struct DateFormat {
    pub pattern: Rc<str>,
    pub zone: Rc<Zone>,
    pub is_lenient: bool,
    /// The start of the 100 years that years of two digits are in, in
    /// milliseconds since 1970.
    pub century: i64,
}

/// A valid date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Date {
    /// `LocalDate.compareTo`, which returns the first difference.
    fn compare(self, other: Self) -> i32 {
        let parts = [
            self.year - other.year,
            i32::from(self.month) - i32::from(other.month),
            i32::from(self.day) - i32::from(other.day),
        ];
        parts.into_iter().find(|part| *part != 0).unwrap_or(0)
    }

    fn java_hash(self) -> i32 {
        let (month, day) = (i32::from(self.month), i32::from(self.day));
        (self.year & !0x7ff) ^ (self.year << 11).wrapping_add((month << 6) + day)
    }
}

impl Display for Date {
    fn fmt(&self, out: &mut Formatter<'_>) -> fmt::Result {
        let sign = match self.year {
            ..0 => "-",
            10_000.. => "+",
            _ => "",
        };
        let year = self.year.unsigned_abs();
        write!(out, "{sign}{year:04}-{:02}-{:02}", self.month, self.day)
    }
}

/// Writes the time of a day the way `LocalTime.toString` does.
fn write_clock(clock: i64, out: &mut Formatter<'_>) -> fmt::Result {
    let (seconds, nano) = (clock / SECOND, clock % SECOND);
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    write!(out, "{hour:02}:{minute:02}")?;
    match (second, nano) {
        (0, 0) => Ok(()),
        (_, 0) => write!(out, ":{second:02}"),
        _ if nano % 1_000_000 == 0 => write!(out, ":{second:02}.{:03}", nano / 1_000_000),
        _ if nano % 1000 == 0 => write!(out, ":{second:02}.{:06}", nano / 1000),
        _ => write!(out, ":{second:02}.{nano:09}"),
    }
}

fn zone_hash(zone: &ZoneId) -> i32 {
    match zone {
        ZoneId::Offset(offset) => *offset,
        ZoneId::Region(zone) => Text::from(&*zone.id).java_hash(),
    }
}

fn write_duration(nanos: i128, out: &mut Formatter<'_>) -> fmt::Result {
    if nanos == 0 {
        return out.write_str("PT0S");
    }
    // Every part has the sign of the whole.
    let (seconds, fraction) = (nanos / i128::from(SECOND), nanos % i128::from(SECOND));
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    out.write_str("PT")?;
    if hours != 0 {
        write!(out, "{hours}H")?;
    }
    if minutes != 0 {
        write!(out, "{minutes}M")?;
    }
    if seconds == 0 && fraction == 0 {
        return Ok(());
    }
    if seconds == 0 && fraction < 0 {
        out.write_str("-")?;
    }
    write!(out, "{seconds}")?;
    if fraction != 0 {
        let digits = format!("{:09}", fraction.unsigned_abs());
        write!(out, ".{}", digits.trim_end_matches('0'))?;
    }
    out.write_str("S")
}

impl Display for Time {
    fn fmt(&self, out: &mut Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Date(date) => date.fmt(out),
            Self::Clock(clock) => write_clock(clock, out),
            Self::DateTime(date, clock) => {
                write!(out, "{date}T")?;
                write_clock(clock, out)
            }
            Self::Duration(nanos) => write_duration(nanos, out),
            Self::Period {
                years: 0,
                months: 0,
                days: 0,
            } => out.write_str("P0D"),
            Self::Period {
                years,
                months,
                days,
            } => {
                out.write_str("P")?;
                for (count, unit) in [(years, 'Y'), (months, 'M'), (days, 'D')] {
                    if count != 0 {
                        write!(out, "{count}{unit}")?;
                    }
                }
                Ok(())
            }
            Self::DayOfWeek(day) => out.write_str(DAYS[usize::from(day)]),
            Self::Month(month) => out.write_str(MONTHS[usize::from(month)]),
            Self::Unit(unit) => out.write_str(UNITS[usize::from(unit)].1),
            Self::Rounding(mode) => out.write_str(ROUNDING_MODES[usize::from(mode)]),
            Self::Locale(locale) => out.write_str(LOCALES[usize::from(locale)].1),
            Self::Instant(nanos) => {
                let day = i128::from(DAY);
                let date = from_epoch_day(nanos.div_euclid(day) as i64);
                let clock = nanos.rem_euclid(day) as i64;
                write!(out, "{date}T")?;
                write_clock(clock, out)?;
                if clock % (60 * SECOND) == 0 {
                    out.write_str(":00")?;
                }
                out.write_str("Z")
            }
            Self::ZoneId(ref zone) => zone.fmt(out),
            Self::Zoned(ref zoned) => {
                let ZonedDateTime {
                    date,
                    clock,
                    offset,
                    ref zone,
                } = **zoned;
                Self::OffsetDateTime(date, clock, offset).fmt(out)?;
                match zone {
                    ZoneId::Offset(_) => Ok(()),
                    ZoneId::Region(_) => write!(out, "[{zone}]"),
                }
            }
            Self::OffsetDateTime(date, clock, offset) => {
                Self::DateTime(date, clock).fmt(out)?;
                ZoneId::Offset(offset).fmt(out)
            }
            // The text of these is not known without more than the value.
            Self::Formatter(_)
            | Self::Moment(_)
            | Self::Zone(_)
            | Self::DateFormat(_)
            | Self::Calendar(_) => out.write_str(self.class().name()),
        }
    }
}

impl Time {
    /// The class of the value.
    pub fn class(&self) -> Class {
        match self {
            Self::Date(_) => Class::LocalDate,
            Self::Clock(_) => Class::LocalTime,
            Self::DateTime(..) => Class::LocalDateTime,
            Self::Duration(_) => Class::Duration,
            Self::Period { .. } => Class::Period,
            Self::DayOfWeek(_) => Class::DayOfWeek,
            Self::Month(_) => Class::Month,
            Self::Unit(_) => Class::ChronoUnit,
            Self::Rounding(_) => Class::RoundingMode,
            Self::Locale(_) => Class::Locale,
            Self::Formatter(_) => Class::DateTimeFormatter,
            Self::Instant(_) => Class::Instant,
            Self::ZoneId(ZoneId::Offset(_)) => Class::ZoneOffset,
            Self::ZoneId(ZoneId::Region(_)) => Class::ZoneRegion,
            Self::Zoned(_) => Class::ZonedDateTime,
            Self::OffsetDateTime(..) => Class::OffsetDateTime,
            Self::Moment(_) => Class::Date,
            Self::Zone(_) => Class::ZoneInfo,
            Self::DateFormat(_) => Class::SimpleDateFormat,
            Self::Calendar(_) => Class::GregorianCalendar,
        }
    }

    /// The nanoseconds since 1970 of a value that knows its place in time.
    pub fn instant(&self) -> Option<i128> {
        match *self {
            Self::Instant(nanos) => Some(nanos),
            Self::Zoned(ref zoned) => Some(instant(zoned.date, zoned.clock, zoned.offset)),
            Self::OffsetDateTime(date, clock, offset) => Some(instant(date, clock, offset)),
            _ => None,
        }
    }

    /// What `compareTo` returns, or `None` for values that have no order.
    pub fn compare(&self, other: &Self) -> Option<i32> {
        let place = |a: u8, b: u8| i32::from(a) - i32::from(b);
        Some(match (self, other) {
            (Self::Date(a), Self::Date(b)) => a.compare(*b),
            (Self::Clock(a), Self::Clock(b)) | (Self::Moment(a), Self::Moment(b)) => {
                a.cmp(b) as i32
            }
            (Self::Calendar(a), Self::Calendar(b)) => a.millis.cmp(&b.millis) as i32,
            (Self::DateTime(a, x), Self::DateTime(b, y)) => compare_date_times((*a, *x), (*b, *y)),
            (Self::Duration(a), Self::Duration(b)) | (Self::Instant(a), Self::Instant(b)) => {
                compare_nanos(*a, *b)
            }
            (Self::ZoneId(ZoneId::Offset(a)), Self::ZoneId(ZoneId::Offset(b))) => b - a,
            (Self::OffsetDateTime(a, x, offset), Self::OffsetDateTime(b, y, other)) => {
                let local = compare_date_times((*a, *x), (*b, *y));
                if offset == other {
                    return Some(local);
                }
                match compare_nanos(instant(*a, *x, *offset), instant(*b, *y, *other)) {
                    0 => local,
                    order => order,
                }
            }
            (Self::Zoned(a), Self::Zoned(b)) => {
                let orders = [
                    compare_nanos(self.instant()?, other.instant()?),
                    compare_date_times((a.date, a.clock), (b.date, b.clock)),
                    Text::from(a.zone.to_string()).java_compare(&Text::from(b.zone.to_string())),
                ];
                orders.into_iter().find(|order| *order != 0).unwrap_or(0)
            }
            (Self::DayOfWeek(a), Self::DayOfWeek(b))
            | (Self::Month(a), Self::Month(b))
            | (Self::Unit(a), Self::Unit(b))
            | (Self::Rounding(a), Self::Rounding(b)) => place(*a, *b),
            _ => return None,
        })
    }

    /// What `hashCode` returns, or `None` for values where that depends on
    /// their place in memory.
    pub(crate) fn java_hash(&self) -> Option<i32> {
        let long = |n: i64| (n ^ ((n as u64) >> 32) as i64) as i32;
        Some(match *self {
            Self::Date(date) => date.java_hash(),
            Self::ZoneId(ref zone) => zone_hash(zone),
            Self::OffsetDateTime(date, clock, offset) => date.java_hash() ^ long(clock) ^ offset,
            Self::Zoned(ref zoned) => {
                let zone = zone_hash(&zoned.zone).rotate_left(3);
                zoned.date.java_hash() ^ long(zoned.clock) ^ zoned.offset ^ zone
            }
            Self::Clock(n) | Self::Moment(n) => long(n),
            Self::DateFormat(ref format) => Text::from(&*format.pattern).java_hash(),
            Self::DateTime(date, clock) => date.java_hash() ^ long(clock),
            Self::Duration(nanos) | Self::Instant(nanos) => {
                let second = i128::from(SECOND);
                let nano = nanos.rem_euclid(second) as i32;
                long(nanos.div_euclid(second) as i64).wrapping_add(nano.wrapping_mul(51))
            }
            Self::Period {
                years,
                months,
                days,
            } => years
                .wrapping_add(months.rotate_left(8))
                .wrapping_add(days.rotate_left(16)),
            Self::Locale(locale) => [3241, 3_118_343, 0][usize::from(locale)],
            Self::DayOfWeek(_)
            | Self::Month(_)
            | Self::Unit(_)
            | Self::Rounding(_)
            | Self::Formatter(_)
            | Self::Zone(_)
            | Self::Calendar(_) => {
                return None;
            }
        })
    }
}
