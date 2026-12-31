//! `java.util.Date` and `java.util.TimeZone`, with the methods that Groovy adds.

use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use rustgroovy_runtime::calendar::{OldTime, from_old_day, is_near_cutover, local, old_day};
use rustgroovy_runtime::gregorian::Calendar;
use rustgroovy_runtime::{
    Class, Date, Fault, Host, Object, Result, SECOND, Time, Value, Zone, ZoneId, to_java_text,
};

use crate::calendar;
use crate::callback::is_closure;
use crate::date_format;
use crate::time::{Arg, Found, new_date};
use crate::zoned;

pub(crate) const DAY: i64 = 24 * 60 * 60 * 1000;

/// The format of `Date.toString()`.
const TO_STRING: &str = "EEE MMM dd HH:mm:ss zzz yyyy";

/// The nanoseconds since 1970 on the clock of the system.
pub(crate) fn system_nanos() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_nanos() as i64,
        Err(before) => -(before.duration().as_nanos() as i64),
    }
}

/// The milliseconds since 1970.
pub(crate) fn now() -> i64 {
    system_nanos().div_euclid(1_000_000)
}

pub(crate) fn moment(host: &mut dyn Host, millis: i64) -> Value {
    host.heap_mut().allocate(Object::Time(Time::Moment(millis)))
}

/// The local time for a year, a month from 0, a day, and hours, minutes and seconds.
fn local_time(year: i64, month: i64, day: i64, clock: [i64; 3], milli: i64) -> Result<i64> {
    let [hour, minute, second] = clock;
    let clock = ((hour * 60 + minute) * 60 + second) * 1000 + milli;
    local(old_day(year, month, day), clock)
}

/// Creates a `Date`, or returns `None` for arguments that are not supported.
pub(crate) fn new(host: &mut dyn Host, args: &[Value]) -> Result<Option<Value>> {
    let args = Arg::all(host, args)?;
    let millis = match &args[..] {
        [] => now(),
        [millis] => match millis.long() {
            Some(millis) => millis,
            None => return Ok(None),
        },
        _ => {
            let numbers: Option<Vec<i64>> =
                args.iter().map(|arg| Some(arg.int()?.into())).collect();
            let (year, month, day, clock) = match numbers.as_deref() {
                Some(&[year, month, day]) => (year, month, day, [0; 3]),
                Some(&[year, month, day, hour, minute]) => (year, month, day, [hour, minute, 0]),
                Some(&[year, month, day, hour, minute, second]) => {
                    (year, month, day, [hour, minute, second])
                }
                _ => return Ok(None),
            };
            let zone = host.heap().default_zone()?;
            zone.from_old_local(local_time(year + 1900, month, day, clock, 0)?)
        }
    };
    Ok(Some(moment(host, millis)))
}

/// `Date.name(args)`
pub(crate) fn call_static(host: &mut dyn Host, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let (pattern, text, zone) = match (name, args) {
        ("from", [Arg::Time(Time::Instant(nanos))]) => {
            let millis = i64::try_from(nanos.div_euclid(1_000_000)).map_err(|_| {
                Fault::illegal_argument("java.lang.ArithmeticException: long overflow")
            })?;
            return Ok(Some(Found::Time(Time::Moment(millis))));
        }
        ("UTC", [Arg::Int(year), Arg::Int(month), Arg::Int(day), clock @ ..]) => {
            let [Arg::Int(hour), Arg::Int(minute), Arg::Int(second)] = clock else {
                return Ok(None);
            };
            let clock = [*hour, *minute, *second].map(i64::from);
            let year = i64::from(*year) + 1900;
            let millis = local_time(year, (*month).into(), (*day).into(), clock, 0)?;
            return Ok(Some(Found::Long(millis)));
        }
        ("parse", [Arg::Text(pattern), Arg::Text(text)]) => (pattern.to_output(), text, None),
        (
            "parse",
            [
                Arg::Text(pattern),
                Arg::Text(text),
                Arg::Time(Time::Zone(zone)),
            ],
        ) => (pattern.to_output(), text, Some(zone)),
        ("parseToStringDate", [Arg::Text(text)]) => (TO_STRING.to_owned(), text, None),
        _ => return Ok(None),
    };
    let mut format = date_format::new(host, &pattern)?;
    if let Some(zone) = zone {
        format.zone = zone.clone();
    }
    let (millis, _) = date_format::parse(&format, text)?;
    Ok(Some(Found::Time(Time::Moment(millis))))
}

