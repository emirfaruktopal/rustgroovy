//! The classes of `java.time`. Those that know a time zone are in `zoned`.

use std::rc::Rc;

use rustgroovy_runtime::calendar::{
    clamped, day_of_week, days_of_month, epoch_day, from_epoch_day, is_leap,
};
use rustgroovy_runtime::{
    Array, Class, DAYS, Date, DateTimeFormatter, Fault, Host, LOCALES, MONTHS, Object,
    ROUNDING_MODES, Result, SECOND, Text, Time, UNITS, Value, ZoneId, missing_method, to_text,
};

use crate::callback::is_closure;
use crate::time_format::{self, PARSE_ERROR, check_pattern};
use crate::{calendar, date, date_format, zoned};

pub(crate) const MINUTE: i64 = 60 * SECOND;
pub(crate) const HOUR: i64 = 60 * MINUTE;
pub(crate) const DAY: i64 = 24 * HOUR;

// The places of some units in `UNITS`.
pub(crate) const NANOS: u8 = 0;
pub(crate) const MILLIS: u8 = 2;
pub(crate) const SECONDS: u8 = 3;
const HALF_DAYS: u8 = 6;
pub(crate) const DAYS_UNIT: u8 = 7;
const WEEKS: u8 = 8;
const MONTHS_UNIT: u8 = 9;
pub(crate) const YEARS: u8 = 10;
const ERAS: u8 = 14;
const FOREVER: u8 = 15;

/// The nanoseconds of the units up to a day.
const LENGTHS: [i64; 8] = [1, 1000, 1_000_000, SECOND, MINUTE, HOUR, 12 * HOUR, DAY];

/// A part of a date or time, by the names of `ChronoField`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Year,
    YearOfEra,
    Month,
    DayOfMonth,
    DayOfYear,
    DayOfWeek,
    AmPm,
    Hour,
    ClockHour,
    HourOfAmPm,
    ClockHourOfAmPm,
    Minute,
    Second,
    Nano,
}

impl Field {
    pub(crate) const ALL: [Self; 14] = [
        Self::Year,
        Self::YearOfEra,
        Self::Month,
        Self::DayOfMonth,
        Self::DayOfYear,
        Self::DayOfWeek,
        Self::AmPm,
        Self::Hour,
        Self::ClockHour,
        Self::HourOfAmPm,
        Self::ClockHourOfAmPm,
        Self::Minute,
        Self::Second,
        Self::Nano,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Year => "Year",
            Self::YearOfEra => "YearOfEra",
            Self::Month => "MonthOfYear",
            Self::DayOfMonth => "DayOfMonth",
            Self::DayOfYear => "DayOfYear",
            Self::DayOfWeek => "DayOfWeek",
            Self::AmPm => "AmPmOfDay",
            Self::Hour => "HourOfDay",
            Self::ClockHour => "ClockHourOfDay",
            Self::HourOfAmPm => "HourOfAmPm",
            Self::ClockHourOfAmPm => "ClockHourOfAmPm",
            Self::Minute => "MinuteOfHour",
            Self::Second => "SecondOfMinute",
            Self::Nano => "NanoOfSecond",
        }
    }

    pub(crate) fn range(self) -> (i64, i64) {
        match self {
            Self::Year => (-999_999_999, 999_999_999),
            Self::YearOfEra => (1, 1_000_000_000),
            Self::Month | Self::ClockHourOfAmPm => (1, 12),
            Self::DayOfMonth => (1, 31),
            Self::DayOfYear => (1, 366),
            Self::DayOfWeek => (1, 7),
            Self::AmPm => (0, 1),
            Self::Hour => (0, 23),
            Self::ClockHour => (1, 24),
            Self::HourOfAmPm => (0, 11),
            Self::Minute | Self::Second => (0, 59),
            Self::Nano => (0, SECOND - 1),
        }
    }

    pub(crate) fn is_of_time(self) -> bool {
        self as usize >= Self::AmPm as usize
    }

    /// The value if it is valid for some date or time.
    pub(crate) fn check(self, value: i64) -> Result<i64> {
        let (min, max) = self.range();
        let range = match self {
            Self::DayOfMonth => "1 - 28/31".to_owned(),
            Self::DayOfYear => "1 - 365/366".to_owned(),
            Self::YearOfEra => "1 - 999999999/1000000000".to_owned(),
            _ => format!("{min} - {max}"),
        };
        check(self.name(), (min, max), &range, value)
    }
}

fn check(name: &str, (min, max): (i64, i64), range: &str, value: i64) -> Result<i64> {
    if (min..=max).contains(&value) {
        return Ok(value);
    }
    Err(date_error(format!(
        "Invalid value for {name} (valid values {range}): {value}"
    )))
}

pub(crate) fn date_error(message: impl Into<String>) -> Box<Fault> {
    Fault::exception("java.time.DateTimeException", message)
}

pub(crate) fn unsupported_type(message: String) -> Box<Fault> {
    Fault::exception(
        "java.time.temporal.UnsupportedTemporalTypeException",
        message,
    )
}

pub(crate) fn unsupported_unit(unit: u8) -> Box<Fault> {
    unsupported_type(format!("Unsupported unit: {}", Time::Unit(unit)))
}

fn arithmetic(message: impl Into<String>) -> Box<Fault> {
    Fault::exception("java.lang.ArithmeticException", message)
}

pub(crate) fn long(value: i128) -> Result<i64> {
    i64::try_from(value).map_err(|_| arithmetic("long overflow"))
}

/// An `int`. All these come from fewer than 63 bits.
fn int(value: i64) -> Result<i32> {
    i32::try_from(value).map_err(|_| arithmetic("integer overflow"))
}

/// `LocalDate.of(year, month, day)`
pub(crate) fn new_date(year: i64, month: i64, day: i64) -> Result<Date> {
    let year = Field::Year.check(year)? as i32;
    let month = Field::Month.check(month)? as u8;
    let day = Field::DayOfMonth.check(day)? as u8;
    if day > days_of_month(year, month) {
        return Err(date_error(if day == 29 {
            format!("Invalid date 'February 29' as '{year}' is not a leap year")
        } else {
            let month = MONTHS[usize::from(month) - 1];
            format!("Invalid date '{month} {day}'")
        }));
    }
    Ok(Date { year, month, day })
}

/// `LocalDate.ofYearDay(year, day)`
pub(crate) fn year_day(year: i64, day: i64) -> Result<Date> {
    let year = Field::Year.check(year)? as i32;
    let day = Field::DayOfYear.check(day)?;
    if day == 366 && !is_leap(year) {
        return Err(date_error(format!(
            "Invalid date 'DayOfYear 366' as '{year}' is not a leap year"
        )));
    }
    let first = clamped(year, 1, 1);
    Ok(from_epoch_day(epoch_day(first) + day - 1))
}

/// `LocalDate.ofEpochDay(days)`
pub(crate) fn of_epoch_day(days: i64) -> Result<Date> {
    let limits = (-365_243_219_162, 365_241_780_471);
    let range = format!("{} - {}", limits.0, limits.1);
    check("EpochDay", limits, &range, days).map(from_epoch_day)
}

/// The months since the year 0.
fn month_number(date: Date) -> i64 {
    i64::from(date.year) * 12 + i64::from(date.month) - 1
}

pub(crate) fn new_clock(hour: i64, minute: i64, second: i64, nano: i64) -> Result<i64> {
    Ok(Field::Hour.check(hour)? * HOUR
        + Field::Minute.check(minute)? * MINUTE
        + Field::Second.check(second)? * SECOND
        + Field::Nano.check(nano)?)
}

/// `value.get(field)`, or `None` if the value has no such field.
pub(crate) fn get(value: &Time, field: Field) -> Option<i64> {
    if let (Time::Instant(nanos), Field::Nano) = (value, field) {
        return Some(nanos.rem_euclid(SECOND.into()) as i64);
    }
    let (date, clock) = parts(value);
    if field.is_of_time() {
        let clock = clock?;
        let hour = clock / HOUR;
        return Some(match field {
            Field::AmPm => hour / 12,
            Field::Hour => hour,
            Field::ClockHour => (hour + 23) % 24 + 1,
            Field::HourOfAmPm => hour % 12,
            Field::ClockHourOfAmPm => (hour + 11) % 12 + 1,
            Field::Minute => clock / MINUTE % 60,
            Field::Second => clock / SECOND % 60,
            _ => clock % SECOND,
        });
    }
    let date = date?;
    Some(match field {
        Field::YearOfEra if date.year < 1 => 1 - i64::from(date.year),
        Field::Year | Field::YearOfEra => date.year.into(),
        Field::Month => date.month.into(),
        Field::DayOfMonth => date.day.into(),
        Field::DayOfWeek => i64::from(day_of_week(date)) + 1,
        _ => epoch_day(date) - epoch_day(clamped(date.year, 1, 1)) + 1,
    })
}

