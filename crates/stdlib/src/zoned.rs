//! The classes of `java.time` that know a time zone or an offset from UTC.

use std::rc::Rc;

use rustgroovy_runtime::calendar::{clamped, epoch_day};
use rustgroovy_runtime::{
    Class, Date, DateTimeFormatter, Fault, Host, Local, Result, SECOND, Time, Zone, ZoneId,
    ZonedDateTime,
};

use crate::date::{self, system_nanos};
use crate::time::{
    Arg, DAY, DAYS_UNIT, Field, Found, call_temporal, date_error, long, new_clock, new_date,
    of_epoch_day, plus_amount, truncated, unable_to_obtain, unit_length, unit_method,
    unsupported_unit,
};
use crate::{time, time_format};

/// The first and the last second of an `Instant`.
const LIMITS: (i64, i64) = (-31_557_014_167_219_200, 31_556_889_864_403_199);
const MAX_OFFSET: i32 = 18 * 3600;

fn new_instant(nanos: i128) -> Result<Time> {
    let second = long(nanos.div_euclid(SECOND.into()))?;
    if !(LIMITS.0..=LIMITS.1).contains(&second) {
        return Err(date_error("Instant exceeds minimum or maximum instant"));
    }
    Ok(Time::Instant(nanos))
}

/// What a clock in a zone shows at a time in nanoseconds since 1970.
pub(crate) fn of_instant(nanos: i128, zone: &ZoneId) -> Result<ZonedDateTime> {
    let offset = zone.offset_at(nanos.div_euclid(SECOND.into()) as i64);
    let local = nanos + i128::from(offset) * i128::from(SECOND);
    Ok(ZonedDateTime {
        date: of_epoch_day(local.div_euclid(DAY.into()) as i64)?,
        clock: local.rem_euclid(DAY.into()) as i64,
        offset,
        zone: zone.clone(),
    })
}

fn local_second(date: Date, clock: i64) -> i64 {
    epoch_day(date) * (DAY / SECOND) + clock / SECOND
}

/// `ZonedDateTime.ofLocal(dateTime, zone, preferred)`
pub(crate) fn of_local(
    date: Date,
    clock: i64,
    zone: &ZoneId,
    preferred: Option<i32>,
) -> Result<ZonedDateTime> {
    let (mut date, mut clock) = (date, clock);
    let offset = match zone {
        ZoneId::Offset(offset) => *offset,
        ZoneId::Region(region) => match region.offsets_of(local_second(date, clock)) {
            Local::Once(offset) => offset.seconds,
            Local::Never { before, after, .. } => {
                let gap = i64::from(after.seconds - before.seconds) * SECOND;
                let moved = time::plus(&Time::DateTime(date, clock), gap, time::NANOS)?;
                if let Time::DateTime(new_date, new_clock) = moved {
                    (date, clock) = (new_date, new_clock);
                }
                after.seconds
            }
            Local::Twice { after, .. } if preferred == Some(after.seconds) => after.seconds,
            Local::Twice { before, .. } => before.seconds,
        },
    };
    Ok(ZonedDateTime {
        date,
        clock,
        offset,
        zone: zone.clone(),
    })
}

fn is_valid_offset(zone: &ZoneId, second: i64, offset: i32) -> bool {
    match zone {
        ZoneId::Offset(own) => *own == offset,
        ZoneId::Region(region) => match region.offsets_of(second) {
            Local::Once(own) => own.seconds == offset,
            Local::Never { .. } => false,
            Local::Twice { before, after } => [before.seconds, after.seconds].contains(&offset),
        },
    }
}

pub(crate) fn zoned(value: ZonedDateTime) -> Time {
    Time::Zoned(Rc::new(value))
}

fn offset_date_time(value: &ZonedDateTime) -> Time {
    Time::OffsetDateTime(value.date, value.clock, value.offset)
}

/// `LocalDate.ofInstant(instant, zone)` and the same for the other classes.
pub(crate) fn at_instant(class: Class, nanos: i128, zone: &ZoneId) -> Result<Time> {
    if class == Class::LocalTime {
        let offset = zone.offset_at(nanos.div_euclid(SECOND.into()) as i64);
        let local = nanos + i128::from(offset) * i128::from(SECOND);
        return Ok(Time::Clock(local.rem_euclid(DAY.into()) as i64));
    }
    let value = of_instant(nanos, zone)?;
    Ok(match class {
        Class::LocalDate => Time::Date(value.date),
        Class::LocalDateTime => Time::DateTime(value.date, value.clock),
        Class::OffsetDateTime => offset_date_time(&value),
        _ => zoned(value),
    })
}

