//! `java.util.Calendar`, with the methods that Groovy adds.

use std::rc::Rc;

use rustgroovy_runtime::calendar::{is_leap, old_day};
use rustgroovy_runtime::gregorian::{
    Calendar, FIELDS, MAX_COUNT, US_WEEKS, Weeks, field::*, is_near_cutover,
};
use rustgroovy_runtime::{
    Class, DAYS, Fault, Host, LOCALES, MONTHS, Object, Result, Time, Value, ZoneId, map_get,
};

use crate::callback::{is_closure, kept_items};
use crate::date::{DAY, days_between, now, plus_days, to_java_time};
use crate::date_format;
use crate::time::{Arg, Found};
use crate::zoned;

const HOUR_MILLIS: i64 = 60 * 60 * 1000;

const FIELD_NAMES: [&str; FIELDS] = [
    "ERA",
    "YEAR",
    "MONTH",
    "WEEK_OF_YEAR",
    "WEEK_OF_MONTH",
    "DATE",
    "DAY_OF_YEAR",
    "DAY_OF_WEEK",
    "DAY_OF_WEEK_IN_MONTH",
    "AM_PM",
    "HOUR",
    "HOUR_OF_DAY",
    "MINUTE",
    "SECOND",
    "MILLISECOND",
    "ZONE_OFFSET",
    "DST_OFFSET",
];

/// The lowest and highest value of each field, as in `getMinimum` and `getMaximum`, then the
/// lowest highest one, as in `getLeastMaximum`.
const LIMITS: [[i32; 3]; FIELDS] = [
    [0, 1, 1],
    [1, 292_278_994, 292_269_054],
    [0, 11, 11],
    [1, 53, 50],
    [0, 6, 3],
    [1, 31, 28],
    [1, 366, 355],
    [1, 7, 7],
    [1, 6, 3],
    [0, 1, 1],
    [0, 11, 11],
    [0, 23, 23],
    [0, 59, 59],
    [0, 59, 59],
    [0, 999, 999],
    [-46_800_000, 50_400_000, 50_400_000],
    [0, 7_200_000, 1_200_000],
];

/// `Calendar.NAME`
pub(crate) fn constant(class: Class, name: &str) -> Option<i32> {
    let mut names = FIELD_NAMES.iter();
    if let Some(field) = names.position(|known| *known == name) {
        return Some(field as i32);
    }
    let is = |known: &&str| known.eq_ignore_ascii_case(name);
    let is_upper = name.chars().all(|c| c == '_' || c.is_ascii_uppercase());
    if is_upper && let Some(month) = MONTHS.iter().position(&is) {
        return Some(month as i32);
    }
    if is_upper && let Some(day) = DAYS.iter().position(is) {
        return Some((day as i32 + 1) % 7 + 1);
    }
    Some(match name {
        "DAY_OF_MONTH" => 5,
        "FIELD_COUNT" => 17,
        "UNDECIMBER" => 12,
        "AM" | "ALL_STYLES" => 0,
        "PM" | "SHORT" | "SHORT_FORMAT" => 1,
        "LONG" | "LONG_FORMAT" => 2,
        "NARROW_FORMAT" => 4,
        "SHORT_STANDALONE" => 32_769,
        "LONG_STANDALONE" => 32_770,
        "NARROW_STANDALONE" => 32_772,
        "BC" if class == Class::GregorianCalendar => 0,
        "AD" if class == Class::GregorianCalendar => 1,
        _ => return None,
    })
}

/// The place of a field, which is an index in Java.
pub(crate) fn field(number: i32) -> Result<usize> {
    let place = usize::try_from(number).ok();
    place.filter(|place| *place < FIELDS).ok_or_else(|| {
        Fault::exception(
            "java.lang.ArrayIndexOutOfBoundsException",
            format!("Index {number} out of bounds for length {FIELDS}"),
        )
    })
}