/// `value.with(field, new)` for the fields that have a method for it.
fn with(value: &Time, field: Field, new: i64) -> Result<Time> {
    let new = field.check(new)?;
    let (date, clock) = parts(value);
    if let (Some(clock), true) = (clock, field.is_of_time()) {
        let unit = match field {
            Field::Hour => HOUR,
            Field::Minute => MINUTE,
            Field::Second => SECOND,
            _ => 1,
        };
        let old = get(value, field).unwrap_or(0);
        return Ok(join(date, Some(clock + (new - old) * unit)));
    }
    let Some(old) = date else {
        return Ok(value.clone());
    };
    let date = match field {
        Field::Year => clamped(new as i32, old.month, old.day),
        Field::Month => clamped(old.year, new as u8, old.day),
        Field::DayOfMonth => new_date(old.year.into(), old.month.into(), new)?,
        Field::DayOfWeek => plus_days(old, new - i64::from(day_of_week(old)) - 1)?,
        _ => year_day(old.year.into(), new)?,
    };
    Ok(join(Some(date), clock))
}

/// The date and the time of day of a value.
fn parts(value: &Time) -> (Option<Date>, Option<i64>) {
    match *value {
        Time::Date(date) => (Some(date), None),
        Time::Clock(clock) => (None, Some(clock)),
        Time::DateTime(date, clock) => (Some(date), Some(clock)),
        _ => zoned::local(value).unzip(),
    }
}

/// Whether a value is a `java.time.temporal.Temporal`.
pub(crate) fn is_temporal(value: &Time) -> bool {
    parts(value) != (None, None) || matches!(value, Time::Instant(_))
}

fn is_local(value: &Time) -> bool {
    matches!(value, Time::Date(_) | Time::Clock(_) | Time::DateTime(..))
}

/// The opposite of [`parts`].
fn join(date: Option<Date>, clock: Option<i64>) -> Time {
    match (date, clock) {
        (Some(date), Some(clock)) => Time::DateTime(date, clock),
        (Some(date), None) => Time::Date(date),
        (None, clock) => Time::Clock(clock.unwrap_or(0)),
    }
}

fn plus_days(date: Date, days: i64) -> Result<Date> {
    let day = i64::from(date.day).wrapping_add(days);
    if (1..=59).contains(&day) {
        // Java fails with the year here, and with the number of the day below.
        let next = from_epoch_day(epoch_day(date) + days);
        Field::Year.check(next.year.into())?;
        return Ok(next);
    }
    of_epoch_day(long(i128::from(epoch_day(date)) + i128::from(days))?)
}

fn plus_months(date: Date, months: i64) -> Result<Date> {
    let month = month_number(date).wrapping_add(months);
    let year = Field::Year.check(month.div_euclid(12))?;
    let month = month.rem_euclid(12) + 1;
    Ok(clamped(year as i32, month as u8, date.day))
}

/// `value.plus(count, unit)` for dates and times.
pub(crate) fn plus(value: &Time, count: i64, unit: u8) -> Result<Time> {
    if !is_local(value) {
        return zoned::plus(value, count, unit);
    }
    let (date, clock) = parts(value);
    if unit < DAYS_UNIT {
        let Some(clock) = clock else {
            return Err(unsupported_unit(unit));
        };
        let length = LENGTHS[usize::from(unit)];
        let (date, count) = match (date, unit) {
            (Some(date), 1 | 2 | HALF_DAYS) => {
                // Java adds these days first, and takes 256 half days for one.
                let in_a_day = if unit == HALF_DAYS { 256 } else { DAY / length };
                let date = plus_days(date, count / in_a_day)?;
                (Some(date), count % in_a_day)
            }
            _ => (date, count),
        };
        let total = i128::from(clock) + i128::from(count) * i128::from(length);
        let day = i128::from(DAY);
        let days = total.div_euclid(day) as i64;
        let date = date.map(|date| plus_days(date, days)).transpose()?;
        return Ok(join(date, Some(total.rem_euclid(day) as i64)));
    }
    let Some(date) = date else {
        return Err(unsupported_unit(unit));
    };
    let years = |factor: i128| -> Result<Date> {
        let count = long(i128::from(count) * factor)?;
        let year = Field::Year.check(i64::from(date.year).wrapping_add(count))?;
        Ok(clamped(year as i32, date.month, date.day))
    };
    let date = match unit {
        DAYS_UNIT => plus_days(date, count)?,
        WEEKS => plus_days(date, long(i128::from(count) * 7)?)?,
        MONTHS_UNIT => plus_months(date, count)?,
        YEARS => years(1)?,
        11 => years(10)?,
        12 => years(100)?,
        13 => years(1000)?,
        FOREVER => return Err(unsupported_unit(unit)),
        _ => return Err(Fault::unsupported("adding eras to a date")),
    };
    Ok(join(Some(date), clock))
}

pub(crate) fn minus(value: &Time, count: i64, unit: u8) -> Result<Time> {
    let moved = plus(value, count.saturating_neg(), unit)?;
    if count == i64::MIN {
        // Its opposite is one more than a `long` can hold.
        return plus(&moved, 1, unit);
    }
    Ok(moved)
}

/// `value.plus(amount)` or `minus` for dates and times, where the amount is a
/// `Duration` or a `Period`.
pub(crate) fn plus_amount(value: &Time, amount: &Time, add: bool) -> Result<Time> {
    let step = if add { plus } else { minus };
    let steps = match *amount {
        Time::Duration(nanos) => {
            let second = i128::from(SECOND);
            let (seconds, nanos) = (nanos.div_euclid(second), nanos.rem_euclid(second));
            [(seconds as i64, SECONDS), (nanos as i64, NANOS)]
        }
        Time::Period {
            years,
            months,
            days,
        } => {
            let (years, months) = (i64::from(years), i64::from(months));
            // A time of day names the unit in its message.
            let first = match months {
                0 => (years, YEARS),
                _ => (years * 12 + months, MONTHS_UNIT),
            };
            [first, (days.into(), DAYS_UNIT)]
        }
        _ => return Ok(value.clone()),
    };
    let mut value = value.clone();
    for (count, unit) in steps {
        if count != 0 {
            value = step(&value, count, unit)?;
        }
    }
    Ok(value)
}

/// Converts the end of a span to the class of its start.
fn end_like(start: &Time, end: &Time) -> Result<Time> {
    let (date, clock) = parts(end);
    let found = match start {
        Time::Date(_) => date.map(Time::Date),
        Time::Clock(_) => clock.map(Time::Clock),
        _ => date
            .zip(clock)
            .map(|(date, clock)| Time::DateTime(date, clock)),
    };
    found.ok_or_else(|| unable_to_obtain(start.class(), end))
}

pub(crate) fn unable_to_obtain(class: Class, value: &Time) -> Box<Fault> {
    date_error(format!(
        "Unable to obtain {} from TemporalAccessor: {value} of type {}",
        class.simple_name(),
        value.class().name()
    ))
}

/// The nanoseconds from one value to another one of the same class.
fn nanos_between(start: &Time, end: &Time) -> i128 {
    let total = |value: &Time| {
        let (date, clock) = parts(value);
        i128::from(date.map_or(0, epoch_day)) * i128::from(DAY) + i128::from(clock.unwrap_or(0))
    };
    total(end) - total(start)
}