/// `new` as the local time of a `ZonedDateTime` or `OffsetDateTime`.
fn with_local(value: &Time, new: &Time) -> Result<Time> {
    Ok(match (value, new) {
        (Time::Zoned(old), Time::DateTime(date, clock)) => {
            zoned(of_local(*date, *clock, &old.zone, Some(old.offset))?)
        }
        (Time::OffsetDateTime(_, _, offset), Time::DateTime(date, clock)) => {
            Time::OffsetDateTime(*date, *clock, *offset)
        }
        _ => new.clone(),
    })
}

/// `value.plus(count, unit)`
pub(crate) fn plus(value: &Time, count: i64, unit: u8) -> Result<Time> {
    if let Time::Instant(nanos) = value {
        if unit > DAYS_UNIT {
            return Err(unsupported_unit(unit));
        }
        let added = i128::from(count) * unit_length(unit);
        long(added.div_euclid(SECOND.into()))?;
        return new_instant(nanos + added);
    }
    let Some((date, clock)) = local(value) else {
        return Ok(value.clone());
    };
    let moved = time::plus(&Time::DateTime(date, clock), count, unit)?;
    if let (Time::Zoned(old), Time::DateTime(date, clock)) = (value, &moved)
        && unit < DAYS_UNIT
    {
        let moved = Time::OffsetDateTime(*date, *clock, old.offset);
        let nanos = moved.instant().unwrap_or(0);
        return of_instant(nanos, &old.zone).map(zoned);
    }
    with_local(value, &moved)
}

/// The date and time that the clock of a value shows.
pub(crate) fn local(value: &Time) -> Option<(Date, i64)> {
    match value {
        Time::Zoned(zoned) => Some((zoned.date, zoned.clock)),
        Time::OffsetDateTime(date, clock, _) => Some((*date, *clock)),
        _ => None,
    }
}

fn instant_like(start: &Time, end: &Time) -> Result<i128> {
    let known = match end {
        Time::Instant(_) if !matches!(start, Time::Instant(_)) => None,
        _ => end.instant(),
    };
    known.ok_or_else(|| unable_to_obtain(start.class(), end))
}

/// The time of `end` on the clock of `start`, or `None` if that has none.
fn end_on_clock(start: &Time, end: i128) -> Result<Option<Time>> {
    let zone = match start {
        Time::Zoned(zoned) => zoned.zone.clone(),
        Time::OffsetDateTime(_, _, offset) => ZoneId::Offset(*offset),
        _ => return Ok(None),
    };
    let end = at_instant(Class::LocalDateTime, end, &zone);
    end.map(Some)
        .map_err(|_| Fault::unsupported("times this far away"))
}

pub(crate) fn nanos_between(start: &Time, end: &Time) -> Result<i128> {
    let end = instant_like(start, end)?;
    end_on_clock(start, end)?;
    Ok(end - start.instant().unwrap_or(0))
}

/// `start.until(end, unit)`
pub(crate) fn until(start: &Time, end: &Time, unit: u8) -> Result<i64> {
    let end = instant_like(start, end)?;
    match (local(start), end_on_clock(start, end)?) {
        (Some((date, clock)), Some(end)) if unit >= DAYS_UNIT => {
            time::until(&Time::DateTime(date, clock), &end, unit)
        }
        (None, _) if unit > DAYS_UNIT => Err(unsupported_unit(unit)),
        _ => long((end - start.instant().unwrap_or(0)) / unit_length(unit)),
    }
}

pub(crate) fn call(value: &Time, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    if let (Some((add, unit)), [count]) = (unit_method(name), args)
        && let Some(count) = count.long()
    {
        let known = match value {
            Time::Instant(_) => [time::NANOS, time::MILLIS, time::SECONDS].contains(&unit),
            _ => matches!(unit, time::NANOS | time::SECONDS..=5 | DAYS_UNIT..=time::YEARS),
        };
        if !known {
            return Ok(None);
        }
        let step = if add { time::plus } else { time::minus };
        return step(value, count, unit).map(|time| Some(Found::Time(time)));
    }
    let same = |other: &Time| other.class() == value.class();
    let step = if name == "plus" {
        time::plus
    } else {
        time::minus
    };
    let time = match (name, args) {
        ("plus" | "minus", [count]) if let Some(count) = count.long() => {
            step(value, count, time::SECONDS)?
        }
        ("plus" | "minus", [count, Arg::Time(Time::Unit(unit))])
            if let Some(count) = count.long() =>
        {
            step(value, count, *unit)?
        }
        ("plus" | "minus", [Arg::Time(amount @ (Time::Duration(_) | Time::Period { .. }))]) => {
            match (value, amount, local(value)) {
                // A `Period` only looks for the offset after all of its parts.
                (Time::Zoned(_), Time::Period { .. }, Some((date, clock))) => {
                    let start = Time::DateTime(date, clock);
                    with_local(value, &plus_amount(&start, amount, name == "plus")?)?
                }
                _ => plus_amount(value, amount, name == "plus")?,
            }
        }
        ("next", []) => time::plus(value, 1, time::SECONDS)?,
        ("previous", []) => time::plus(value, -1, time::SECONDS)?,
        ("rightShift", [Arg::Time(other)]) if time::is_temporal(other) => {
            if !same(other) {
                return Err(time::different_classes());
            }
            Time::Duration(nanos_between(value, other)?)
        }
        ("until", [Arg::Time(end), Arg::Time(Time::Unit(unit))]) if time::is_temporal(end) => {
            return until(value, end, *unit).map(|count| Some(Found::Long(count)));
        }
        ("isBefore" | "isAfter" | "isEqual", [Arg::Time(other)])
            if same(other) && (name != "isEqual" || local(value).is_some()) =>
        {
            let order = value.instant().cmp(&other.instant());
            return Ok(Some(Found::Boolean(match name {
                "isBefore" => order.is_lt(),
                "isAfter" => order.is_gt(),
                _ => order.is_eq(),
            })));
        }
        _ => {
            return match value {
                Time::Instant(nanos) => call_instant(*nanos, name, args),
                _ => call_date_time(value, name, args),
            };
        }
    };
    Ok(Some(Found::Time(time)))
}