/// Creates a `GregorianCalendar`, or returns `None` for arguments that are not supported.
pub(crate) fn new(host: &mut dyn Host, args: &[Value]) -> Result<Option<Value>> {
    let args = Arg::all(host, args)?;
    let numbers: Option<Vec<i32>> = args.iter().map(Arg::int).collect();
    let calendar = match numbers.as_deref() {
        Some(numbers @ ([_, _, _] | [_, _, _, _, _] | [_, _, _, _, _, _])) => {
            let mut calendar = Calendar::new(0, host.heap().default_zone()?);
            calendar.clear()?;
            let clock = numbers.get(3..).unwrap_or_default();
            let part = |place: usize| clock.get(place).copied().unwrap_or_default();
            // Java also sets the parts of the time that are not given.
            for (field, number) in [
                (YEAR, numbers[0]),
                (MONTH, numbers[1]),
                (DATE, numbers[2]),
                (AM_PM, i32::from((12..24).contains(&part(0)))),
                (HOUR, part(0) % 12),
                (HOUR_OF_DAY, part(0)),
                (MINUTE, part(1)),
                (SECOND, part(2)),
            ] {
                calendar.set(field, number)?;
            }
            calendar
        }
        _ => match now_in(host, &args)? {
            Some(calendar) => calendar,
            None => return Ok(None),
        },
    };
    let calendar = Object::Time(Time::Calendar(calendar.into()));
    Ok(Some(host.heap_mut().allocate(calendar)))
}

/// The current time for a time zone and a locale, which can both be missing.
fn now_in(host: &dyn Host, args: &[Arg]) -> Result<Option<Calendar>> {
    let (zone, locale) = match args {
        [] => (None, None),
        [Arg::Time(Time::Zone(zone))] => (Some(zone), None),
        [Arg::Time(Time::Locale(locale))] => (None, Some(locale)),
        [Arg::Time(Time::Zone(zone)), Arg::Time(Time::Locale(locale))] => {
            (Some(zone), Some(locale))
        }
        _ => return Ok(None),
    };
    if locale.is_some_and(|locale| LOCALES[usize::from(*locale)].0 != "US") {
        return Ok(None);
    }
    let zone = match zone {
        Some(zone) => zone.clone(),
        None => host.heap().default_zone()?,
    };
    Ok(Some(Calendar::new(now(), zone)))
}

/// `Calendar.name(args)`
pub(crate) fn call_static(host: &dyn Host, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let calendar = match name {
        "getInstance" => now_in(host, args)?,
        _ => None,
    };
    Ok(calendar.map(|calendar| Found::Time(Time::Calendar(calendar.into()))))
}

/// Sets the year, the month and the day, and the hour, the minute and the second if they
/// are there.
fn set_date(calendar: &mut Calendar, numbers: &[i32]) -> Result<()> {
    let fields = [YEAR, MONTH, DATE, HOUR_OF_DAY, MINUTE, SECOND];
    for (field, number) in fields.into_iter().zip(numbers) {
        calendar.set(field, *number)?;
    }
    Ok(())
}

/// `calendar.set(map)`, or `false` if it is not supported.
pub(crate) fn set_all(host: &mut dyn Host, calendar: &mut Calendar, map: Value) -> Result<bool> {
    let names = [
        ("year", YEAR),
        ("month", MONTH),
        ("date", DATE),
        ("dayOfMonth", DATE),
        ("hourOfDay", HOUR_OF_DAY),
        ("minute", MINUTE),
        ("second", SECOND),
    ];
    let mut has_day = false;
    for (name, field) in names {
        let key = host.string(name);
        host.keep(key);
        match map_get(host, map, key)? {
            None => {}
            Some(Value::Integer(_)) if field == DATE && has_day => return Ok(false),
            Some(Value::Integer(new)) => {
                has_day |= field == DATE;
                calendar.set(field, new)?;
            }
            Some(_) => return Ok(false),
        }
    }
    Ok(true)
}

/// `calendar[field]` and `calendar[fields]`
pub(crate) fn get_at(
    host: &mut dyn Host,
    calendar: &Calendar,
    index: Value,
) -> Result<Option<Found>> {
    if let Value::Integer(number) = index {
        return Ok(Some(Found::Int(calendar.get(field(number)?)?)));
    }
    if !index.is(host.heap(), Class::Collection) {
        return Ok(None);
    }
    let mut found = Vec::new();
    for item in kept_items(host, index)? {
        match get_at(host, calendar, item)? {
            Some(Found::Int(number)) => found.push(Value::Integer(number)),
            Some(Found::Value(list)) => found.extend(kept_items(host, list)?),
            _ => return Ok(None),
        }
    }
    Ok(Some(Found::Value(host.heap_mut().list(found))))
}