/// `start.until(end, unit)`
pub(crate) fn until(start: &Time, end: &Time, unit: u8) -> Result<i64> {
    if !is_local(start) {
        return zoned::until(start, end, unit);
    }
    let nanos = nanos_between(start, &end_like(start, end)?);
    match (unit, parts(start)) {
        (..DAYS_UNIT, (_, Some(_))) | (DAYS_UNIT | WEEKS, (Some(_), _)) => {
            long(nanos / unit_length(unit))
        }
        (MONTHS_UNIT..FOREVER, (Some(first), _)) => {
            // Java compares dates that are whole days apart, which can make it a
            // month less than the times of day would.
            let last = from_epoch_day(epoch_day(first) + (nanos / i128::from(DAY)) as i64);
            let months = whole_months(first, last);
            Ok(match unit {
                MONTHS_UNIT => months,
                ERAS => i64::from(last.year > 0) - i64::from(first.year > 0),
                _ => months / (12 * 10_i64.pow(u32::from(unit - YEARS))),
            })
        }
        _ => Err(unsupported_unit(unit)),
    }
}

/// The months that fit between two dates, negative if the end is earlier.
fn whole_months(start: Date, end: Date) -> i64 {
    let months = month_number(end) - month_number(start);
    if months > 0 && end.day < start.day {
        months - 1
    } else if months < 0 && end.day > start.day {
        months + 1
    } else {
        months
    }
}

/// `Period.between(start, end)`
fn period_between(start: Date, end: Date) -> Result<Time> {
    let months = whole_months(start, end);
    let near = plus_months(start, months)?;
    let mut days = epoch_day(end) - epoch_day(near);
    if months < 0 {
        // Going back, Java also counts the days that the shorter month lacks.
        days -= i64::from(start.day - near.day);
    }
    period(months / 12, months % 12, days)
}

/// `Duration.between(start, end)`
fn duration_between(start: &Time, end: &Time) -> Result<Time> {
    if !is_local(start) {
        return duration(zoned::nanos_between(start, end)?);
    }
    let end = end_like(start, end)?;
    if let Time::Date(_) = start {
        return Err(unsupported_unit(SECONDS));
    }
    duration(nanos_between(start, &end))
}

fn duration(nanos: i128) -> Result<Time> {
    long(nanos.div_euclid(SECOND.into()))?;
    Ok(Time::Duration(nanos))
}

/// `duration.plus(count, unit)`
fn plus_units(nanos: i128, count: i64, unit: u8) -> Result<Time> {
    let Some(length) = LENGTHS.get(usize::from(unit)) else {
        return Err(unsupported_type(
            "Unit must not have an estimated duration".into(),
        ));
    };
    let added = i128::from(count) * i128::from(*length);
    duration(added)?;
    duration(nanos + added)
}

fn period(years: i64, months: i64, days: i64) -> Result<Time> {
    Ok(Time::Period {
        years: int(years)?,
        months: int(months)?,
        days: int(days)?,
    })
}

/// `unit.getDuration()`
pub(crate) fn unit_length(unit: u8) -> i128 {
    const YEAR: i64 = 31_556_952;
    let seconds = match unit {
        0..=7 => return LENGTHS[usize::from(unit)].into(),
        8 => 7 * 86_400,
        9 => YEAR / 12,
        10 => YEAR,
        11 => YEAR * 10,
        12 => YEAR * 100,
        13 => YEAR * 1000,
        14 => YEAR * 1_000_000_000,
        _ => return i128::from(i64::MAX) * i128::from(SECOND) + i128::from(SECOND - 1),
    };
    i128::from(seconds) * i128::from(SECOND)
}

/// The part of the nanoseconds that `truncatedTo` keeps.
pub(crate) fn truncated(nanos: i128, unit: u8) -> Result<i128> {
    match LENGTHS.get(usize::from(unit)) {
        Some(length) => Ok(nanos - nanos % i128::from(*length)),
        None => Err(unsupported_type(
            "Unit is too large to be used for truncation".into(),
        )),
    }
}

/// An argument, as far as methods of `java.time` care.
pub(crate) enum Arg {
    Null,
    Int(i32),
    Long(i64),
    Boolean(bool),
    Time(Time),
    Text(Text),
    Other,
}

impl Arg {
    fn new(host: &mut dyn Host, value: Value) -> Result<Self> {
        Ok(match value {
            Value::Null => Self::Null,
            Value::Byte(n) => Self::Int(n.into()),
            Value::Short(n) => Self::Int(n.into()),
            Value::Integer(n) => Self::Int(n),
            Value::Long(n) => Self::Long(n),
            Value::Boolean(value) => Self::Boolean(value),
            _ if value.is_text(host.heap()) => Self::Text(to_text(host, value)?),
            _ => match host.object(value) {
                Some(Object::Time(time)) => Self::Time(time.clone()),
                _ => Self::Other,
            },
        })
    }

    pub(crate) fn all(host: &mut dyn Host, values: &[Value]) -> Result<Vec<Self>> {
        let values = values.iter();
        values.map(|value| Self::new(host, *value)).collect()
    }

    pub(crate) fn int(&self) -> Option<i32> {
        match self {
            Self::Int(n) => Some(*n),
            _ => None,
        }
    }

    pub(crate) fn long(&self) -> Option<i64> {
        match self {
            Self::Int(n) => Some((*n).into()),
            Self::Long(n) => Some(*n),
            _ => None,
        }
    }

    /// A `DateTimeFormatter`, or the one for a text with its pattern.
    pub(crate) fn formatter(&self) -> Result<Option<Rc<DateTimeFormatter>>> {
        Ok(match self {
            Self::Time(Time::Formatter(formatter)) => Some(formatter.clone()),
            Self::Text(pattern) => {
                let pattern = pattern.to_output();
                check_pattern(&pattern)?;
                Some(Rc::new(DateTimeFormatter {
                    pattern: pattern.into(),
                    zone: None,
                }))
            }
            _ => None,
        })
    }
}

/// What a method returns.
pub(crate) enum Found {
    Null,
    Value(Value),
    Time(Time),
    Int(i32),
    Long(i64),
    Boolean(bool),
    Text(String),
}

impl Found {
    pub(crate) fn into_value(self, host: &mut dyn Host) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Value(value) => value,
            Self::Time(time) => host.heap_mut().allocate(Object::Time(time)),
            Self::Int(n) => Value::Integer(n),
            Self::Long(n) => Value::Long(n),
            Self::Boolean(value) => Value::Boolean(value),
            Self::Text(text) => host.string(text),
        }
    }
}

/// Calls a method of a value, or returns `None` if there is none that works
/// differently from other values.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    let Some(Object::Time(time)) = host.object(receiver) else {
        return Ok(None);
    };
    let time = time.clone();
    if let ("upto" | "downto", [end, unit @ .., closure]) = (name, args)
        && is_closure(host, *closure)
        && let Some(done) = count_to(host, &time, *end, unit, *closure, name == "upto")?
    {
        return Ok(done.then_some(Value::Null));
    }
    if let ("is", [other]) = (name, args)
        && let Some(Object::Time(other)) = host.object(*other)
        && receiver != args[0]
        && time == *other
    {
        let is_shared =
            matches!((&time, other), (Time::Zone(a), Time::Zone(b)) if Rc::ptr_eq(a, b));
        // Constants are the same object, and some other values too.
        return if time.class().is_enum() {
            Ok(Some(Value::Boolean(true)))
        } else if date_format::is_old(time.class()) && !is_shared {
            Ok(Some(Value::Boolean(false)))
        } else {
            host.unsupported("`is` for equal dates and times")
        };
    }
    let given = Arg::all(host, args)?;
    let found = match &time {
        _ if name == "toDate" && args.is_empty() && parts(&time) != (None, None) => {
            date::from_time(host, &time)?
        }
        Time::Date(_) | Time::Clock(_) | Time::DateTime(..) => call_temporal(&time, name, &given)?,
        Time::Instant(_) | Time::Zoned(_) | Time::OffsetDateTime(..) => {
            zoned::call(&time, name, &given)?
        }
        Time::ZoneId(zone) => zoned::call_zone(zone, name, &given)?,
        Time::Duration(nanos) => call_duration(*nanos, name, &given)?,
        Time::Period {
            years,
            months,
            days,
        } => call_period([*years, *months, *days], name, &given)?,
        Time::DayOfWeek(place) | Time::Month(place) | Time::Unit(place) | Time::Rounding(place) => {
            call_constant(&time, *place, name, &given)?
        }
        Time::Locale(_) => None,
        Time::Moment(millis) => date::call(host, receiver, *millis, name, &given, args)?,
        Time::Zone(zone) => date::call_zone(zone, name, &given)?,
        Time::Calendar(old) => calendar::call(host, receiver, old, name, &given, args)?,
        Time::DateFormat(format) => date_format::call(host, receiver, format, name, &given)?,
        Time::Formatter(formatter) => call_formatter(formatter, name, &given)?,
    };
    let found = match (found, name, &given[..]) {
        (Some(found), ..) => Some(found),
        (None, "compareTo", [Arg::Time(other)]) => time.compare(other).map(Found::Int),
        _ => None,
    };
    if let Some(found) = found {
        return Ok(Some(found.into_value(host)));
    }
    // Operators would call these methods again.
    let is_operator = crate::operator(name).is_some()
        || matches!(name, "next" | "previous" | "negative" | "positive");
    if is_operator {
        return Err(missing_method(host, receiver, name, args));
    }
    Ok(None)
}