/// `TimeZone.name(args)`
pub(crate) fn call_static_zone(
    host: &mut dyn Host,
    name: &str,
    args: &[Arg],
) -> Result<Option<Found>> {
    let zone = match (name, args) {
        ("getDefault", []) => host.heap().default_zone()?,
        ("getTimeZone", [Arg::Text(id)]) => {
            Rc::new(Zone::of_time_zone(&id.to_output()).unwrap_or_else(Zone::gmt))
        }
        ("getTimeZone", [Arg::Time(Time::ZoneId(zone))]) => Rc::new(zoned::time_zone(zone)),
        ("setDefault", [Arg::Time(Time::Zone(zone))]) => {
            host.heap_mut().set_default_zone(Some(zone.clone()));
            return Ok(Some(Found::Null));
        }
        ("setDefault", [Arg::Null]) => {
            host.heap_mut().set_default_zone(None);
            return Ok(Some(Found::Null));
        }
        _ => return Ok(None),
    };
    Ok(Some(Found::Time(Time::Zone(zone))))
}

/// The time `days` later when the clock shows the same.
pub(crate) fn plus_days(time: &OldTime, zone: &Zone, days: i64) -> Result<i64> {
    let day = time.day + days;
    let local = local(day, time.clock)?;
    let at_old_offset = local - i64::from(time.offset.seconds) * 1000;
    let offset = zone.offset_at(at_old_offset.div_euclid(1000));
    let moved = local - i64::from(offset.seconds) * 1000;
    Ok(if OldTime::new(moved, zone).day == day {
        moved
    } else {
        at_old_offset
    })
}

/// What `minus` returns for two dates.
pub(crate) fn days_between(time: &OldTime, other: &OldTime, is_later: bool) -> Option<i32> {
    let (year, other_year) = (time.date.year, other.date.year);
    // Groovy counts from year to year, which goes wrong before the year 1 and when the clock
    // went back to the year before.
    if year.min(other_year) < 1 || year != other_year && (year > other_year) != is_later {
        return None;
    }
    Some((time.day - other.day) as i32)
}

/// The conversions to classes of `java.time` that a `Date` and a `Calendar` share.
pub(crate) fn to_java_time(time: &OldTime, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    // The calendar that Groovy uses here has other numbers for years before 1.
    if time.date.year < 1 || !args.is_empty() {
        return Ok(None);
    }
    let Date { year, month, day } = time.date;
    let nanos = time.clock * 1_000_000;
    let date = || new_date(year.into(), month.into(), day.into());
    Ok(Some(Found::Time(match name {
        "toLocalTime" => Time::Clock(nanos),
        "toLocalDateTime" => Time::DateTime(date()?, nanos),
        "toOffsetDateTime" => Time::OffsetDateTime(date()?, nanos, time.offset.seconds),
        "toMonth" => Time::Month(month - 1),
        "toDayOfWeek" => Time::DayOfWeek((time.day_of_week() as u8 + 6) % 7),
        _ => return Ok(None),
    })))
}