/// `calendar.getZoneId()` and `calendar.getZoneOffset()`
pub(crate) fn zone_of(calendar: &Calendar, name: &str) -> Result<Found> {
    let zone = match name {
        "getZoneId" => zoned::of_time_zone(&calendar.zone)?,
        _ => ZoneId::Offset(calendar.time().offset.seconds),
    };
    Ok(Found::Time(Time::ZoneId(zone)))
}

/// The time some days later, or another one of the same day.
fn moved(calendar: &Calendar, days: i64, clock: i64) -> Result<i64> {
    let mut time = calendar.time();
    time.clock = clock.rem_euclid(DAY);
    plus_days(&time, &calendar.zone, days + clock.div_euclid(DAY))
}

/// The time after `calendar.add(field, count)`.
fn added(calendar: &Calendar, field: usize, count: i32) -> Result<Option<i64>> {
    let time = calendar.time();
    let count = i64::from(count);
    let days = match field {
        YEAR => calendar.month_later(12 * count) - time.day,
        MONTH => calendar.month_later(count) - time.day,
        WEEK_OF_YEAR | WEEK_OF_MONTH | DAY_OF_WEEK_IN_MONTH => 7 * count,
        DATE | DAY_OF_YEAR | DAY_OF_WEEK => count,
        AM_PM => return moved(calendar, 0, time.clock + count * DAY / 2).map(Some),
        HOUR | HOUR_OF_DAY => return Ok(calendar.millis.checked_add(count * HOUR_MILLIS)),
        MINUTE => return Ok(calendar.millis.checked_add(count * 60_000)),
        SECOND => return Ok(calendar.millis.checked_add(count * 1000)),
        MILLISECOND => return Ok(calendar.millis.checked_add(count)),
        _ => return Ok(None),
    };
    moved(calendar, days, time.clock).map(Some)
}

/// The time after `calendar.roll(field, count)`, which leaves larger fields as they are.
fn rolled(calendar: &Calendar, field: usize, count: i32) -> Result<Option<i64>> {
    let (time, count) = (calendar.time(), i64::from(count));
    let (year, date) = (i64::from(time.date.year), i64::from(time.date.day));
    let get = |field| calendar.get(field).map(i64::from);
    // How far a place moves among so many ones.
    let step = |place: i64, places: i64| (place + count).rem_euclid(places) - place;
    let days = match field {
        YEAR if year > 0 && year + count > 0 => calendar.month_later(12 * count) - time.day,
        MONTH => calendar.month_later(step(get(MONTH)?, 12)) - time.day,
        DATE | DAY_OF_YEAR | DAY_OF_WEEK_IN_MONTH => {
            let Some(last) =
                actual_maximum(calendar, if field == DAY_OF_YEAR { field } else { DATE })
            else {
                return Ok(None);
            };
            let place = if field == DAY_OF_YEAR {
                get(field)? - 1
            } else {
                date - 1
            };
            if field == DAY_OF_WEEK_IN_MONTH {
                7 * step(place / 7, (i64::from(last) - 1 - place % 7) / 7 + 1)
            } else {
                step(place, last.into())
            }
        }
        // At the turn of the year, Java leaves other fields behind.
        DAY_OF_WEEK if !(2..=51).contains(&get(WEEK_OF_YEAR)?) => return Ok(None),
        DAY_OF_WEEK => {
            let first = i64::from(calendar.weeks.first_day);
            step((get(field)? - first).rem_euclid(7), 7)
        }
        AM_PM => {
            let clock = time.clock + step(get(field)?, 2) * DAY / 2;
            return moved(calendar, 0, clock).map(Some);
        }
        HOUR => {
            return Ok(calendar
                .millis
                .checked_add(step(get(field)?, 12) * HOUR_MILLIS));
        }
        HOUR_OF_DAY => {
            return Ok(calendar
                .millis
                .checked_add(step(get(field)?, 24) * HOUR_MILLIS));
        }
        MINUTE => return Ok(calendar.millis.checked_add(step(get(field)?, 60) * 60_000)),
        SECOND => return Ok(calendar.millis.checked_add(step(get(field)?, 60) * 1000)),
        MILLISECOND => return Ok(calendar.millis.checked_add(step(get(field)?, 1000))),
        _ => return Ok(None),
    };
    moved(calendar, days, time.clock).map(Some)
}