fn call_formatter(
    formatter: &DateTimeFormatter,
    name: &str,
    args: &[Arg],
) -> Result<Option<Found>> {
    let zone = formatter.zone.as_ref();
    Ok(Some(match (name, args) {
        ("format", [Arg::Time(value)]) if is_temporal(value) => {
            Found::Text(time_format::format(value, &formatter.pattern, zone)?)
        }
        ("getZone", []) => zone.map_or(Found::Null, |zone| Found::Time(Time::ZoneId(zone.clone()))),
        ("withZone", [new @ (Arg::Null | Arg::Time(Time::ZoneId(_)))]) => {
            let zone = match new {
                Arg::Time(Time::ZoneId(zone)) => Some(zone.clone()),
                _ => None,
            };
            Found::Time(Time::Formatter(Rc::new(DateTimeFormatter {
                pattern: formatter.pattern.clone(),
                zone,
            })))
        }
        _ => return Ok(None),
    }))
}

/// `value.plusDays(n)` and the like: whether it adds, and the unit.
pub(crate) fn unit_method(name: &str) -> Option<(bool, u8)> {
    let (add, unit) = match name.strip_prefix("plus") {
        Some(unit) => (true, unit),
        None => (false, name.strip_prefix("minus")?),
    };
    let place = UNITS.iter().position(|(_, text)| *text == unit)?;
    Some((add, place as u8))
}

/// `LocalDate`, `LocalTime` and `LocalDateTime`
pub(crate) fn call_temporal(value: &Time, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let (date, clock) = parts(value);
    let day_unit = if clock.is_some() { SECONDS } else { DAYS_UNIT };
    if let (Some((add, unit)), [count]) = (unit_method(name), args)
        && let Some(count) = count.long()
    {
        let known = match unit {
            NANOS | SECONDS..=5 => clock.is_some(),
            DAYS_UNIT..=YEARS => date.is_some(),
            _ => false,
        };
        if !known {
            return Ok(None);
        }
        let step = if add { plus } else { minus };
        return step(value, count, unit).map(|time| Some(Found::Time(time)));
    }
    let getter = match name {
        "getYear" | "withYear" => Some(Field::Year),
        "getMonthValue" | "withMonth" => Some(Field::Month),
        "getDayOfMonth" | "withDayOfMonth" => Some(Field::DayOfMonth),
        "getDayOfYear" | "withDayOfYear" => Some(Field::DayOfYear),
        "getHour" | "withHour" => Some(Field::Hour),
        "getMinute" | "withMinute" => Some(Field::Minute),
        "getSecond" | "withSecond" => Some(Field::Second),
        "getNano" | "withNano" => Some(Field::Nano),
        _ => None,
    };
    if let Some((field, old)) = getter.and_then(|field| Some((field, get(value, field)?))) {
        return Ok(match args {
            [] if name.starts_with("get") => Some(Found::Int(old as i32)),
            [new] if name.starts_with("with") && new.int().is_some() => {
                let new = new.int().unwrap_or(0).into();
                Some(Found::Time(with(value, field, new)?))
            }
            _ => None,
        });
    }
    let same = |other: &Time| std::mem::discriminant(other) == std::mem::discriminant(value);
    let format = |pattern: &str, zone: Option<&ZoneId>| {
        time_format::format(value, pattern, zone).map(Found::Text)
    };
    let time = match (name, args) {
        ("plus" | "minus", [count]) if let Some(count) = count.long() => {
            let step = if name == "plus" { plus } else { minus };
            step(value, count, day_unit)?
        }
        ("plus" | "minus", [count, Arg::Time(Time::Unit(unit))])
            if let Some(count) = count.long() =>
        {
            let step = if name == "plus" { plus } else { minus };
            step(value, count, *unit)?
        }
        ("plus" | "minus", [Arg::Time(amount @ (Time::Duration(_) | Time::Period { .. }))]) => {
            plus_amount(value, amount, name == "plus")?
        }
        ("minus", [Arg::Time(other @ Time::Date(_))]) if same(other) => {
            return until(other, value, DAYS_UNIT).map(|days| Some(Found::Long(days)));
        }
        ("next", []) => plus(value, 1, day_unit)?,
        ("previous", []) => plus(value, -1, day_unit)?,
        ("with", [Arg::Time(Time::Date(date))]) if parts(value).0.is_some() => {
            join(Some(*date), clock)
        }
        ("with", [Arg::Time(Time::Clock(clock))]) if parts(value).1.is_some() => {
            join(date, Some(*clock))
        }
        ("with", [Arg::Time(Time::DayOfWeek(day))]) if date.is_some() => {
            with(value, Field::DayOfWeek, i64::from(*day) + 1)?
        }
        ("with", [Arg::Time(Time::Month(month))]) if date.is_some() => {
            with(value, Field::Month, i64::from(*month) + 1)?
        }
        ("truncatedTo", [Arg::Time(Time::Unit(unit))]) if let Some(clock) = clock => {
            join(date, Some(truncated(clock.into(), *unit)? as i64))
        }
        ("rightShift", [Arg::Time(other)]) if is_temporal(other) => match (value, other) {
            (Time::Date(start), Time::Date(end)) => period_between(*start, *end)?,
            _ if same(other) => duration_between(value, other)?,
            _ => return Err(different_classes()),
        },
        ("until", [Arg::Time(end), Arg::Time(Time::Unit(unit))]) if is_temporal(end) => {
            return until(value, end, *unit).map(|count| Some(Found::Long(count)));
        }
        ("isBefore" | "isAfter" | "isEqual", [Arg::Time(other)])
            if same(other) && (name != "isEqual" || date.is_some()) =>
        {
            let order = value.compare(other).unwrap_or(0);
            return Ok(Some(Found::Boolean(match name {
                "isBefore" => order < 0,
                "isAfter" => order > 0,
                _ => order == 0,
            })));
        }
        ("format", [formatter]) if let Some(formatter) = formatter.formatter()? => {
            return format(&formatter.pattern, formatter.zone.as_ref()).map(Some);
        }
        ("getDateString", []) if date.is_some() => return format("ISO_LOCAL_DATE", None).map(Some),
        ("getTimeString", []) if clock.is_some() => {
            return format("ISO_LOCAL_TIME", None).map(Some);
        }
        ("with", [Arg::Time(new @ Time::DateTime(..))]) if same(new) => new.clone(),
        _ => {
            return Ok(match call_date_or_clock(value, name, args)? {
                None => zoned::call_local(value, name, args)?,
                found => found,
            });
        }
    };
    Ok(Some(Found::Time(time)))
}