/// Calls a method of a `Date`.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    millis: i64,
    name: &str,
    args: &[Arg],
    values: &[Value],
) -> Result<Option<Found>> {
    let set = |host: &mut dyn Host, millis: i64| {
        if let Some(Object::Time(time)) = host.heap_mut().object_mut(receiver) {
            *time = Time::Moment(millis);
        }
        Found::Null
    };
    match (name, args) {
        ("getTime", []) => return Ok(Some(Found::Long(millis))),
        ("setTime", [new]) if let Some(new) = new.long() => return Ok(Some(set(host, new))),
        ("before", [Arg::Time(Time::Moment(other))]) => {
            return Ok(Some(Found::Boolean(millis < *other)));
        }
        ("after", [Arg::Time(Time::Moment(other))]) => {
            return Ok(Some(Found::Boolean(millis > *other)));
        }
        ("clone", []) => return Ok(Some(Found::Time(Time::Moment(millis)))),
        ("toInstant" | "toZonedDateTime", []) => {
            let nanos = i128::from(millis) * 1_000_000;
            let time = if name == "toInstant" {
                Time::Instant(nanos)
            } else {
                zoned::at_instant(Class::ZonedDateTime, nanos, &zoned::default_zone(host)?)?
            };
            return Ok(Some(Found::Time(time)));
        }
        ("format", [Arg::Text(pattern), zone @ ..]) => {
            let mut format = date_format::new(host, &pattern.to_output())?;
            match zone {
                [] => {}
                [Arg::Time(Time::Zone(zone))] => format.zone = zone.clone(),
                _ => return Ok(None),
            }
            return Ok(Some(Found::Text(date_format::format(&format, millis)?)));
        }
        ("upto" | "downto", [Arg::Time(Time::Moment(end)), _]) if is_closure(host, values[1]) => {
            return count_to(host, (receiver, millis), (values[0], *end), values[1], name);
        }
        _ => {}
    }
    let zone = host.heap().default_zone()?;
    match (name, args) {
        ("toCalendar", []) => {
            let calendar = Calendar::new(millis, zone);
            return Ok(Some(Found::Time(Time::Calendar(calendar.into()))));
        }
        ("getZoneId" | "getZoneOffset", []) => {
            let calendar = Calendar::new(millis, zone);
            return calendar::zone_of(&calendar, name).map(Some);
        }
        ("getAt", [_]) => {
            return calendar::get_at(host, &Calendar::new(millis, zone), values[0]);
        }
        ("putAt", [Arg::Int(field), Arg::Int(value)]) => {
            let mut calendar = Calendar::new(millis, zone);
            calendar.set(calendar::field(*field)?, *value)?;
            return Ok(Some(set(host, calendar.millis)));
        }
        _ => {}
    }
    let time = OldTime::new(millis, &zone);
    let (year, month, day) = (
        i64::from(time.date.year),
        i64::from(time.date.month) - 1,
        i64::from(time.date.day),
    );
    let milli = millis.rem_euclid(1000);
    let at = |year, month, day, clock| {
        local_time(year, month, day, clock, milli).map(|local| zone.from_old_local(local))
    };
    let clock = [time.hour(), time.minute(), time.second()];
    let found = match (name, args) {
        ("next", []) => Found::Time(Time::Moment(plus_days(&time, &zone, 1)?)),
        ("previous", []) => Found::Time(Time::Moment(plus_days(&time, &zone, -1)?)),
        ("plus", [Arg::Int(days)]) => {
            Found::Time(Time::Moment(plus_days(&time, &zone, (*days).into())?))
        }
        ("minus", [Arg::Int(days)]) => Found::Time(Time::Moment(plus_days(
            &time,
            &zone,
            days.wrapping_neg().into(),
        )?)),
        ("minus", [Arg::Time(Time::Moment(other))]) => {
            let other_time = OldTime::new(*other, &zone);
            match days_between(&time, &other_time, millis > *other) {
                Some(days) => Found::Int(days),
                None => return Ok(None),
            }
        }
        ("clearTime", []) => {
            let start = zone.from_old_local(time.day * DAY);
            set(host, start);
            Found::Value(receiver)
        }
        ("getDateString", []) => Found::Text(date_format::write("M/d/yy", &time)?),
        ("getTimeString", []) => Found::Text(date_format::write("h:mm:ss\u{202f}a", &time)?),
        ("getDateTimeString", []) => {
            Found::Text(date_format::write("M/d/yy, h:mm:ss\u{202f}a", &time)?)
        }
        ("toGMTString", []) if !is_near_cutover(time.day) => {
            let zone = Zone::gmt();
            let time = OldTime::new(millis, &zone);
            Found::Text(date_format::write("d MMM y HH:mm:ss z", &time)?)
        }
        ("getYear", []) => Found::Int(time.year_of_era() - 1900),
        ("getMonth", []) => Found::Int(month as i32),
        ("getDate", []) => Found::Int(day as i32),
        ("getDay", []) => Found::Int(time.day_of_week() as i32),
        ("getHours", []) => Found::Int(clock[0] as i32),
        ("getMinutes", []) => Found::Int(clock[1] as i32),
        ("getSeconds", []) => Found::Int(clock[2] as i32),
        ("getTimezoneOffset", []) => Found::Int(-time.offset.seconds / 60),
        (_, [Arg::Int(new)]) if name.starts_with("set") => {
            let new = i64::from(*new);
            let new = match name {
                "setYear" => at(new + 1900, month, day, clock),
                "setMonth" => at(year, new, day, clock),
                "setDate" => at(year, month, new, clock),
                "setHours" => at(year, month, day, [new, clock[1], clock[2]]),
                "setMinutes" => at(year, month, day, [clock[0], new, clock[2]]),
                "setSeconds" => at(year, month, day, [clock[0], clock[1], new]),
                _ => return Ok(None),
            };
            set(host, new?)
        }
        ("set" | "copyWith" | "updated", [_]) if values[0].is(host.heap(), Class::Map) => {
            let mut calendar = Calendar::new(millis, zone.clone());
            if !calendar::set_all(host, &mut calendar, values[0])? {
                return Ok(None);
            }
            let new = calendar.millis;
            if name == "set" {
                set(host, new)
            } else {
                Found::Time(Time::Moment(new))
            }
        }
        _ if let Some(found) = to_java_time(&time, name, args)? => found,
        // The calendar that Groovy uses here has other numbers for years before 1.
        _ if year < 1 => return Ok(None),
        ("toLocalDate", []) => Found::Time(Time::Date(new_date(year, month + 1, day)?)),
        _ => return Ok(None),
    };
    Ok(Some(found))
}