/// The highest value that a field can have at the time of the calendar.
fn actual_maximum(calendar: &Calendar, field: usize) -> Option<i32> {
    let time = calendar.time();
    let (year, day) = (i64::from(time.date.year), i64::from(time.date.day));
    if year < 1 {
        return None;
    }
    let month = i64::from(time.date.month) - 1;
    let first = old_day(year, month, 1);
    let last = old_day(year, month + 1, 1) - 1;
    let last_of_year = old_day(year + 1, 0, 1) - 1;
    let weeks = calendar.weeks;
    if is_near_cutover(year) && !matches!(field, MONTH | AM_PM..=MILLISECOND) {
        return None;
    }
    Some(match field {
        ERA | YEAR | ZONE_OFFSET | DST_OFFSET => return None,
        DATE => (last - first + 1) as i32,
        WEEK_OF_MONTH => weeks.number(last, first) as i32,
        DAY_OF_WEEK_IN_MONTH => ((last - first - (day - 1) % 7) / 7 + 1) as i32,
        DAY_OF_YEAR => (last_of_year - old_day(year, 0, 1) + 1) as i32,
        WEEK_OF_YEAR => match weeks.of_year(last_of_year, year) {
            (last, week) if last == year => week as i32,
            _ => weeks.of_year(last_of_year - 7, year).1 as i32,
        },
        _ => LIMITS[field][1],
    })
}

/// `calendar.getDisplayName(field, style, locale)` for US English.
fn display_name(calendar: &Calendar, field: usize, style: i32) -> Result<Option<Found>> {
    let pattern = match (field, style) {
        (ERA, 1 | 2) => "G",
        (MONTH, 1) => "MMM",
        (MONTH, 2) => "MMMM",
        (DAY_OF_WEEK, 1) => "EEE",
        (DAY_OF_WEEK, 2) => "EEEE",
        (AM_PM, 1 | 2) => "a",
        // Other fields have no names.
        (_, 1 | 2) => return Ok(Some(Found::Null)),
        _ => return Ok(None),
    };
    let name = date_format::write(pattern, &calendar.time())?;
    Ok(Some(Found::Text(name)))
}

/// `calendar.next()` or, for -1, `calendar.previous()`
fn later(calendar: &Calendar, days: i64) -> Result<Found> {
    let mut new = calendar.clone();
    new.millis = plus_days(&calendar.time(), &calendar.zone, days)?;
    new.complete();
    Ok(Found::Time(Time::Calendar(new.into())))
}

/// Calls a method that leaves the calendar as it is, also what was set before.
fn look(
    host: &mut dyn Host,
    old: &Calendar,
    name: &str,
    args: &[Arg],
    values: &[Value],
) -> Result<Option<Found>> {
    let limit = |number: &i32, place: usize| Ok(Some(Found::Int(LIMITS[field(*number)?][place])));
    Ok(Some(match (name, args) {
        ("before", [Arg::Time(Time::Calendar(other))]) => Found::Boolean(old.millis < other.millis),
        ("after", [Arg::Time(Time::Calendar(other))]) => Found::Boolean(old.millis > other.millis),
        ("before" | "after", [_]) => Found::Boolean(false),
        ("clone", []) => Found::Time(Time::Calendar(old.clone().into())),
        ("next", []) => later(old, 1)?,
        ("previous", []) => later(old, -1)?,
        ("getZoneId", []) => zone_of(old, name)?,
        ("getTimeZone", []) => Found::Time(Time::Zone(old.zone.clone())),
        ("isSet", [Arg::Int(number)]) => Found::Boolean(old.is_set(field(*number)?)),
        ("isLenient" | "isWeekDateSupported", []) => Found::Boolean(true),
        ("isLeapYear", [Arg::Int(year @ 1583..)]) => Found::Boolean(is_leap(*year)),
        ("getCalendarType", []) => Found::Text("gregory".into()),
        ("getFirstDayOfWeek", []) => Found::Int(old.weeks.first_day),
        ("getMinimalDaysInFirstWeek", []) => Found::Int(old.weeks.min_days),
        ("getMinimum" | "getGreatestMinimum" | "getActualMinimum", [Arg::Int(number)]) => {
            return limit(number, 0);
        }
        // With other weeks, the limits of Java follow no rule.
        ("getLeastMaximum", [Arg::Int(3 | 4)]) if old.weeks != US_WEEKS => return Ok(None),
        ("getMaximum", [Arg::Int(number)]) => return limit(number, 1),
        ("getLeastMaximum", [Arg::Int(number)]) => return limit(number, 2),
        ("getActualMaximum", [Arg::Int(number @ 0..17)]) => {
            return Ok(actual_maximum(old, field(*number)?).map(Found::Int));
        }
        ("copyWith" | "updated", [_]) if values[0].is(host.heap(), Class::Map) => {
            let mut new = old.clone();
            if !set_all(host, &mut new, values[0])? {
                return Ok(None);
            }
            Found::Time(Time::Calendar(new.into()))
        }
        ("upto" | "downto", [Arg::Time(Time::Calendar(end)), _]) if is_closure(host, values[1]) => {
            let up = name == "upto";
            let is_before = |millis| {
                if up {
                    millis <= end.millis
                } else {
                    millis >= end.millis
                }
            };
            if !is_before(old.millis) {
                return Ok(None);
            }
            let mut next = Found::Time(Time::Calendar(old.clone().into()));
            loop {
                let item = next.into_value(host);
                let kept = host.kept();
                host.keep(item);
                host.call(values[1], &[item])?;
                host.release(kept);
                // The closure can have changed it.
                let Some(Object::Time(Time::Calendar(item))) = host.object(item) else {
                    return Ok(None);
                };
                next = later(item, if up { 1 } else { -1 })?;
                if !matches!(&next, Found::Time(Time::Calendar(next)) if is_before(next.millis)) {
                    return Ok(Some(Found::Null));
                }
            }
        }
        _ => return Ok(None),
    }))
}