/// The methods that only some of the dates and times have.
fn call_date_or_clock(value: &Time, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let (date, clock) = parts(value);
    if let Some(date) = date {
        match (name, args) {
            ("getMonth", []) => return Ok(Some(Found::Time(Time::Month(date.month - 1)))),
            ("getDayOfWeek", []) => {
                return Ok(Some(Found::Time(Time::DayOfWeek(day_of_week(date)))));
            }
            _ => {}
        }
    }
    let ints: Option<Vec<i64>> = args.iter().map(|arg| arg.int().map(i64::from)).collect();
    let ints = ints.as_deref();
    Ok(Some(match (value, name, args) {
        (Time::Date(date), "toEpochDay", []) => Found::Long(epoch_day(*date)),
        (Time::Date(date), "isLeapYear", []) => Found::Boolean(is_leap(date.year)),
        (Time::Date(date), "lengthOfMonth", []) => {
            Found::Int(days_of_month(date.year, date.month).into())
        }
        (Time::Date(date), "lengthOfYear", []) => Found::Int(365 + i32::from(is_leap(date.year))),
        (Time::Date(date), "atStartOfDay", []) => Found::Time(Time::DateTime(*date, 0)),
        (Time::Date(date), "until", [Arg::Time(Time::Date(end))]) => {
            Found::Time(period_between(*date, *end)?)
        }
        (Time::Date(date), "atTime" | "leftShift", [Arg::Time(Time::Clock(clock))])
        | (Time::Clock(clock), "atDate" | "leftShift", [Arg::Time(Time::Date(date))]) => {
            Found::Time(Time::DateTime(*date, *clock))
        }
        (Time::Date(date), "atTime", [_, _, ..]) => {
            let Some((clock, [])) = ints.map(split_clock).transpose()?.flatten() else {
                return Ok(None);
            };
            Found::Time(Time::DateTime(*date, clock))
        }
        (Time::Clock(clock), "toNanoOfDay", []) => Found::Long(*clock),
        (Time::Clock(clock), "toSecondOfDay", []) => Found::Int((clock / SECOND) as i32),
        (Time::DateTime(date, _), "toLocalDate", []) => Found::Time(Time::Date(*date)),
        (Time::DateTime(_, clock), "toLocalTime", []) => Found::Time(Time::Clock(*clock)),
        (Time::DateTime(..), "getDateTimeString", []) => {
            Found::Text(time_format::format(value, "ISO_LOCAL_DATE_TIME", None)?)
        }
        (_, "clearTime", []) if date.is_some() && clock.is_some() => {
            Found::Time(join(date, Some(0)))
        }
        _ => return Ok(None),
    }))
}

/// The time from an hour, a minute and maybe a second and nanosecond, and the
/// rest of the numbers. `None` if they are too few.
fn split_clock(numbers: &[i64]) -> Result<Option<(i64, &[i64])>> {
    let &[hour, minute, ref rest @ ..] = numbers else {
        return Ok(None);
    };
    let second = rest.first().copied().unwrap_or(0);
    let nano = rest.get(1).copied().unwrap_or(0);
    let clock = new_clock(hour, minute, second, nano)?;
    Ok(Some((clock, rest.get(2..).unwrap_or(&[]))))
}

pub(crate) fn different_classes() -> Box<Fault> {
    Fault::exception(
        "groovy.lang.GroovyRuntimeException",
        "Temporal arguments must be of the same type.",
    )
}

/// `start.upto(end) { ... }` and `downto`. Returns `None` for other arguments.
fn count_to(
    host: &mut dyn Host,
    start: &Time,
    end: Value,
    unit: &[Value],
    closure: Value,
    up: bool,
) -> Result<Option<bool>> {
    let (Some(Object::Time(to)), true) = (host.object(end), is_temporal(start)) else {
        return Ok(None);
    };
    let to = to.clone();
    let unit = match unit {
        [] if let Time::Date(_) = start => DAYS_UNIT,
        [] => SECONDS,
        [unit] if let Some(Object::Time(Time::Unit(unit))) = host.object(*unit) => *unit,
        _ => return Ok(None),
    };
    if !is_temporal(&to) {
        return Ok(None);
    }
    // Whether a value is the end or before it.
    let reaches = |value: &Time| {
        let order = to.compare(value)?;
        Some(if up { order >= 0 } else { order <= 0 })
    };
    let Some(is_valid) = reaches(start) else {
        return Err(different_classes());
    };
    if !is_valid {
        let (name, side) = if up {
            ("upto", "earlier")
        } else {
            ("downto", "later")
        };
        return Err(Fault::exception(
            "groovy.lang.GroovyRuntimeException",
            format!(
                "The argument ({to}) to {name}() cannot be {side} than the value ({start}) it's \
                 called on."
            ),
        ));
    }
    let mut current = start.clone();
    while reaches(&current) == Some(true) {
        let item = host.heap_mut().allocate(Object::Time(current.clone()));
        host.call(closure, &[item])?;
        current = plus(&current, if up { 1 } else { -1 }, unit)?;
    }
    Ok(Some(true))
}

fn call_duration(nanos: i128, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let second = i128::from(SECOND);
    let (seconds, nano) = (nanos.div_euclid(second), nanos.rem_euclid(second));
    if let (Some((add, unit)), [count]) = (unit_method(name), args)
        && let Some(count) = count.long()
    {
        if !matches!(unit, 0 | 2..=5 | 7) {
            return Ok(None);
        }
        let added = match (add, count.checked_neg()) {
            (true, _) => count,
            (false, Some(count)) => count,
            (false, None) => return Err(Fault::unsupported("subtracting this many units")),
        };
        return plus_units(nanos, added, unit).map(|time| Some(Found::Time(time)));
    }
    let time = match (name, args) {
        ("plus" | "minus", [Arg::Time(Time::Duration(other))]) => duration(if name == "plus" {
            nanos + other
        } else {
            nanos - other
        })?,
        ("plus" | "minus", [count]) if let Some(count) = count.long() => {
            let count = i128::from(count) * second;
            duration(if name == "plus" {
                nanos + count
            } else {
                nanos - count
            })?
        }
        ("plus", [count, Arg::Time(Time::Unit(unit))]) if let Some(count) = count.long() => {
            plus_units(nanos, count, *unit)?
        }
        ("next", []) => duration(nanos + second)?,
        ("previous", []) => duration(nanos - second)?,
        ("multipliedBy" | "multiply", [factor]) if let Some(factor) = factor.long() => {
            multiplied(nanos, factor)?
        }
        ("negated" | "negative", []) => multiplied(nanos, -1)?,
        ("abs" | "positive", []) if nanos < 0 => multiplied(nanos, -1)?,
        ("abs" | "positive", []) => Time::Duration(nanos),
        ("dividedBy" | "div", [divisor]) if let Some(divisor) = divisor.long() => {
            if divisor == 0 {
                return Err(arithmetic("Cannot divide by zero"));
            }
            duration(nanos / i128::from(divisor))?
        }
        ("truncatedTo", [Arg::Time(Time::Unit(unit))]) => Time::Duration(truncated(nanos, *unit)?),
        ("withSeconds", [new]) if let Some(new) = new.long() => {
            Time::Duration(i128::from(new) * second + nano)
        }
        ("withNanos", [Arg::Int(new)]) => {
            let new = Field::Nano.check((*new).into())?;
            Time::Duration(seconds * second + i128::from(new))
        }
        _ => return call_on_length(nanos, name, args),
    };
    Ok(Some(Found::Time(time)))
}

fn multiplied(nanos: i128, factor: i64) -> Result<Time> {
    let Some(product) = nanos.checked_mul(factor.into()) else {
        return Err(Fault::unsupported("durations this large"));
    };
    duration(product).map_err(|_| arithmetic(format!("Exceeds capacity of Duration: {product}")))
}

/// The methods of `Duration` that do not return another one.
fn call_on_length(nanos: i128, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let second = i128::from(SECOND);
    let (seconds, nano) = (nanos.div_euclid(second) as i64, nanos.rem_euclid(second));
    let part = |unit: i64, count: i64| Found::Int((seconds / unit % count) as i32);
    Ok(Some(match (name, args) {
        ("toDays" | "toDaysPart", []) => Found::Long(seconds / 86_400),
        ("toHours", []) => Found::Long(seconds / 3600),
        ("toMinutes", []) => Found::Long(seconds / 60),
        ("toSeconds" | "getSeconds", []) => Found::Long(seconds),
        ("toMillis", []) => Found::Long(long(nanos / 1_000_000)?),
        ("toNanos", []) => Found::Long(long(nanos)?),
        ("toHoursPart", []) => part(3600, 24),
        ("toMinutesPart", []) => part(60, 60),
        ("toSecondsPart", []) => part(1, 60),
        ("toMillisPart", []) => Found::Int((nano / 1_000_000) as i32),
        ("toNanosPart" | "getNano", []) => Found::Int(nano as i32),
        ("isZero", []) => Found::Boolean(nanos == 0),
        ("isNegative", []) => Found::Boolean(nanos < 0),
        ("isPositive", []) => Found::Boolean(nanos > 0),
        ("isNonnegative", []) => Found::Boolean(nanos >= 0),
        ("isNonpositive", []) => Found::Boolean(nanos <= 0),
        ("dividedBy", [Arg::Time(Time::Duration(0))]) => {
            return Err(arithmetic("Cannot divide by zero"));
        }
        ("dividedBy", [Arg::Time(Time::Duration(other))]) => match i64::try_from(nanos / other) {
            Ok(count) => Found::Long(count),
            Err(_) => return Err(Fault::unsupported("durations this large")),
        },
        ("get" | "getAt", [Arg::Time(Time::Unit(unit))]) => match *unit {
            SECONDS => Found::Long(seconds),
            NANOS => Found::Long(nano as i64),
            _ => return Err(unsupported_unit(*unit)),
        },
        _ => return Ok(None),
    }))
}