fn call_instant(nanos: i128, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let time = match (name, args) {
        ("getEpochSecond", []) => {
            return Ok(Some(Found::Long(nanos.div_euclid(SECOND.into()) as i64)));
        }
        ("getNano", []) => return Ok(Some(Found::Int(nanos.rem_euclid(SECOND.into()) as i32))),
        ("toEpochMilli", []) => {
            return long(nanos.div_euclid(1_000_000)).map(|millis| Some(Found::Long(millis)));
        }
        ("toDate", []) => Time::Moment(long(nanos.div_euclid(1_000_000))?),
        ("atZone", [Arg::Time(Time::ZoneId(zone))]) => zoned(of_instant(nanos, zone)?),
        ("atOffset", [Arg::Time(Time::ZoneId(zone @ ZoneId::Offset(_)))]) => {
            offset_date_time(&of_instant(nanos, zone)?)
        }
        ("until", [Arg::Time(Time::Instant(end))]) => Time::Duration(end - nanos),
        ("with", [Arg::Time(new @ Time::Instant(_))]) => new.clone(),
        ("truncatedTo", [Arg::Time(Time::Unit(unit))]) => {
            let clock = nanos.rem_euclid(DAY.into());
            Time::Instant(nanos - clock + truncated(clock, *unit)?)
        }
        _ => return Ok(None),
    };
    Ok(Some(Found::Time(time)))
}

/// The methods that `ZonedDateTime` and `OffsetDateTime` share.
fn call_date_time(value: &Time, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let (Some((date, clock)), Some(nanos)) = (local(value), value.instant()) else {
        return Ok(None);
    };
    let shown = Time::DateTime(date, clock);
    let time = match (name, args) {
        ("toInstant", []) => Time::Instant(nanos),
        ("toEpochSecond", []) => {
            return Ok(Some(Found::Long(nanos.div_euclid(SECOND.into()) as i64)));
        }
        ("toLocalDateTime", []) => shown,
        ("toLocalDate", []) => Time::Date(date),
        ("toLocalTime", []) => Time::Clock(clock),
        ("format", [formatter]) if let Some(formatter) = formatter.formatter()? => {
            let DateTimeFormatter { pattern, zone } = &*formatter;
            return time_format::format(value, pattern, zone.as_ref())
                .map(|text| Some(Found::Text(text)));
        }
        ("getDateString" | "getTimeString" | "getDateTimeString", []) => {
            let is_zoned = matches!(value, Time::Zoned(_));
            let pattern = match (name, is_zoned) {
                ("getDateString", true) => "ISO_LOCAL_DATE",
                ("getDateString", false) => "ISO_OFFSET_DATE",
                ("getTimeString", true) => "ISO_LOCAL_TIME",
                ("getTimeString", false) => "ISO_OFFSET_TIME",
                (_, true) => "ISO_LOCAL_DATE_TIME",
                (_, false) => "ISO_OFFSET_DATE_TIME",
            };
            let mut text = time_format::format(value, pattern, None)?;
            if is_zoned {
                text += &time_format::format(value, "z", None)?;
            }
            return Ok(Some(Found::Text(text)));
        }
        ("with", [Arg::Time(Time::Instant(nanos))]) => match value {
            Time::Zoned(old) => zoned(of_instant(*nanos, &old.zone)?),
            Time::OffsetDateTime(_, _, offset) => {
                offset_date_time(&of_instant(*nanos, &ZoneId::Offset(*offset))?)
            }
            _ => return Ok(None),
        },
        ("truncatedTo" | "clearTime", _) => {
            return changed_locally(value, &shown, name, args);
        }
        _ => {
            let found = match value {
                Time::Zoned(own) => call_zoned(own, nanos, name, args)?,
                Time::OffsetDateTime(_, _, offset) => {
                    call_with_offset(value, *offset, nanos, name, args)?
                }
                _ => None,
            };
            let is_shared =
                found.is_none() && (name.starts_with("get") || name.starts_with("with"));
            return if is_shared {
                changed_locally(value, &shown, name, args)
            } else {
                Ok(found)
            };
        }
    };
    Ok(Some(Found::Time(time)))
}