/// `start.upto(end) { }` and `start.downto(end) { }`
fn count_to(
    host: &mut dyn Host,
    (receiver, start): (Value, i64),
    (last, end): (Value, i64),
    closure: Value,
    name: &str,
) -> Result<Option<Found>> {
    let (up, side) = (
        name == "upto",
        if name == "upto" { "earlier" } else { "later" },
    );
    let is_before = |millis: i64| if up { millis <= end } else { millis >= end };
    if !is_before(start) {
        let (end, start) = (to_java_text(host, last)?, to_java_text(host, receiver)?);
        return Err(Fault::exception(
            "groovy.lang.GroovyRuntimeException",
            format!(
                "The argument ({}) to {name}() cannot be {side} than the value ({}) it's called on.",
                end.to_output(),
                start.to_output()
            ),
        ));
    }
    let mut millis = start;
    while is_before(millis) {
        let kept = host.kept();
        let item = moment(host, millis);
        host.keep(item);
        host.call(closure, &[item])?;
        host.release(kept);
        // The closure can have changed it.
        if let Some(Object::Time(Time::Moment(changed))) = host.object(item) {
            millis = *changed;
        }
        let zone = host.heap().default_zone()?;
        let time = OldTime::new(millis, &zone);
        millis = plus_days(&time, &zone, if up { 1 } else { -1 })?;
    }
    Ok(Some(Found::Null))
}

/// Calls a method of a `TimeZone`.
pub(crate) fn call_zone(zone: &Rc<Zone>, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let offset = |millis: i64| zone.offset_at(millis.div_euclid(1000));
    Ok(Some(match (name, args) {
        ("getID", []) => Found::Text(zone.id.clone()),
        ("getRawOffset", []) => Found::Int(zone.standard() * 1000),
        ("getDSTSavings", []) => Found::Int(zone.savings() * 1000),
        ("useDaylightTime", []) => Found::Boolean(zone.savings() != 0),
        ("observesDaylightTime", []) => {
            Found::Boolean(zone.savings() != 0 || offset(now()).is_daylight_saving)
        }
        ("inDaylightTime", [Arg::Time(Time::Moment(millis))]) => {
            Found::Boolean(offset(*millis).is_daylight_saving)
        }
        ("getOffset", [millis]) if let Some(millis) = millis.long() => {
            Found::Int(offset(millis).seconds * 1000)
        }
        // 0 is `TimeZone.SHORT`.
        (
            "getDisplayName",
            [Arg::Boolean(daylight), Arg::Int(0)]
            | [
                Arg::Boolean(daylight),
                Arg::Int(0),
                Arg::Time(Time::Locale(_)),
            ],
        ) => Found::Text(zone.names[usize::from(*daylight)].clone()),
        ("clone", []) => Found::Time(Time::Zone(zone.clone())),
        ("toZoneId", []) => Found::Time(Time::ZoneId(zoned::of_time_zone(zone)?)),
        ("toZoneOffset", [] | [Arg::Time(Time::Instant(_))]) => {
            let nanos = match args {
                [Arg::Time(Time::Instant(nanos))] => *nanos,
                _ => system_nanos().into(),
            };
            let second = nanos.div_euclid(SECOND.into()) as i64;
            let offset = zoned::of_time_zone(zone)?.offset_at(second);
            Found::Time(Time::ZoneId(ZoneId::Offset(offset)))
        }
        _ => return Ok(None),
    }))
}

/// What `toDate()` returns for a date and time in nanoseconds on a clock in a zone.
pub(crate) fn from_local(date: Date, nanos: i64, zone: &Zone) -> Option<Found> {
    if date.year < 1 {
        return None;
    }
    let day = old_day(date.year.into(), i64::from(date.month) - 1, date.day.into());
    // Java also overflows for years that are far away.
    let local = day.wrapping_mul(DAY).wrapping_add(nanos / 1_000_000);
    let millis = zone.from_old_local(local);
    Some(Found::Time(Time::Moment(millis)))
}

/// What `toDate()` returns for a date or time of `java.time`.
pub(crate) fn from_time(host: &dyn Host, time: &Time) -> Result<Option<Found>> {
    if host.heap().has_java {
        return host.unsupported("toDate() for scripts that can use Java");
    }
    let zone = host.heap().default_zone()?;
    let (day, nanos) = match time {
        Time::Date(date) => (Some(*date), 0),
        Time::DateTime(date, nanos) => (Some(*date), *nanos),
        Time::Clock(nanos) => (None, *nanos),
        _ => return zoned::to_date(time),
    };
    let date = day.unwrap_or_else(|| from_old_day(OldTime::new(now(), &zone).day));
    Ok(from_local(date, nanos, &zone))
}