fn call_period(parts: [i32; 3], name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let wide = parts.map(i64::from);
    let [years, months, days] = wide;
    let map = |change: &dyn Fn(i64) -> i64| period(change(years), change(months), change(days));
    let is_zero = parts == [0; 3];
    let is_negative = parts.iter().any(|part| *part < 0);
    if let (Some((add, unit)), [count]) = (unit_method(name), args)
        && let Some(count) = count.long()
    {
        let count = i128::from(if add { 1 } else { -1 }) * i128::from(count);
        let sum = |part: i64| long(i128::from(part) + count);
        let time = match unit {
            YEARS => period(sum(years)?, months, days)?,
            MONTHS_UNIT => period(years, sum(months)?, days)?,
            DAYS_UNIT => period(years, months, sum(days)?)?,
            _ => return Ok(None),
        };
        return Ok(Some(Found::Time(time)));
    }
    let time = match (name, args) {
        (
            "plus" | "minus",
            [
                Arg::Time(Time::Period {
                    years: y,
                    months: m,
                    days: d,
                }),
            ],
        ) => {
            let sign = if name == "plus" { 1 } else { -1 };
            let add = |a: i64, b: &i32| a + sign * i64::from(*b);
            period(add(years, y), add(months, m), add(days, d))?
        }
        ("plus" | "minus", [Arg::Time(Time::Duration(_))]) => {
            return Err(date_error(
                "Unit must be Years, Months or Days, but was Seconds",
            ));
        }
        ("plus", [_]) if let Some(count) = args[0].long() => {
            return call_period(parts, "plusDays", &[Arg::Long(count)]);
        }
        ("minus", [_]) if let Some(count) = args[0].long() => {
            return call_period(parts, "minusDays", &[Arg::Long(count)]);
        }
        ("next", []) => period(years, months, days + 1)?,
        ("previous", []) => period(years, months, days - 1)?,
        ("withYears", [Arg::Int(new)]) => period((*new).into(), months, days)?,
        ("withMonths", [Arg::Int(new)]) => period(years, (*new).into(), days)?,
        ("withDays", [Arg::Int(new)]) => period(years, months, (*new).into())?,
        ("multipliedBy" | "multiply", [Arg::Int(factor)]) => {
            map(&|part| part * i64::from(*factor))?
        }
        ("negated" | "negative", []) => map(&|part| -part)?,
        ("positive", []) => map(&i64::abs)?,
        ("normalized", []) => {
            let total = years * 12 + months;
            period(total / 12, total % 12, days)?
        }
        _ => {
            return Ok(Some(match (name, args) {
                ("getYears", []) => Found::Int(parts[0]),
                ("getMonths", []) => Found::Int(parts[1]),
                ("getDays", []) => Found::Int(parts[2]),
                ("toTotalMonths", []) => Found::Long(years * 12 + months),
                ("isZero", []) => Found::Boolean(is_zero),
                ("isNegative", []) => Found::Boolean(is_negative),
                ("isPositive", []) => Found::Boolean(!is_zero && !is_negative),
                ("isNonnegative", []) => Found::Boolean(!is_negative),
                ("isNonpositive", []) => Found::Boolean(is_zero || is_negative),
                ("get" | "getAt", [Arg::Time(Time::Unit(unit))]) => match *unit {
                    YEARS => Found::Long(years),
                    MONTHS_UNIT => Found::Long(months),
                    DAYS_UNIT => Found::Long(days),
                    _ => return Err(unsupported_unit(*unit)),
                },
                _ => return Ok(None),
            }));
        }
    };
    Ok(Some(Found::Time(time)))
}

/// The constant of an enum with this name. It is kept.
pub(crate) fn constant(host: &mut dyn Host, class: Class, name: &str) -> Option<Value> {
    let found = constants(class).into_iter().find(|(own, _)| *own == name)?;
    let value = host.heap_mut().allocate(Object::Time(found.1));
    host.keep(value);
    Some(value)
}

/// The constants of an enum by its class.
fn constants(class: Class) -> Vec<(&'static str, Time)> {
    let numbered = |names: &[&'static str], make: fn(u8) -> Time| {
        let names = names.iter().enumerate();
        names
            .map(|(place, name)| (*name, make(place as u8)))
            .collect()
    };
    match class {
        Class::DayOfWeek => numbered(&DAYS, Time::DayOfWeek),
        Class::Month => numbered(&MONTHS, Time::Month),
        Class::ChronoUnit => numbered(&UNITS.map(|(name, _)| name), Time::Unit),
        Class::RoundingMode => numbered(&ROUNDING_MODES, Time::Rounding),
        Class::Locale => numbered(&LOCALES.map(|(name, _)| name), Time::Locale),
        _ => Vec::new(),
    }
}

fn call_constant(value: &Time, place: u8, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let constants = constants(value.class());
    let step = |count: i64| {
        let count = i64::from(place) + count % constants.len() as i64;
        let next = count.rem_euclid(constants.len() as i64);
        Found::Time(constants[next as usize].1.clone())
    };
    if let Some(found) = match (name, args) {
        ("name", []) => Some(Found::Text(constants[usize::from(place)].0.to_owned())),
        ("ordinal", []) => Some(Found::Int(place.into())),
        ("next", []) => Some(step(1)),
        ("previous", []) => Some(step(-1)),
        _ => None,
    } {
        return Ok(Some(found));
    }
    if let Time::Unit(unit) = *value {
        return Ok(Some(match (name, args) {
            ("getDuration", []) => Found::Time(Time::Duration(unit_length(unit))),
            ("isTimeBased", []) => Found::Boolean(unit < DAYS_UNIT),
            ("isDateBased", []) => Found::Boolean((DAYS_UNIT..FOREVER).contains(&unit)),
            ("isDurationEstimated", []) => Found::Boolean(unit >= DAYS_UNIT),
            ("between", [Arg::Time(start), Arg::Time(end)])
                if is_temporal(start) && is_temporal(end) =>
            {
                Found::Long(until(start, end, unit)?)
            }
            _ => return Ok(None),
        }));
    }
    if let Time::Rounding(_) = value {
        return Ok(None);
    }
    let count = args.first().and_then(Arg::long);
    Ok(Some(match (value, name, args) {
        (_, "getValue", []) => Found::Int(i32::from(place) + 1),
        (_, "plus", [_]) if let Some(count) = count => step(count),
        (_, "minus", [_]) if let Some(count) = count => step(-(count % 84)),
        (Time::DayOfWeek(_), "isWeekend", []) => Found::Boolean(place >= 5),
        (Time::DayOfWeek(_), "isWeekday", []) => Found::Boolean(place < 5),
        (Time::Month(_), "length", [Arg::Boolean(leap)]) => {
            Found::Int(days_of_month(if *leap { 4 } else { 1 }, place + 1).into())
        }
        (Time::Month(_), "minLength", []) => Found::Int(days_of_month(1, place + 1).into()),
        (Time::Month(_), "maxLength", []) => Found::Int(days_of_month(4, place + 1).into()),
        (Time::Month(_), "firstMonthOfQuarter", []) => Found::Time(Time::Month(place / 3 * 3)),
        _ => return Ok(None),
    }))
}