/// Calls a method of a `Calendar`.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    old: &Calendar,
    name: &str,
    args: &[Arg],
    values: &[Value],
) -> Result<Option<Found>> {
    if let Some(found) = look(host, old, name, args, values)? {
        return Ok(Some(found));
    }
    if let ("minus", [Arg::Time(Time::Calendar(other))]) = (name, args) {
        let is_later = old.millis > other.millis;
        let days = days_between(&old.time(), &other.time(), is_later);
        // Groovy subtracts the earlier one, and only reads the fields of the later one.
        let later = if old.millis < other.millis {
            values[0]
        } else {
            receiver
        };
        update(host, later, Calendar::complete);
        return Ok(days.map(Found::Int));
    }
    let mut new = old.clone();
    let result = match (name, args) {
        ("getTime", []) => {
            new.read();
            Found::Time(Time::Moment(old.millis))
        }
        ("getTimeInMillis", []) => {
            new.read();
            Found::Long(old.millis)
        }
        ("toInstant", []) => {
            new.read();
            Found::Time(Time::Instant(i128::from(old.millis) * 1_000_000))
        }
        ("toZonedDateTime", []) => {
            new.read();
            let nanos = i128::from(old.millis) * 1_000_000;
            let zone = zoned::of_time_zone(&old.zone)?;
            Found::Time(zoned::at_instant(Class::ZonedDateTime, nanos, &zone)?)
        }
        ("format", [Arg::Text(pattern)]) => {
            new.read();
            Found::Text(date_format::write(&pattern.to_output(), &old.time())?)
        }
        ("set", [Arg::Int(number), Arg::Int(value)])
        | ("putAt", [Arg::Int(number), Arg::Int(value)]) => {
            let number = field(*number)?;
            if number >= ZONE_OFFSET {
                return Ok(None);
            }
            new.set(number, *value)?;
            Found::Null
        }
        ("set", [_, _, _] | [_, _, _, _, _] | [_, _, _, _, _, _]) => {
            let Some(numbers) = args.iter().map(Arg::int).collect::<Option<Vec<i32>>>() else {
                return Ok(None);
            };
            set_date(&mut new, &numbers)?;
            Found::Null
        }
        ("set", [_]) if values[0].is(host.heap(), Class::Map) => {
            if !set_all(host, &mut new, values[0])? {
                return Ok(None);
            }
            Found::Null
        }
        ("clear", []) => {
            new.clear()?;
            Found::Null
        }
        ("clear", [Arg::Int(number)]) => {
            let number = field(*number)?;
            if number >= ZONE_OFFSET {
                return Ok(None);
            }
            new.clear_field(number)?;
            Found::Null
        }
        ("clearTime", []) => {
            new.set(HOUR_OF_DAY, 0)?;
            for field in [MINUTE, SECOND, MILLISECOND] {
                new.clear_field(field)?;
            }
            Found::Value(receiver)
        }
        ("setTime", [Arg::Time(Time::Moment(millis))]) => {
            new.millis = *millis;
            new.complete();
            Found::Null
        }
        ("setTimeInMillis", [millis]) if let Some(millis) = millis.long() => {
            new.millis = millis;
            new.complete();
            Found::Null
        }
        ("setTimeZone", [Arg::Time(Time::Zone(zone))]) => {
            new.set_zone(zone.clone())?;
            Found::Null
        }
        ("setLenient", [Arg::Boolean(true)]) => Found::Null,
        ("setFirstDayOfWeek", [Arg::Int(first_day @ 1..=7)]) => {
            new.set_weeks(Weeks {
                first_day: *first_day,
                ..old.weeks
            })?;
            Found::Null
        }
        ("setMinimalDaysInFirstWeek", [Arg::Int(min_days @ 1..=7)]) => {
            new.set_weeks(Weeks {
                min_days: *min_days,
                ..old.weeks
            })?;
            Found::Null
        }
        ("add" | "roll", [Arg::Int(_), Arg::Int(0)]) => Found::Null,
        ("add", [Arg::Int(number), Arg::Int(_)])
        | ("roll", [Arg::Int(number), Arg::Int(_) | Arg::Boolean(_)])
            if !(0..ZONE_OFFSET as i32).contains(number) =>
        {
            return Err(Fault::bare("java.lang.IllegalArgumentException"));
        }
        ("add" | "roll", [Arg::Int(number), Arg::Int(count)])
            if *number <= AM_PM as i32 && count.unsigned_abs() > MAX_COUNT =>
        {
            return Ok(None);
        }
        ("add", [Arg::Int(number), Arg::Int(count)]) => {
            let field = field(*number)?;
            if old.has_fields_of_old_zone() && field <= MONTH {
                return Ok(None);
            }
            let Some(millis) = added(old, field, *count)? else {
                return Ok(None);
            };
            new.move_to(field, millis, true)?;
            Found::Null
        }
        ("roll", [Arg::Int(number), count @ (Arg::Int(_) | Arg::Boolean(_))]) => {
            let count = match count {
                Arg::Int(count) => *count,
                Arg::Boolean(true) => 1,
                _ => -1,
            };
            let field = field(*number)?;
            if old.has_fields_of_old_zone() {
                return Ok(None);
            }
            let Some(millis) = rolled(old, field, count)? else {
                return Ok(None);
            };
            new.move_to(field, millis, false)?;
            Found::Null
        }
        _ => {
            new.complete();
            let Some(result) = read(host, &new, name, args, values)? else {
                return Ok(None);
            };
            result
        }
    };
    if let Some(Object::Time(time)) = host.heap_mut().object_mut(receiver) {
        *time = Time::Calendar(new.into());
    }
    Ok(Some(result))
}