/// Calls a method of the local time, and takes over the new one if it returns one.
fn changed_locally(value: &Time, shown: &Time, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    Ok(match call_temporal(shown, name, args)? {
        Some(Found::Time(new)) => Some(Found::Time(with_local(value, &new)?)),
        found => found,
    })
}

fn call_zoned(own: &ZonedDateTime, nanos: i128, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let with_offset = |offset| ZonedDateTime {
        offset,
        ..own.clone()
    };
    let twice = || match &own.zone {
        ZoneId::Offset(_) => None,
        ZoneId::Region(region) => match region.offsets_of(local_second(own.date, own.clock)) {
            Local::Twice { before, after } => Some((before.seconds, after.seconds)),
            _ => None,
        },
    };
    let new = match (name, args) {
        ("getZone", []) => return Ok(Some(Found::Time(Time::ZoneId(own.zone.clone())))),
        ("getOffset", []) => {
            return Ok(Some(Found::Time(Time::ZoneId(ZoneId::Offset(own.offset)))));
        }
        ("toOffsetDateTime", []) => return Ok(Some(Found::Time(offset_date_time(own)))),
        ("withZoneSameInstant", [Arg::Time(Time::ZoneId(zone))]) if *zone == own.zone => {
            own.clone()
        }
        ("withZoneSameInstant", [Arg::Time(Time::ZoneId(zone))]) => of_instant(nanos, zone)?,
        ("withZoneSameLocal", [Arg::Time(Time::ZoneId(zone))]) => {
            of_local(own.date, own.clock, zone, Some(own.offset))?
        }
        ("withFixedOffsetZone", []) => ZonedDateTime {
            zone: ZoneId::Offset(own.offset),
            ..own.clone()
        },
        ("withEarlierOffsetAtOverlap", []) => {
            with_offset(twice().map_or(own.offset, |offsets| offsets.0))
        }
        ("withLaterOffsetAtOverlap", []) => {
            with_offset(twice().map_or(own.offset, |offsets| offsets.1))
        }
        ("with", [Arg::Time(Time::OffsetDateTime(date, clock, offset))]) => {
            of_local(*date, *clock, &own.zone, Some(*offset))?
        }
        ("with", [Arg::Time(Time::ZoneId(ZoneId::Offset(offset)))]) => {
            let second = local_second(own.date, own.clock);
            if is_valid_offset(&own.zone, second, *offset) {
                with_offset(*offset)
            } else {
                own.clone()
            }
        }
        _ => return Ok(None),
    };
    Ok(Some(Found::Time(zoned(new))))
}

fn call_with_offset(
    value: &Time,
    offset: i32,
    nanos: i128,
    name: &str,
    args: &[Arg],
) -> Result<Option<Found>> {
    let Some((date, clock)) = local(value) else {
        return Ok(None);
    };
    Ok(Some(Found::Time(match (name, args) {
        ("getOffset", []) => Time::ZoneId(ZoneId::Offset(offset)),
        ("toZonedDateTime", []) => zoned(of_local(date, clock, &ZoneId::Offset(offset), None)?),
        ("atZoneSameInstant", [Arg::Time(Time::ZoneId(zone))]) => zoned(of_instant(nanos, zone)?),
        ("atZoneSimilarLocal", [Arg::Time(Time::ZoneId(zone))]) => {
            zoned(of_local(date, clock, zone, Some(offset))?)
        }
        ("withOffsetSameInstant", [Arg::Time(Time::ZoneId(ZoneId::Offset(new)))]) => {
            let shown = Time::DateTime(date, clock);
            let moved = time::plus(&shown, (new - offset).into(), time::SECONDS)?;
            with_local(&Time::OffsetDateTime(date, clock, *new), &moved)?
        }
        ("withOffsetSameLocal" | "with", [Arg::Time(Time::ZoneId(ZoneId::Offset(new)))]) => {
            Time::OffsetDateTime(date, clock, *new)
        }
        ("with", [Arg::Time(new @ Time::OffsetDateTime(..))]) => new.clone(),
        _ => return Ok(None),
    })))
}