/// `Class.NAME`
pub(crate) fn static_property(host: &mut dyn Host, class: Class, name: &str) -> Option<Value> {
    let first = clamped(-999_999_999, 1, 1);
    let last = clamped(999_999_999, 12, 31);
    let time = match (class, name) {
        (Class::LocalDate, "MIN") => Time::Date(first),
        (Class::LocalDate, "MAX") => Time::Date(last),
        (Class::LocalDate, "EPOCH") => Time::Date(from_epoch_day(0)),
        (Class::LocalTime, "MIN" | "MIDNIGHT") => Time::Clock(0),
        (Class::LocalTime, "MAX") => Time::Clock(DAY - 1),
        (Class::LocalTime, "NOON") => Time::Clock(DAY / 2),
        (Class::LocalDateTime, "MIN") => Time::DateTime(first, 0),
        (Class::LocalDateTime, "MAX") => Time::DateTime(last, DAY - 1),
        (Class::Duration, "ZERO") => Time::Duration(0),
        (Class::Period, "ZERO") => Time::Period {
            years: 0,
            months: 0,
            days: 0,
        },
        (Class::DateTimeFormatter, _) => Time::Formatter(Rc::new(DateTimeFormatter {
            pattern: time_format::constant(name)?.into(),
            zone: None,
        })),
        (Class::Instant | Class::ZoneOffset | Class::OffsetDateTime, _) => {
            zoned::static_property(class, name)?
        }
        _ => {
            let mut constants = constants(class).into_iter();
            constants.find(|(constant, _)| *constant == name)?.1
        }
    };
    Some(host.heap_mut().allocate(Object::Time(time)))
}

/// `Class.name(args)`
pub(crate) fn call_static(
    host: &mut dyn Host,
    class: Class,
    name: &str,
    args: &[Value],
) -> Result<Option<Value>> {
    if let ("values", []) = (name, args)
        && class.is_enum()
    {
        let mut items = Vec::new();
        for (_, constant) in constants(class) {
            let item = host.heap_mut().allocate(Object::Time(constant));
            host.keep(item);
            items.push(item);
        }
        let class = class.array_of().unwrap_or(Class::ObjectArray);
        let array = Object::Array(Array { class, items });
        return Ok(Some(host.heap_mut().allocate(array)));
    }
    let args = Arg::all(host, args)?;
    if let ("now", [Arg::Time(Time::ZoneId(zone))]) = (name, &args[..])
        && !matches!(class, Class::Instant | Class::ZoneId | Class::ZoneOffset)
    {
        let time = zoned::at_instant(class, date::system_nanos().into(), zone)?;
        return Ok(Some(Found::Time(time).into_value(host)));
    }
    if let Class::Date | Class::TimeZone | Class::Calendar | Class::GregorianCalendar = class {
        let found = match class {
            Class::Date => date::call_static(host, name, &args)?,
            Class::TimeZone => date::call_static_zone(host, name, &args)?,
            _ => calendar::call_static(host, name, &args)?,
        };
        return Ok(found.map(|found| found.into_value(host)));
    }
    let time = match class {
        Class::LocalDate | Class::LocalTime | Class::LocalDateTime => {
            new_temporal(host, class, name, &args)?
        }
        Class::Instant => zoned::new_instant_of(name, &args)?,
        Class::ZoneId | Class::ZoneOffset => zoned::new_zone(host, class, name, &args)?,
        Class::ZonedDateTime | Class::OffsetDateTime => {
            zoned::new_date_time(host, class, name, &args)?
        }
        Class::Duration => new_duration(name, &args)?,
        Class::Period => new_period(name, &args)?,
        Class::DateTimeFormatter => match (name, &args[..]) {
            // In `ROOT`, the long names of days and months are short.
            ("ofPattern", [Arg::Text(_), Arg::Time(Time::Locale(locale))])
                if LOCALES[usize::from(*locale)].0 == "ROOT" =>
            {
                return host.unsupported("DateTimeFormatter.ofPattern() with Locale.ROOT");
            }
            ("ofPattern", [Arg::Text(_)] | [Arg::Text(_), Arg::Time(Time::Locale(_))]) => {
                args[0].formatter()?.map(Time::Formatter)
            }
            _ => None,
        },
        _ if class.is_enum() => new_constant(class, name, &args)?,
        _ => None,
    };
    Ok(time.map(|time| Found::Time(time).into_value(host)))
}

fn new_temporal(host: &dyn Host, class: Class, name: &str, args: &[Arg]) -> Result<Option<Time>> {
    match (class, name, args) {
        (_, "now", []) => {
            let offset = host.heap().default_zone()?;
            let nanos = date::system_nanos();
            let offset = offset.offset_at(nanos.div_euclid(SECOND)).seconds;
            return zoned::at_instant(class, nanos.into(), &ZoneId::Offset(offset)).map(Some);
        }
        (
            _,
            "ofInstant",
            [
                Arg::Time(Time::Instant(nanos)),
                Arg::Time(Time::ZoneId(zone)),
            ],
        ) => {
            return zoned::at_instant(class, *nanos, zone).map(Some);
        }
        (
            Class::LocalDateTime,
            "ofEpochSecond",
            [
                second,
                Arg::Int(nano),
                Arg::Time(Time::ZoneId(ZoneId::Offset(offset))),
            ],
        ) if let Some(second) = second.long() => {
            return zoned::of_epoch_second(second, *nano, *offset).map(Some);
        }
        _ => {}
    }
    if name == "parse" {
        return Ok(match args {
            [Arg::Text(text)] => {
                let formatter = match class {
                    Class::LocalDate => "ISO_LOCAL_DATE",
                    Class::LocalTime => "ISO_LOCAL_TIME",
                    _ => "ISO_LOCAL_DATE_TIME",
                };
                Some(time_format::parse(text, formatter, None, class)?)
            }
            [Arg::Text(text), formatter] => match formatter.formatter()? {
                Some(formatter) => {
                    let zone = formatter.zone.as_ref();
                    Some(time_format::parse(text, &formatter.pattern, zone, class)?)
                }
                None => None,
            },
            _ => None,
        });
    }
    if let ("ofEpochDay" | "ofSecondOfDay" | "ofNanoOfDay", [count]) = (name, args)
        && let Some(count) = count.long()
    {
        let (field, unit) = match (class, name) {
            (Class::LocalDate, "ofEpochDay") => {
                return of_epoch_day(count).map(|date| Some(Time::Date(date)));
            }
            (Class::LocalTime, "ofSecondOfDay") => ("SecondOfDay", SECOND),
            (Class::LocalTime, "ofNanoOfDay") => ("NanoOfDay", 1),
            _ => return Ok(None),
        };
        let max = DAY / unit - 1;
        let count = check(field, (0, max), &format!("0 - {max}"), count)?;
        return Ok(Some(Time::Clock(count * unit)));
    }
    if let (
        Class::LocalDateTime,
        "of",
        [Arg::Time(Time::Date(date)), Arg::Time(Time::Clock(clock))],
    ) = (class, name, args)
    {
        return Ok(Some(Time::DateTime(*date, *clock)));
    }
    let numbers = args.iter().enumerate().map(|(index, arg)| match arg {
        // The month of a date.
        Arg::Time(Time::Month(month)) if index == 1 && class != Class::LocalTime => {
            Some(i64::from(*month) + 1)
        }
        _ => arg.int().map(i64::from),
    });
    let Some(numbers) = numbers.collect::<Option<Vec<_>>>() else {
        return Ok(None);
    };
    Ok(match (class, name, &numbers[..]) {
        (Class::LocalDate, "of", &[year, month, day]) => {
            Some(Time::Date(new_date(year, month, day)?))
        }
        (Class::LocalDate, "ofYearDay", &[year, day]) => Some(Time::Date(year_day(year, day)?)),
        (Class::LocalTime, "of", numbers) => match split_clock(numbers)? {
            Some((clock, [])) => Some(Time::Clock(clock)),
            _ => None,
        },
        (Class::LocalDateTime, "of", &[year, month, day, ref clock @ ..]) if clock.len() >= 2 => {
            let date = new_date(year, month, day)?;
            match split_clock(clock)? {
                Some((clock, [])) => Some(Time::DateTime(date, clock)),
                _ => None,
            }
        }
        _ => None,
    })
}