/// Changes a calendar on the heap.
pub(crate) fn update(host: &mut dyn Host, calendar: Value, change: impl FnOnce(&mut Calendar)) {
    if let Some(Object::Time(Time::Calendar(calendar))) = host.heap_mut().object_mut(calendar) {
        change(Rc::make_mut(calendar));
    }
}

/// Calls a method that needs all fields.
fn read(
    host: &mut dyn Host,
    calendar: &Calendar,
    name: &str,
    args: &[Arg],
    values: &[Value],
) -> Result<Option<Found>> {
    Ok(Some(match (name, args) {
        ("get", [Arg::Int(number)]) => Found::Int(calendar.get(field(*number)?)?),
        ("getAt", [_]) => return get_at(host, calendar, values[0]),
        ("getZoneOffset", []) => zone_of(calendar, name)?,
        ("getWeekYear", []) => {
            let time = calendar.time();
            if time.date.year < 1584 {
                return Ok(None);
            }
            let (year, _) = calendar.weeks.of_year(time.day, time.date.year.into());
            Found::Int(year as i32)
        }
        (
            "getDisplayName",
            [
                Arg::Int(number),
                Arg::Int(style),
                Arg::Time(Time::Locale(locale)),
            ],
        ) if LOCALES[usize::from(*locale)].0 != "ROOT" => {
            if !(0..FIELDS as i32).contains(number) {
                return Err(Fault::bare("java.lang.IllegalArgumentException"));
            }
            return display_name(calendar, field(*number)?, *style);
        }
        _ => return to_java_time(&calendar.time(), name, args),
    }))
}