/// The methods of `LocalDate`, `LocalTime` and `LocalDateTime` that take a zone.
pub(crate) fn call_local(value: &Time, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let (time, second) = match (value, name, args) {
        (Time::Date(date), "atStartOfDay", [Arg::Time(Time::ZoneId(zone))]) => {
            let midnight = local_second(*date, 0);
            if let ZoneId::Region(region) = zone
                && let Local::Never { at, .. } = region.offsets_of(midnight)
            {
                let start = of_instant(i128::from(at) * i128::from(SECOND), zone)?;
                return Ok(Some(Found::Time(zoned(start))));
            }
            (zoned(of_local(*date, 0, zone, None)?), false)
        }
        (
            Time::DateTime(date, clock),
            "atOffset" | "leftShift",
            [Arg::Time(Time::ZoneId(ZoneId::Offset(offset)))],
        ) => (Time::OffsetDateTime(*date, *clock, *offset), false),
        (Time::DateTime(date, clock), "atZone" | "leftShift", [Arg::Time(Time::ZoneId(zone))]) => {
            (zoned(of_local(*date, *clock, zone, None)?), false)
        }
        (
            Time::DateTime(date, clock),
            "toInstant" | "toEpochSecond",
            [Arg::Time(Time::ZoneId(ZoneId::Offset(offset)))],
        ) => (
            Time::OffsetDateTime(*date, *clock, *offset),
            name == "toEpochSecond",
        ),
        (
            Time::Date(date),
            "toEpochSecond",
            [
                Arg::Time(Time::Clock(clock)),
                Arg::Time(Time::ZoneId(ZoneId::Offset(offset))),
            ],
        )
        | (
            Time::Clock(clock),
            "toEpochSecond",
            [
                Arg::Time(Time::Date(date)),
                Arg::Time(Time::ZoneId(ZoneId::Offset(offset))),
            ],
        ) => (Time::OffsetDateTime(*date, *clock, *offset), true),
        _ => return Ok(None),
    };
    let nanos = time.instant().unwrap_or(0);
    Ok(Some(if second {
        Found::Long(nanos.div_euclid(SECOND.into()) as i64)
    } else if name == "toInstant" {
        Found::Time(Time::Instant(nanos))
    } else {
        Found::Time(time)
    }))
}

pub(crate) fn call_zone(zone: &ZoneId, name: &str, args: &[Arg]) -> Result<Option<Found>> {
    let time = match (name, args) {
        ("getId", []) => return Ok(Some(Found::Text(zone.to_string()))),
        ("getTotalSeconds" | "getHours" | "getMinutes" | "getSeconds", [])
            if let ZoneId::Offset(offset) = zone =>
        {
            return Ok(Some(Found::Int(match name {
                "getTotalSeconds" => *offset,
                "getHours" => offset / 3600,
                "getMinutes" => offset / 60 % 60,
                _ => offset % 60,
            })));
        }
        ("normalized", []) => Time::ZoneId(match zone {
            ZoneId::Region(region) if let Some(offset) = region.only_offset() => {
                ZoneId::Offset(offset)
            }
            _ => zone.clone(),
        }),
        ("getOffset", []) => {
            let now = system_nanos().div_euclid(SECOND);
            Time::ZoneId(ZoneId::Offset(zone.offset_at(now)))
        }
        ("getOffset", [Arg::Time(Time::Instant(nanos))]) => {
            let second = nanos.div_euclid(SECOND.into()) as i64;
            Time::ZoneId(ZoneId::Offset(zone.offset_at(second)))
        }
        ("leftShift", [Arg::Time(value @ Time::DateTime(..))]) => {
            return call_local(value, name, &[Arg::Time(Time::ZoneId(zone.clone()))]);
        }
        ("toTimeZone", []) => Time::Zone(Rc::new(match zone {
            // Groovy leaves out the seconds.
            ZoneId::Offset(offset) if offset / 60 == 0 => Zone::gmt(),
            ZoneId::Offset(offset) => time_zone(&ZoneId::Offset(offset / 60 * 60)),
            ZoneId::Region(_) => time_zone(zone),
        })),
        _ => return Ok(None),
    };
    Ok(Some(Found::Time(time)))
}

/// `TimeZone.getTimeZone(zone)`
pub(crate) fn time_zone(zone: &ZoneId) -> Zone {
    let id = match zone {
        ZoneId::Offset(0) => "UTC".to_owned(),
        ZoneId::Offset(_) => format!("GMT{zone}"),
        ZoneId::Region(region) => {
            let offset = region
                .id
                .strip_prefix("UTC")
                .or(region.id.strip_prefix("UT"));
            match offset.filter(|offset| offset.starts_with(['+', '-'])) {
                Some(offset) => format!("GMT{offset}"),
                None => region.id.clone(),
            }
        }
    };
    Zone::of_time_zone(&id).unwrap_or_else(Zone::gmt)
}

/// `timeZone.toZoneId()`
pub(crate) fn of_time_zone(zone: &Zone) -> Result<ZoneId> {
    if Zone::find(&zone.id).is_none() && !zone.id.starts_with("GMT") {
        let feature = format!("the ZoneId of the old time zone {}", zone.id);
        return Err(Fault::unsupported(feature));
    }
    zone_id(&zone.id)
}