fn new_duration(name: &str, args: &[Arg]) -> Result<Option<Time>> {
    let count = args.first().and_then(Arg::long);
    let unit = name.strip_prefix("of").and_then(|unit| {
        let place = UNITS.iter().position(|(_, text)| *text == unit)?;
        [0, 2, 3, 4, 5, 7].contains(&place).then_some(place as u8)
    });
    Ok(match (name, args) {
        ("parse", [Arg::Text(text)]) => Some(parse_duration(&text.to_output())?),
        ("between", [Arg::Time(start), Arg::Time(end)])
            if is_temporal(start) && is_temporal(end) =>
        {
            Some(duration_between(start, end)?)
        }
        ("of", [_, Arg::Time(Time::Unit(unit))]) if let Some(count) = count => {
            Some(plus_units(0, count, *unit)?)
        }
        ("ofSeconds", [_, nanos]) if let (Some(count), Some(nanos)) = (count, nanos.long()) => {
            Some(duration(
                i128::from(count) * i128::from(SECOND) + i128::from(nanos),
            )?)
        }
        (_, [_]) if let (Some(count), Some(unit)) = (count, unit) => {
            Some(plus_units(0, count, unit)?)
        }
        _ => None,
    })
}

fn new_period(name: &str, args: &[Arg]) -> Result<Option<Time>> {
    Ok(Some(match (name, args) {
        ("parse", [Arg::Text(text)]) => parse_period(&text.to_output())?,
        ("between", [Arg::Time(Time::Date(start)), Arg::Time(Time::Date(end))]) => {
            period_between(*start, *end)?
        }
        ("of", [Arg::Int(years), Arg::Int(months), Arg::Int(days)]) => {
            period((*years).into(), (*months).into(), (*days).into())?
        }
        ("ofYears", [Arg::Int(count)]) => period((*count).into(), 0, 0)?,
        ("ofMonths", [Arg::Int(count)]) => period(0, (*count).into(), 0)?,
        ("ofWeeks", [Arg::Int(count)]) => period(0, 0, i64::from(*count) * 7)?,
        ("ofDays", [Arg::Int(count)]) => period(0, 0, (*count).into())?,
        _ => return Ok(None),
    }))
}

fn new_constant(class: Class, name: &str, args: &[Arg]) -> Result<Option<Time>> {
    let mut constants = constants(class);
    match (name, args) {
        ("valueOf", [Arg::Text(text)]) => {
            let text = text.to_output();
            match constants.iter().position(|(name, _)| *name == text) {
                Some(place) => Ok(Some(constants.swap_remove(place).1)),
                None => {
                    let class = class.name();
                    let message = format!("No enum constant {class}.{text}");
                    Err(Fault::illegal_argument(message))
                }
            }
        }
        ("of", [Arg::Int(number)]) if matches!(class, Class::DayOfWeek | Class::Month) => {
            let place = usize::try_from(*number - 1).ok();
            if let Some(place) = place.filter(|place| *place < constants.len()) {
                return Ok(Some(constants.swap_remove(place).1));
            }
            let field = match class {
                Class::Month => "MonthOfYear",
                _ => "DayOfWeek",
            };
            Err(date_error(format!("Invalid value for {field}: {number}")))
        }
        _ => Ok(None),
    }
}

/// Reads a number with a sign and the letter after it, such as `-3D`. Leaves
/// the text as it is if there is none.
fn amount(rest: &mut &str, letter: char) -> Result<Option<i64>> {
    let digits = rest.strip_prefix(['-', '+']).unwrap_or(rest);
    let end = rest.len()
        - digits
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .len();
    let after = &rest[end..];
    let has_letter = after.starts_with([letter, letter.to_ascii_lowercase()]);
    if end == rest.len() - digits.len() || !has_letter {
        return Ok(None);
    }
    let number = rest[..end].parse();
    let number = number.map_err(|_| Fault::unsupported("reading numbers this large in a date"))?;
    *rest = &after[1..];
    Ok(Some(number))
}

/// Whether the text starts with a minus sign, and what follows the `P`.
fn after_p(text: &str) -> Option<(bool, &str)> {
    let rest = text.strip_prefix(['-', '+']).unwrap_or(text);
    let rest = rest.strip_prefix(['P', 'p'])?;
    Some((text.starts_with('-'), rest))
}

/// `Period.parse(text)`
fn parse_period(text: &str) -> Result<Time> {
    let error = || Fault::exception(PARSE_ERROR, "Text cannot be parsed to a Period");
    let (negative, mut rest) = after_p(text).ok_or_else(error)?;
    let mut parts = [None; 4];
    for (part, letter) in parts.iter_mut().zip(['Y', 'M', 'W', 'D']) {
        *part = amount(&mut rest, letter)?;
    }
    if !rest.is_empty() || parts == [None; 4] {
        return Err(error());
    }
    let sign = if negative { -1 } else { 1 };
    let [years, months, weeks, days] = parts.map(|part| i128::from(part.unwrap_or(0)) * sign);
    let fits = |part: i128| {
        let part = i32::try_from(part).map(i64::from);
        part.map_err(|_| Fault::unsupported("reading numbers this large in a date"))
    };
    let days = fits(fits(weeks * 7)?.into()).and_then(|weeks| fits(i128::from(weeks) + days))?;
    period(fits(years)?, fits(months)?, days)
}

/// `Duration.parse(text)`
fn parse_duration(text: &str) -> Result<Time> {
    let error = || Fault::exception(PARSE_ERROR, "Text cannot be parsed to a Duration");
    let (negative, mut rest) = after_p(text).ok_or_else(error)?;
    let days = amount(&mut rest, 'D')?;
    let mut parts = [None; 3];
    let mut nanos = 0;
    if let Some(time) = rest.strip_prefix(['T', 't']) {
        rest = time;
        parts[0] = amount(&mut rest, 'H')?;
        parts[1] = amount(&mut rest, 'M')?;
        // The fraction moves behind the letter, where it is easier to read.
        let whole = rest.split_once(['.', ',']);
        if let Some((whole, fraction)) = whole {
            let digits = fraction.trim_end_matches(['S', 's']);
            let is_fraction = digits.len() + 1 == fraction.len()
                && digits.len() <= 9
                && digits.bytes().all(|digit| digit.is_ascii_digit());
            if !is_fraction {
                return Err(error());
            }
            nanos = format!("{digits:0<9}").parse().map_err(|_| error())?;
            if whole.starts_with('-') {
                nanos = -nanos;
            }
            let seconds = format!("{whole}S");
            let mut left = &seconds[..];
            parts[2] = amount(&mut left, 'S')?;
            if !left.is_empty() {
                return Err(error());
            }
            rest = "";
        } else {
            parts[2] = amount(&mut rest, 'S')?;
        }
        // Java looks for the `T` in upper case only here.
        if parts == [None; 3] && text.contains('T') {
            return Err(error());
        }
    }
    if !rest.is_empty() || (days.is_none() && parts == [None; 3]) {
        return Err(error());
    }
    let [hours, minutes, seconds] = parts;
    let mut total = i128::from(nanos);
    for (count, unit) in [
        (days, DAY),
        (hours, HOUR),
        (minutes, MINUTE),
        (seconds, SECOND),
    ] {
        total += i128::from(count.unwrap_or(0)) * i128::from(unit);
    }
    let total = if negative { -total } else { total };
    duration(total).map_err(|_| Fault::unsupported("reading numbers this large in a date"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_since_the_epoch_and_back() {
        assert_eq!(from_epoch_day(0).to_string(), "1970-01-01");
        assert_eq!(epoch_day(clamped(2024, 2, 29)), 19_782);
        for days in (-800_000..800_000).step_by(37) {
            assert_eq!(epoch_day(from_epoch_day(days)), days);
        }
        let last = of_epoch_day(365_241_780_471).expect("valid");
        assert_eq!(last.to_string(), "+999999999-12-31");
        assert!(of_epoch_day(365_241_780_472).is_err());
    }

    #[test]
    fn periods_lead_from_one_date_to_the_other() {
        let start = clamped(2024, 1, 31);
        for days in 0..900 {
            let end = plus_days(start, days).expect("valid");
            let period = period_between(start, end).expect("valid");
            let sum = plus_amount(&Time::Date(start), &period, true).expect("valid");
            assert_eq!(sum, Time::Date(end), "{period}");
        }
    }

    #[test]
    fn durations_are_read_back() {
        for nanos in [
            0,
            1,
            -1,
            90 * 1_000_000_000,
            -1_500_000_000,
            86_400_000_000_001,
        ] {
            let text = Time::Duration(nanos).to_string();
            let read = parse_duration(&text).expect("valid");
            assert_eq!(read, Time::Duration(nanos), "{text}");
        }
        for bad in [
            "",
            "P",
            "PT",
            "P1DT",
            "1H",
            "PT1H1D",
            "PT.5S",
            "PT1.1234567890S",
        ] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
    }
}