/// `ZoneId.systemDefault()`
pub(crate) fn default_zone(host: &dyn Host) -> Result<ZoneId> {
    of_time_zone(&*host.heap().default_zone()?)
}

/// `ZoneId.of(id)`
pub(crate) fn zone_id(id: &str) -> Result<ZoneId> {
    if id.chars().count() <= 1 || id.starts_with(['+', '-']) {
        return offset_of(id).map(ZoneId::Offset);
    }
    let prefix = ["UTC", "GMT", "UT"]
        .into_iter()
        .find(|prefix| id.starts_with(prefix));
    if let Some(prefix) = prefix {
        let rest = &id[prefix.len()..];
        if rest.is_empty() {
            return Ok(region(prefix, 0));
        }
        if rest.starts_with(['+', '-']) {
            let offset = offset_of(rest)
                .map_err(|_| date_error(format!("Invalid ID for offset-based ZoneId: {id}")))?;
            return Ok(region(prefix, offset));
        }
    }
    let is_allowed = |c: char| c.is_ascii_alphanumeric() || "~/._+-".contains(c);
    if !id.starts_with(|c: char| c.is_ascii_alphabetic()) || !id.chars().all(is_allowed) {
        let message = format!("Invalid ID for region-based ZoneId, invalid format: {id}");
        return Err(date_error(message));
    }
    match Zone::find(id) {
        Some(zone) => Ok(ZoneId::Region(Rc::new(zone))),
        None => Err(Fault::exception(
            "java.time.zone.ZoneRulesException",
            format!("Unknown time-zone ID: {id}"),
        )),
    }
}

/// A region such as `UTC` or `GMT+03:00`.
pub(crate) fn region(prefix: &str, offset: i32) -> ZoneId {
    let id = match offset {
        0 => prefix.to_owned(),
        _ => format!("{prefix}{}", ZoneId::Offset(offset)),
    };
    ZoneId::Region(Rc::new(Zone::fixed(id, offset)))
}

/// `ZoneOffset.of(id)`
fn offset_of(id: &str) -> Result<i32> {
    if id == "Z" {
        return Ok(0);
    }
    let mut letters: Vec<char> = id.chars().collect();
    if letters.len() == 2 {
        letters.insert(1, '0');
    }
    let error = |reason: &str| {
        let id: String = letters.iter().collect();
        date_error(format!("Invalid ID for ZoneOffset, {reason}: {id}"))
    };
    // Where the digits are, and whether there is a colon before them.
    let places: &[(usize, bool)] = match letters.len() {
        3 => &[(1, false)],
        5 => &[(1, false), (3, false)],
        6 => &[(1, false), (4, true)],
        7 => &[(1, false), (3, false), (5, false)],
        9 => &[(1, false), (4, true), (7, true)],
        _ => return Err(error("invalid format")),
    };
    let mut parts = [0; 3];
    for (part, (at, has_colon)) in parts.iter_mut().zip(places) {
        if *has_colon && letters[at - 1] != ':' {
            return Err(error("colon not found when expected"));
        }
        let digit = |at: usize| letters[at].to_digit(10).map(|digit| digit as i32);
        *part = match (digit(*at), digit(at + 1)) {
            (Some(tens), Some(ones)) => tens * 10 + ones,
            _ => return Err(error("non numeric characters found")),
        };
    }
    match letters[0] {
        '+' => new_offset(parts),
        '-' => new_offset(parts.map(|part| -part)),
        _ => Err(error("plus/minus not found when expected")),
    }
}

/// `ZoneOffset.ofHoursMinutesSeconds(hours, minutes, seconds)`
fn new_offset([hours, minutes, seconds]: [i32; 3]) -> Result<i32> {
    let check = |name: &str, value: i32, max: i32| {
        if (-max..=max).contains(&value) {
            return Ok(());
        }
        Err(date_error(format!(
            "Zone offset {name} not in valid range: value {value} is not in the range -{max} to \
             {max}"
        )))
    };
    check("hours", hours, 18)?;
    let small = [minutes, seconds];
    for (sign, name) in [(1, "positive"), (-1, "negative")] {
        if hours.signum() == sign && small.iter().any(|part| part.signum() == -sign) {
            return Err(date_error(format!(
                "Zone offset minutes and seconds must be {name} because hours is {name}"
            )));
        }
    }
    if minutes.signum() * seconds.signum() < 0 {
        let message = "Zone offset minutes and seconds must have the same sign";
        return Err(date_error(message));
    }
    check("minutes", minutes, 59)?;
    check("seconds", seconds, 59)?;
    offset_of_seconds(hours * 3600 + minutes * 60 + seconds)
}

/// `ZoneOffset.ofTotalSeconds(seconds)`
pub(crate) fn offset_of_seconds(seconds: i32) -> Result<i32> {
    if (-MAX_OFFSET..=MAX_OFFSET).contains(&seconds) {
        return Ok(seconds);
    }
    let message = "Zone offset not in valid range: -18:00 to +18:00";
    Err(date_error(message))
}

/// `Class.NAME`
pub(crate) fn static_property(class: Class, name: &str) -> Option<Time> {
    let edge =
        |seconds: i64, nano: i64| i128::from(seconds) * i128::from(SECOND) + i128::from(nano);
    Some(match (class, name) {
        (Class::Instant, "EPOCH") => Time::Instant(0),
        (Class::Instant, "MIN") => Time::Instant(edge(LIMITS.0, 0)),
        (Class::Instant, "MAX") => Time::Instant(edge(LIMITS.1, SECOND - 1)),
        (Class::ZoneOffset, "UTC") => Time::ZoneId(ZoneId::Offset(0)),
        (Class::ZoneOffset, "MIN") => Time::ZoneId(ZoneId::Offset(-MAX_OFFSET)),
        (Class::ZoneOffset, "MAX") => Time::ZoneId(ZoneId::Offset(MAX_OFFSET)),
        (Class::OffsetDateTime, "MIN") => {
            Time::OffsetDateTime(clamped(-999_999_999, 1, 1), 0, MAX_OFFSET)
        }
        (Class::OffsetDateTime, "MAX") => {
            Time::OffsetDateTime(clamped(999_999_999, 12, 31), DAY - 1, -MAX_OFFSET)
        }
        _ => return None,
    })
}

/// `Instant.name(args)`
pub(crate) fn new_instant_of(name: &str, args: &[Arg]) -> Result<Option<Time>> {
    let second = i128::from(SECOND);
    let count = args.first().and_then(Arg::long).map(i128::from);
    Ok(Some(match (name, args) {
        ("now", []) => Time::Instant(system_nanos().into()),
        ("parse", [Arg::Text(text)]) => new_instant(time_format::parse_instant(text)?)?,
        ("ofEpochMilli", [_]) if let Some(count) = count => new_instant(count * 1_000_000)?,
        ("ofEpochSecond", [_]) if let Some(count) = count => new_instant(count * second)?,
        ("ofEpochSecond", [_, nanos]) if let (Some(count), Some(nanos)) = (count, nanos.long()) => {
            new_instant(count * second + i128::from(nanos))?
        }
        _ => return Ok(None),
    }))
}

/// `ZoneId.name(args)` and `ZoneOffset.name(args)`
pub(crate) fn new_zone(
    host: &dyn Host,
    class: Class,
    name: &str,
    args: &[Arg],
) -> Result<Option<Time>> {
    let numbers: Option<Vec<i32>> = args.iter().map(Arg::int).collect();
    let numbers = numbers.as_deref();
    let zone = match (class, name, args) {
        (Class::ZoneOffset, "systemDefault", []) => {
            let now = system_nanos().div_euclid(SECOND);
            ZoneId::Offset(default_zone(host)?.offset_at(now))
        }
        (_, "systemDefault", []) => default_zone(host)?,
        (Class::ZoneOffset, "of", [Arg::Text(id)]) => ZoneId::Offset(offset_of(&id.to_output())?),
        (_, "of", [Arg::Text(id)]) => zone_id(&id.to_output())?,
        (
            _,
            "ofOffset",
            [
                Arg::Text(prefix),
                Arg::Time(Time::ZoneId(ZoneId::Offset(offset))),
            ],
        ) => match &*prefix.to_output() {
            "" => ZoneId::Offset(*offset),
            prefix @ ("GMT" | "UTC" | "UT") => region(prefix, *offset),
            prefix => {
                return Err(Fault::illegal_argument(format!(
                    "prefix should be GMT, UTC or UT, is: {prefix}"
                )));
            }
        },
        (Class::ZoneOffset, _, _) => ZoneId::Offset(match (name, numbers) {
            ("ofHours", Some(&[hours])) => new_offset([hours, 0, 0])?,
            ("ofHoursMinutes", Some(&[hours, minutes])) => new_offset([hours, minutes, 0])?,
            ("ofHoursMinutesSeconds", Some(&[hours, minutes, seconds])) => {
                new_offset([hours, minutes, seconds])?
            }
            ("ofTotalSeconds", Some(&[seconds])) => offset_of_seconds(seconds)?,
            _ => return Ok(None),
        }),
        _ => return Ok(None),
    };
    Ok(Some(Time::ZoneId(zone)))
}

/// `ZonedDateTime.name(args)` and `OffsetDateTime.name(args)`
pub(crate) fn new_date_time(
    host: &dyn Host,
    class: Class,
    name: &str,
    args: &[Arg],
) -> Result<Option<Time>> {
    match (name, args) {
        ("now", []) => {
            return at_instant(class, system_nanos().into(), &default_zone(host)?).map(Some);
        }
        ("parse", [Arg::Text(text)]) => {
            let pattern = match class {
                Class::OffsetDateTime => "ISO_OFFSET_DATE_TIME",
                _ => "ISO_ZONED_DATE_TIME",
            };
            return time_format::parse(text, pattern, None, class).map(Some);
        }
        ("parse", [Arg::Text(text), formatter])
            if let Some(formatter) = formatter.formatter()? =>
        {
            let DateTimeFormatter { pattern, zone } = &*formatter;
            return time_format::parse(text, pattern, zone.as_ref(), class).map(Some);
        }
        _ => {}
    }
    let (preferred, zone, rest) = match (name, args) {
        ("ofLocal", [rest @ .., Arg::Time(Time::ZoneId(zone)), Arg::Null]) => (None, zone, rest),
        (
            "ofLocal",
            [
                rest @ ..,
                Arg::Time(Time::ZoneId(zone)),
                Arg::Time(Time::ZoneId(ZoneId::Offset(offset))),
            ],
        )
        | (
            "ofStrict" | "ofInstant",
            [
                rest @ ..,
                Arg::Time(Time::ZoneId(ZoneId::Offset(offset))),
                Arg::Time(Time::ZoneId(zone)),
            ],
        ) => (Some(*offset), zone, rest),
        ("of" | "ofInstant", [rest @ .., Arg::Time(Time::ZoneId(zone))]) => (None, zone, rest),
        _ => return Ok(None),
    };
    if class == Class::OffsetDateTime
        && (preferred.is_some() || name == "of" && matches!(zone, ZoneId::Region(_)))
    {
        return Ok(None);
    }
    let (date, clock) = match (name, rest) {
        ("ofInstant", [Arg::Time(Time::Instant(nanos))]) if preferred.is_none() => {
            return at_instant(class, *nanos, zone).map(Some);
        }
        ("ofInstant", _) if preferred.is_none() => return Ok(None),
        (_, [Arg::Time(Time::DateTime(date, clock))]) => (*date, *clock),
        ("of", [Arg::Time(Time::Date(date)), Arg::Time(Time::Clock(clock))]) => (*date, *clock),
        ("of", [_, _, _, _, _, _, _]) => {
            let numbers: Option<Vec<i64>> =
                rest.iter().map(|arg| arg.int().map(i64::from)).collect();
            let Some(&[year, month, day, hour, minute, second, nano]) = numbers.as_deref() else {
                return Ok(None);
            };
            let date = new_date(year, month, day)?;
            (date, new_clock(hour, minute, second, nano)?)
        }
        _ => return Ok(None),
    };
    if class == Class::OffsetDateTime {
        return Ok(Some(Time::OffsetDateTime(date, clock, zone.offset_at(0))));
    }
    let second = local_second(date, clock);
    let value = match (name, preferred) {
        ("ofInstant" | "ofStrict", Some(offset)) if is_valid_offset(zone, second, offset) => {
            ZonedDateTime {
                date,
                clock,
                offset,
                zone: zone.clone(),
            }
        }
        ("ofInstant", Some(offset)) => {
            let nanos = Time::OffsetDateTime(date, clock, offset).instant();
            of_instant(nanos.unwrap_or(0), zone)?
        }
        ("ofStrict", Some(offset)) => {
            let shown = Time::DateTime(date, clock);
            let is_gap = matches!(
                zone,
                ZoneId::Region(region) if matches!(region.offsets_of(second), Local::Never { .. })
            );
            return Err(date_error(if is_gap {
                format!(
                    "LocalDateTime '{shown}' does not exist in zone '{zone}' due to a gap in the \
                     local time-line, typically caused by daylight savings"
                )
            } else {
                let offset = ZoneId::Offset(offset);
                format!(
                    "ZoneOffset '{offset}' is not valid for LocalDateTime '{shown}' in zone '{zone}'"
                )
            }));
        }
        _ => of_local(date, clock, zone, preferred)?,
    };
    Ok(Some(zoned(value)))
}

/// `LocalDateTime.ofEpochSecond(second, nano, offset)`
pub(crate) fn of_epoch_second(second: i64, nano: i32, offset: i32) -> Result<Time> {
    let nano = Field::Nano.check(nano.into())?;
    let local = second.wrapping_add(offset.into());
    let day = DAY / SECOND;
    let date = of_epoch_day(local.div_euclid(day))?;
    Ok(Time::DateTime(date, local.rem_euclid(day) * SECOND + nano))
}

/// `value.toDate()`, which only looks at what the clock of the value shows.
pub(crate) fn to_date(value: &Time) -> Result<Option<Found>> {
    let zone = match value {
        Time::Zoned(own) => own.zone.clone(),
        Time::OffsetDateTime(_, _, offset) => ZoneId::Offset(*offset),
        _ => return Ok(None),
    };
    Ok(match local(value) {
        Some((date, clock)) => date::from_local(date, clock, &time_zone(&zone)),
        None => None,
    })
}
