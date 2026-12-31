//! `java.time.format.DateTimeFormatter`: patterns, and writing and reading
//! dates and times with them. Names are those of US English.
//!
//! The behavior is that of `DateTimeFormatter` in OpenJDK 27.

use rustgroovy_runtime::calendar::days_of_month;
use rustgroovy_runtime::{
    Class, DAYS, Date, Fault, MONTHS, Result, SECOND, Text, Time, Zone, ZoneId,
};

use crate::time::{
    Field, HOUR, MINUTE, date_error, get, new_date, plus, unsupported_type, year_day,
};
use crate::zoned::{self, at_instant, of_instant, of_local, offset_of_seconds};

/// When a number has a sign, by the names of `SignStyle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Normal,
    ExceedsPad,
    NotNegative,
}

#[derive(Debug, Clone, Copy)]
struct Number {
    field: Field,
    min: usize,
    max: usize,
    sign: Sign,
    /// Whether this is a year without its century.
    reduced: bool,
    /// How many digits belong to the numbers that follow directly.
    reserved: usize,
}

#[derive(Debug, Clone)]
enum Part {
    Number(Number),
    /// The fraction of a second. `point` is for the dot before it.
    Fraction {
        min: usize,
        max: usize,
        point: bool,
    },
    /// A name with this many letters, or all of them for 0.
    Name(Field, usize),
    Literal(Vec<u16>),
    /// The `T` between a date and a time, in upper or lower case.
    Separator,
    Offset(OffsetStyle),
    /// An offset such as `GMT+2`, or `GMT+02:00` if it is `full`.
    NamedOffset {
        full: bool,
    },
    ZoneId,
    /// The ID of a zone that is not only an offset.
    Region,
    ZoneName,
    Optional(Vec<Part>),
}

/// When an offset has minutes or seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Need {
    Never,
    NotZero,
    Always,
}

#[derive(Debug, Clone, Copy)]
struct OffsetStyle {
    minutes: Need,
    seconds: Need,
    /// Whether there are colons, or `None` if the text decides that.
    colon: Option<bool>,
    zero: &'static str,
    /// Whether a text can lack the minutes and have a `z` in lower case.
    lenient: bool,
}

const ISO_OFFSET: OffsetStyle = OffsetStyle {
    minutes: Need::Always,
    seconds: Need::NotZero,
    colon: Some(true),
    zero: "Z",
    lenient: true,
};

struct Formatter {
    parts: Vec<Part>,
    /// Whether days that a month does not have are errors.
    strict: bool,
}

/// The parts of a pattern or one of its optional sections.
#[derive(Default)]
struct Section {
    parts: Vec<Part>,
}

impl Section {
    fn push(&mut self, part: Part) {
        self.parts.push(part);
    }

    /// The parts, where numbers of variable width leave digits to the numbers of
    /// fixed width that follow directly, unless another one of variable width
    /// comes directly after those.
    fn finish(mut self) -> Vec<Part> {
        let mut following = Some(0);
        for part in self.parts.iter_mut().rev() {
            following = match part {
                Part::Number(number)
                    if number.min == number.max && number.sign == Sign::NotNegative =>
                {
                    following.map(|width| width + number.max)
                }
                Part::Fraction {
                    max, point: false, ..
                } => following.map(|width| width + *max),
                Part::Number(number) => {
                    number.reserved = following.unwrap_or(0);
                    None
                }
                _ => Some(0),
            };
        }
        self.parts
    }

    fn number(&mut self, field: Field, min: usize, max: usize, sign: Sign) {
        self.any_number(field, (min, max), sign, false);
    }

    fn any_number(&mut self, field: Field, width: (usize, usize), sign: Sign, reduced: bool) {
        let (min, max) = width;
        let number = Number {
            field,
            min,
            max,
            sign,
            reduced,
            reserved: 0,
        };
        self.push(Part::Number(number));
    }
}

fn literal(text: &str) -> Part {
    Part::Literal(text.encode_utf16().collect())
}

/// Checks a pattern the way `ofPattern` does.
pub(crate) fn check_pattern(pattern: &str) -> Result<()> {
    compile(pattern).map(|_| ())
}

/// The constants of `DateTimeFormatter` that exist here.
pub(crate) fn constant(name: &str) -> Option<&'static str> {
    [
        "ISO_LOCAL_DATE",
        "ISO_LOCAL_TIME",
        "ISO_LOCAL_DATE_TIME",
        "ISO_OFFSET_DATE",
        "ISO_OFFSET_TIME",
        "ISO_OFFSET_DATE_TIME",
        "ISO_ZONED_DATE_TIME",
        "ISO_DATE",
        "ISO_TIME",
        "ISO_DATE_TIME",
        "ISO_INSTANT",
        "BASIC_ISO_DATE",
    ]
    .into_iter()
    .find(|constant| *constant == name)
}

fn formatter(pattern: &str) -> Result<Formatter> {
    let Some(name) = constant(pattern) else {
        let parts = compile(pattern)?;
        return Ok(Formatter {
            parts,
            strict: false,
        });
    };
    let mut section = Section::default();
    if name == "BASIC_ISO_DATE" {
        section.number(Field::Year, 4, 4, Sign::NotNegative);
        section.number(Field::Month, 2, 2, Sign::NotNegative);
        section.number(Field::DayOfMonth, 2, 2, Sign::NotNegative);
        section.push(Part::Optional(vec![Part::Offset(OffsetStyle {
            colon: Some(false),
            ..ISO_OFFSET
        })]));
    } else {
        let is_instant = name == "ISO_INSTANT";
        if is_instant || name.contains("DATE") {
            section.number(Field::Year, 4, 10, Sign::ExceedsPad);
            section.push(literal("-"));
            section.number(Field::Month, 2, 2, Sign::NotNegative);
            section.push(literal("-"));
            section.number(Field::DayOfMonth, 2, 2, Sign::NotNegative);
        }
        if is_instant || name.contains("DATE_TIME") {
            section.push(Part::Separator);
        }
        if is_instant || name.contains("TIME") {
            let mut seconds = Section::default();
            seconds.push(literal(":"));
            seconds.number(Field::Second, 2, 2, Sign::NotNegative);
            seconds.push(Part::Optional(vec![Part::Fraction {
                min: 0,
                max: 9,
                point: true,
            }]));
            section.number(Field::Hour, 2, 2, Sign::NotNegative);
            section.push(literal(":"));
            section.number(Field::Minute, 2, 2, Sign::NotNegative);
            if is_instant {
                section.parts.extend(seconds.finish());
            } else {
                section.push(Part::Optional(seconds.finish()));
            }
        }
        let offset = Part::Offset(ISO_OFFSET);
        let region = Part::Optional(vec![literal("["), Part::Region, literal("]")]);
        match name {
            "ISO_INSTANT" => section.push(Part::Offset(OffsetStyle {
                colon: None,
                ..ISO_OFFSET
            })),
            "ISO_ZONED_DATE_TIME" => section.parts.extend([offset, region]),
            "ISO_DATE_TIME" => section.push(Part::Optional(vec![offset, region])),
            _ if name.contains("OFFSET") => section.push(offset),
            _ if name.contains("LOCAL") => {}
            _ => section.push(Part::Optional(vec![offset])),
        }
    }
    Ok(Formatter {
        parts: section.finish(),
        strict: true,
    })
}

fn compile(pattern: &str) -> Result<Vec<Part>> {
    let letters: Vec<char> = pattern.chars().collect();
    let mut open = vec![Section::default()];
    let mut at = 0;
    while let Some(&letter) = letters.get(at) {
        let start = at;
        at += 1;
        let section = open.last_mut().expect("the pattern itself stays open");
        match letter {
            'a'..='z' | 'A'..='Z' => {
                while letters.get(at) == Some(&letter) {
                    at += 1;
                }
                push_letters(section, letter, at - start)?;
            }
            '\'' => {
                let mut text = String::new();
                loop {
                    match letters.get(at) {
                        None => {
                            return Err(Fault::illegal_argument(format!(
                                "Pattern ends with an incomplete string literal: {pattern}"
                            )));
                        }
                        Some('\'') if letters.get(at + 1) == Some(&'\'') => {
                            text.push('\'');
                            at += 2;
                        }
                        Some('\'') => break,
                        Some(letter) => {
                            text.push(*letter);
                            at += 1;
                        }
                    }
                }
                at += 1;
                section.push(literal(if text.is_empty() { "'" } else { &text }));
            }
            '[' => {
                open.push(Section::default());
            }
            ']' => {
                if open.len() == 1 {
                    return Err(Fault::illegal_argument(
                        "Pattern invalid as it contains ] without previous [",
                    ));
                }
                close(&mut open);
            }
            '{' | '}' | '#' => {
                return Err(Fault::illegal_argument(format!(
                    "Pattern includes reserved character: '{letter}'"
                )));
            }
            _ => section.push(literal(letter.encode_utf8(&mut [0; 4]))),
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    Ok(open.pop().map(Section::finish).unwrap_or_default())
}

/// Ends the innermost optional section.
fn close(open: &mut Vec<Section>) {
    if let Some(section) = open.pop()
        && let Some(outer) = open.last_mut()
    {
        outer.push(Part::Optional(section.finish()));
    }
}

fn push_letters(section: &mut Section, letter: char, count: usize) -> Result<()> {
    let too_many = || {
        let message = format!("Too many pattern letters: {letter}");
        Err(Fault::illegal_argument(message))
    };
    let field = match letter {
        'u' => Field::Year,
        'y' => Field::YearOfEra,
        'M' | 'L' => Field::Month,
        'd' => Field::DayOfMonth,
        'D' => Field::DayOfYear,
        'E' => Field::DayOfWeek,
        'a' => Field::AmPm,
        'H' => Field::Hour,
        'k' => Field::ClockHour,
        'K' => Field::HourOfAmPm,
        'h' => Field::ClockHourOfAmPm,
        'm' => Field::Minute,
        's' => Field::Second,
        'S' if count > 9 => {
            return Err(Fault::illegal_argument(format!(
                "Minimum width must be from 0 to 9 inclusive but was {count}"
            )));
        }
        'S' => {
            let part = Part::Fraction {
                min: count,
                max: count,
                point: false,
            };
            section.push(part);
            return Ok(());
        }
        'O' | 'V' | 'X' | 'x' | 'Z' | 'z' => {
            section.push(zone_letters(letter, count)?);
            return Ok(());
        }
        'b' | 'f' | 'i' | 'j' | 'l' | 'o' | 'r' | 't' | 'C' | 'I' | 'J' | 'P' | 'R' | 'T' | 'U' => {
            let message = format!("Unknown pattern letter: {letter}");
            return Err(Fault::illegal_argument(message));
        }
        _ => {
            let feature = format!("the letter {letter} in the pattern of a date");
            return Err(Fault::unsupported(feature));
        }
    };
    match (letter, count) {
        ('u' | 'y', 2) => section.any_number(field, (2, 2), Sign::NotNegative, true),
        ('u' | 'y', 1 | 3) => section.number(field, count, 19, Sign::Normal),
        ('u' | 'y', 4..=19) => section.number(field, count, 19, Sign::ExceedsPad),
        ('u' | 'y', _) => {
            return Err(Fault::unsupported("years with this many digits"));
        }
        ('M' | 'L' | 'E', 4) => section.push(Part::Name(field, 0)),
        ('M' | 'L' | 'E', 5) => section.push(Part::Name(field, 1)),
        ('M' | 'L', 3) | ('E', 1..=3) => section.push(Part::Name(field, 3)),
        ('a', 1) => section.push(Part::Name(field, 0)),
        ('E' | 'a', _) => return too_many(),
        ('D', 2 | 3) => section.number(field, count, 3, Sign::NotNegative),
        (_, 1) => section.number(field, 1, 19, Sign::Normal),
        (_, 2) => section.number(field, 2, 2, Sign::NotNegative),
        _ => return too_many(),
    }
    Ok(())
}

/// What the letters for time zones and offsets stand for.
fn zone_letters(letter: char, count: usize) -> Result<Part> {
    let error = |message: String| Err(Fault::illegal_argument(message));
    let (minutes, seconds, colon) = match (letter, count) {
        ('V', 2) => return Ok(Part::ZoneId),
        ('V', _) => return error("Pattern letter count must be 2: V".to_owned()),
        ('z', 1..=3) => return Ok(Part::ZoneName),
        ('z', 4) => return Err(Fault::unsupported("the long names of time zones")),
        ('O', 1) => return Ok(Part::NamedOffset { full: false }),
        ('O', 4) | ('Z', 4) => return Ok(Part::NamedOffset { full: true }),
        ('O', _) => return error("Pattern letter count must be 1 or 4: O".to_owned()),
        ('x' | 'X', 1) => (Need::NotZero, Need::Never, false),
        ('x' | 'X', 2) | ('Z', 1..=3) => (Need::Always, Need::Never, false),
        ('x' | 'X', 3) => (Need::Always, Need::Never, true),
        ('x' | 'X', 4) => (Need::Always, Need::NotZero, false),
        ('x' | 'X' | 'Z', 5) => (Need::Always, Need::NotZero, true),
        _ => return error(format!("Too many pattern letters: {letter}")),
    };
    let zero = match (letter, count) {
        ('X', _) | ('Z', 5) => "Z",
        (_, _) if colon => "+00:00",
        ('x', 1) => "+00",
        _ => "+0000",
    };
    Ok(Part::Offset(OffsetStyle {
        minutes,
        seconds,
        colon: Some(colon),
        zero,
        lenient: false,
    }))
}

/// The name of a month, a day or a half of the day, by its number.
fn name(field: Field, value: i64, letters: usize) -> String {
    let index = value as usize;
    let full = match field {
        Field::Month => MONTHS[index - 1],
        Field::DayOfWeek => DAYS[index - 1],
        _ => return ["AM", "PM"][index].to_owned(),
    };
    let end = if letters == 0 { full.len() } else { letters };
    format!("{}{}", &full[..1], full[1..end].to_ascii_lowercase())
}

/// `formatter.format(value)`, where `zone` is the one of the formatter.
pub(crate) fn format(value: &Time, pattern: &str, zone: Option<&ZoneId>) -> Result<String> {
    let moved = match (zone, value.instant()) {
        (Some(zone), Some(nanos)) => Some(zoned::zoned(of_instant(nanos, zone)?)),
        _ => None,
    };
    let value = moved.as_ref().unwrap_or(value);
    if pattern == "ISO_INSTANT" {
        let nanos = value.instant();
        let nanos =
            nanos.ok_or_else(|| unsupported_type("Unsupported field: InstantSeconds".into()))?;
        return Ok(Time::Instant(nanos).to_string());
    }
    let zone = match value {
        Time::Zoned(zoned) => Some(&zoned.zone),
        _ => zone,
    };
    let mut out = String::new();
    let source = Source { value, zone };
    source.write(&formatter(pattern)?.parts, &mut out)?;
    Ok(out)
}

/// A value to write, and the time zone that it or the formatter has.
struct Source<'a> {
    value: &'a Time,
    zone: Option<&'a ZoneId>,
}

impl Source<'_> {
    fn offset(&self) -> Option<i32> {
        match self.value {
            Time::Zoned(zoned) => Some(zoned.offset),
            Time::OffsetDateTime(_, _, offset) => Some(*offset),
            _ => None,
        }
    }

    fn write(&self, parts: &[Part], out: &mut String) -> Result<()> {
        let missing = |name: &str| unsupported_type(format!("Unsupported field: {name}"));
        let read = |field: Field| get(self.value, field).ok_or_else(|| missing(field.name()));
        let offset = || self.offset().ok_or_else(|| missing("OffsetSeconds"));
        let zone = || {
            self.zone.ok_or_else(|| {
                let value = self.value;
                date_error(format!("Unable to extract ZoneId from temporal {value}"))
            })
        };
        for part in parts {
            match part {
                Part::Number(number) => write_number(number, read(number.field)?, out)?,
                Part::Fraction { min, max, point } => {
                    let digits = format!("{:09}", read(Field::Nano)?);
                    let used = digits.trim_end_matches('0').len().clamp(*min, *max);
                    if *point && used > 0 {
                        out.push('.');
                    }
                    out.push_str(&digits[..used]);
                }
                Part::Name(field, letters) => out.push_str(&name(*field, read(*field)?, *letters)),
                Part::Literal(text) => out.push_str(&String::from_utf16_lossy(text)),
                Part::Separator => out.push('T'),
                Part::Offset(style) => write_offset(style, offset()?, out),
                Part::NamedOffset { full } => write_named_offset(*full, offset()?, out),
                Part::ZoneId | Part::Region => out.push_str(&zone()?.to_string()),
                Part::ZoneName => out.push_str(&self.zone_name(zone()?)?),
                // Left out if the value lacks one of the fields.
                Part::Optional(parts) => {
                    if self.has_fields(parts) {
                        self.write(parts, out)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn has_fields(&self, parts: &[Part]) -> bool {
        parts.iter().all(|part| match part {
            Part::Number(Number { field, .. }) | Part::Name(field, _) => {
                get(self.value, *field).is_some()
            }
            Part::Fraction { .. } => get(self.value, Field::Nano).is_some(),
            Part::Offset(_) | Part::NamedOffset { .. } => self.offset().is_some(),
            Part::ZoneId | Part::ZoneName => self.zone.is_some(),
            Part::Region => matches!(self.zone, Some(ZoneId::Region(_))),
            Part::Literal(_) | Part::Separator | Part::Optional(_) => true,
        })
    }

    fn zone_name(&self, zone: &ZoneId) -> Result<String> {
        let ZoneId::Region(region) = zone else {
            return Ok(zone.to_string());
        };
        let Some(nanos) = self.value.instant() else {
            let feature = "the name of a time zone for a time without an offset";
            return Err(Fault::unsupported(feature));
        };
        let second = nanos.div_euclid(SECOND.into()) as i64;
        Ok(region.name_in_format(region.offset_at(second)).to_owned())
    }
}

/// The hours, minutes and seconds of an offset, without its sign.
fn offset_parts(offset: i32) -> [i32; 3] {
    let all = offset.abs();
    [all / 3600, all / 60 % 60, all % 60]
}

fn write_offset(style: &OffsetStyle, offset: i32, out: &mut String) {
    let [hours, minutes, seconds] = offset_parts(offset);
    let is_written =
        |need: Need, part: i32| need == Need::Always || need == Need::NotZero && part != 0;
    let mut text = format!("{hours:02}");
    for (need, part) in [(style.minutes, minutes), (style.seconds, seconds)] {
        if is_written(need, part) {
            let colon = if style.colon == Some(true) { ":" } else { "" };
            text += &format!("{colon}{part:02}");
        }
    }
    if text.contains(|c| matches!(c, '1'..='9')) {
        out.push(if offset < 0 { '-' } else { '+' });
        out.push_str(&text);
    } else {
        out.push_str(style.zero);
    }
}

fn write_named_offset(full: bool, offset: i32, out: &mut String) {
    out.push_str("GMT");
    if offset == 0 {
        return;
    }
    let [hours, minutes, seconds] = offset_parts(offset);
    let width = if full { 2 } else { 1 };
    let sign = if offset < 0 { '-' } else { '+' };
    out.push_str(&format!("{sign}{hours:0width$}"));
    if full || minutes != 0 || seconds != 0 {
        out.push_str(&format!(":{minutes:02}"));
    }
    if seconds != 0 {
        out.push_str(&format!(":{seconds:02}"));
    }
}

fn write_number(number: &Number, value: i64, out: &mut String) -> Result<()> {
    let min = number.min;
    let digits = value.unsigned_abs();
    if number.reduced {
        out.push_str(&format!("{:02}", digits % 100));
        return Ok(());
    }
    let text = digits.to_string();
    if text.len() > number.max {
        let name = number.field.name();
        return Err(date_error(format!(
            "Field {name} cannot be printed as the value {value} exceeds the maximum print width \
             of {}",
            number.max
        )));
    }
    if value < 0 {
        // Only years can be negative, and they have a sign.
        if number.sign == Sign::NotNegative {
            let name = number.field.name();
            return Err(date_error(format!(
                "Field {name} cannot be printed as the value {value} cannot be negative \
                 according to the SignStyle"
            )));
        }
        out.push('-');
    } else if number.sign == Sign::ExceedsPad && text.len() > min {
        out.push('+');
    }
    out.push_str(&format!("{text:0>min$}"));
    Ok(())
}

/// Why a text is not a date or time.
enum Failure {
    /// It does not have the right form at this place.
    At(usize),
    /// Its parts make no sense together.
    Invalid(String),
    Fault(Box<Fault>),
}

impl From<Box<Fault>> for Failure {
    fn from(fault: Box<Fault>) -> Self {
        match *fault {
            Fault::Exception {
                class: "java.time.DateTimeException",
                message: Some(message),
            } => Self::Invalid(message),
            _ => Self::Fault(fault),
        }
    }
}

type Parsing<T> = std::result::Result<T, Failure>;

/// The fields that a text gives, by the number of the field.
type Fields = [Option<i64>; Field::ALL.len()];

/// What a text gives.
#[derive(Default, Clone)]
struct Parsed {
    fields: Fields,
    /// The seconds of the offset, which can be too many.
    offset: Option<i32>,
    zone: Option<ZoneId>,
}

/// `LocalDate.parse(text, formatter)` and the same for the other classes.
/// `zone` is the one of the formatter.
pub(crate) fn parse(
    text: &Text,
    pattern: &str,
    zone: Option<&ZoneId>,
    class: Class,
) -> Result<Time> {
    if pattern == "ISO_INSTANT" {
        let nanos = parse_instant(text)?;
        return match (class, zone) {
            (Class::OffsetDateTime, Some(ZoneId::Region(_))) | (_, None) => {
                Err(Fault::unsupported("reading an instant as another class"))
            }
            (_, Some(zone)) => at_instant(class, nanos, zone),
        };
    }
    let formatter = formatter(pattern)?;
    parse_with(text, &formatter.parts, |mut parsed| {
        parsed.zone = parsed.zone.or(zone.cloned());
        resolve(parsed, formatter.strict, class)
    })
}

/// `Instant.parse(text)` in nanoseconds since 1970.
pub(crate) fn parse_instant(text: &Text) -> Result<i128> {
    let formatter = formatter("ISO_INSTANT")?;
    parse_with(text, &formatter.parts, |parsed| {
        let [year, month, day, hour, minute, second, nano] = [
            Field::Year,
            Field::Month,
            Field::DayOfMonth,
            Field::Hour,
            Field::Minute,
            Field::Second,
            Field::Nano,
        ]
        .map(|field| parsed.fields[field as usize].unwrap_or(0));
        if year.abs() > 999_999_999 {
            let feature = "reading instants this far away";
            return Err(Failure::Fault(Fault::unsupported(feature)));
        }
        let date = new_date(year, month, day).map_err(|_| Failure::At(0))?;
        let clock = match (hour, minute, second) {
            (24, 0, 0) if nano == 0 => 24 * HOUR,
            (23, 59, 60) => 24 * HOUR - SECOND + nano,
            (..=23, ..=59, ..=59) => hour * HOUR + minute * MINUTE + second * SECOND + nano,
            _ => return Err(Failure::At(0)),
        };
        let offset = parsed.offset.unwrap_or(0);
        let offset = offset_of_seconds(offset).map_err(|_| Failure::At(0))?;
        let start = Time::OffsetDateTime(date, 0, offset).instant();
        Ok(start.unwrap_or(0) + i128::from(clock))
    })
}

fn parse_with<T>(
    text: &Text,
    parts: &[Part],
    resolve: impl FnOnce(Parsed) -> Parsing<T>,
) -> Result<T> {
    let units: Vec<u16> = text.units().collect();
    let error = |reason: String| {
        let shown = match units.len() {
            ..=64 => text.to_output(),
            _ => format!("{}...", text.slice(0, 64).to_output()),
        };
        let message = format!("Text '{shown}' could not be parsed{reason}");
        Fault::exception(PARSE_ERROR, message)
    };
    let mut parsed = Parsed::default();
    let result = read(parts, &units, 0, &mut parsed).and_then(|end| {
        if end == units.len() {
            return resolve(parsed);
        }
        let message = format!(", unparsed text found at index {end}");
        Err(Failure::Fault(error(message)))
    });
    result.map_err(|failure| match failure {
        Failure::At(index) => error(format!(" at index {index}")),
        Failure::Invalid(reason) => error(format!(": {reason}")),
        Failure::Fault(fault) => fault,
    })
}

pub(crate) const PARSE_ERROR: &str = "java.time.format.DateTimeParseException";

fn digit(unit: Option<&u16>) -> Option<i64> {
    let digit = char::from_u32((*unit?).into())?.to_digit(10)?;
    Some(digit.into())
}

/// Reads the parts from a place in the text on. Returns where they end.
fn read(parts: &[Part], text: &[u16], start: usize, parsed: &mut Parsed) -> Parsing<usize> {
    let mut at = start;
    for part in parts {
        let fields = &mut parsed.fields;
        at = match part {
            Part::Number(number) => read_number(number, text, at, fields)?,
            Part::Fraction { min, max, point } => {
                let mut first = at;
                if *point && at < text.len() {
                    if text[at] != u16::from(b'.') {
                        continue;
                    }
                    first += 1;
                }
                let mut nanos = 0;
                let mut end = first;
                while end < first + max
                    && let Some(digit) = digit(text.get(end))
                {
                    nanos = nanos * 10 + digit;
                    end += 1;
                }
                if end < first + min {
                    return Err(Failure::At(first));
                }
                if *point && at == text.len() {
                    continue;
                }
                nanos *= 10_i64.pow(9 - (end - first) as u32);
                store(fields, Field::Nano, nanos, first)?;
                end
            }
            Part::Name(_, 1) => {
                let feature = "reading names with one letter";
                return Err(Failure::Fault(Fault::unsupported(feature)));
            }
            Part::Name(field, letters) => {
                let (low, high) = field.range();
                let found = (low..=high).find_map(|value| {
                    let name: Vec<u16> = name(*field, value, *letters).encode_utf16().collect();
                    text[at..].starts_with(&name).then_some((value, name.len()))
                });
                let (value, length) = found.ok_or(Failure::At(at))?;
                store(fields, *field, value, at)?;
                at + length
            }
            Part::Literal(literal) if text[at..].starts_with(literal) => at + literal.len(),
            Part::Separator if matches!(text.get(at), Some(unit) if b"tT".map(u16::from).contains(unit)) => {
                at + 1
            }
            Part::Literal(_) | Part::Separator => return Err(Failure::At(at)),
            Part::Offset(_) | Part::NamedOffset { .. } => {
                let (offset, end) = match part {
                    Part::Offset(style) => read_offset(style, text, at)?,
                    _ => {
                        let full = matches!(part, Part::NamedOffset { full: true });
                        read_named_offset(full, text, at)?
                    }
                };
                match parsed.offset.replace(offset) {
                    Some(old) if old != offset => return Err(Failure::At(at)),
                    _ => end,
                }
            }
            Part::ZoneId | Part::Region => {
                let (zone, end) = read_zone(text, at)?;
                parsed.zone = Some(zone);
                end
            }
            Part::ZoneName => {
                let feature = "reading the name of a time zone";
                return Err(Failure::Fault(Fault::unsupported(feature)));
            }
            Part::Optional(parts) => {
                let mut with = parsed.clone();
                match read(parts, text, at, &mut with) {
                    Ok(end) => {
                        *parsed = with;
                        end
                    }
                    Err(Failure::At(_)) => at,
                    Err(failure) => return Err(failure),
                }
            }
        };
    }
    Ok(at)
}

/// Two digits at a place in the text.
fn two_digits(text: &[u16], at: usize) -> Option<i32> {
    Some((digit(text.get(at))? * 10 + digit(text.get(at + 1))?) as i32)
}

fn read_offset(style: &OffsetStyle, text: &[u16], start: usize) -> Parsing<(i32, usize)> {
    let error = Failure::At(start);
    let rest = String::from_utf16_lossy(&text[start..text.len().min(start + style.zero.len())]);
    if rest == style.zero || style.lenient && rest.eq_ignore_ascii_case(style.zero) {
        return Ok((0, start + style.zero.len()));
    }
    let sign = match text.get(start).map(|unit| *unit as u8 as char) {
        Some('+') => 1,
        Some('-') => -1,
        _ => return Err(error),
    };
    let part = |at: usize| two_digits(text, at).filter(|part| *part < 60);
    let Some(hours) = part(start + 1) else {
        return Err(error);
    };
    let mut seconds = hours * 3600;
    let mut end = start + 3;
    let mut colon = style.colon;
    for (need, length) in [(style.minutes, 60), (style.seconds, 1)] {
        if need == Need::Never {
            break;
        }
        let has_colon = text.get(end) == Some(&u16::from(b':'));
        let first = end + usize::from(has_colon);
        match part(first).filter(|_| colon.is_none_or(|colon| colon == has_colon)) {
            Some(count) => {
                seconds += count * length;
                end = first + 2;
                colon = Some(has_colon);
            }
            None if need == Need::Always && !style.lenient => return Err(error),
            None => break,
        }
    }
    if hours > 23 {
        let message = "Value out of range: Hour[0-23], Minute[0-59], Second[0-59]";
        return Err(Failure::Invalid(message.to_owned()));
    }
    Ok((sign * seconds, end))
}

/// Reads an offset such as `GMT+2`.
fn read_named_offset(full: bool, text: &[u16], start: usize) -> Parsing<(i32, usize)> {
    if !text[start..].starts_with(&b"GMT".map(u16::from)) {
        return Err(Failure::At(start));
    }
    let after = start + 3;
    let sign = match text.get(after).map(|unit| *unit as u8 as char) {
        Some('+') => 1,
        Some('-') => -1,
        _ => return Ok((0, after)),
    };
    let error = || {
        // Java can fail with the message of an array if the text ends too early.
        if text.len() < after + if full { 6 } else { 2 } {
            let feature = "reading an offset that is cut off";
            return Failure::Fault(Fault::unsupported(feature));
        }
        Failure::At(start)
    };
    let mut end = after + 2;
    let mut hours = digit(text.get(after + 1)).ok_or_else(error)? as i32;
    match digit(text.get(end)) {
        Some(digit) => {
            hours = hours * 10 + digit as i32;
            end += 1;
        }
        None if full => return Err(error()),
        None => {}
    }
    let mut seconds = hours * 3600;
    for length in [60, 1] {
        let has_colon = text.get(end) == Some(&u16::from(b':'));
        match two_digits(text, end + 1).filter(|_| has_colon) {
            Some(count) => {
                seconds += count * length;
                end += 3;
            }
            None if full && length == 60 => return Err(error()),
            None => break,
        }
    }
    Ok((sign * seconds, end))
}

/// Reads the longest ID of a zone.
fn read_zone(text: &[u16], start: usize) -> Parsing<(ZoneId, usize)> {
    const OFFSET: OffsetStyle = OffsetStyle {
        lenient: false,
        ..ISO_OFFSET
    };
    const LONGEST: usize = 40;
    let rest = String::from_utf16_lossy(&text[start..text.len().min(start + LONGEST)]);
    let offset_at = |at: usize| {
        let (seconds, end) = read_offset(&OFFSET, text, at)?;
        let offset = offset_of_seconds(seconds).map_err(|_| Failure::At(start))?;
        Ok((offset, end))
    };
    if rest.starts_with(['+', '-']) {
        return offset_at(start).map(|(offset, end)| (ZoneId::Offset(offset), end));
    }
    let ends = (1..=rest.len())
        .rev()
        .filter(|end| rest.is_char_boundary(*end));
    let found = ends
        .map(|end| &rest[..end])
        .find_map(|id| Zone::find(id).map(|zone| (zone, id.len())));
    if let Some((zone, length)) = found.filter(|(zone, _)| !["UTC", "GMT"].contains(&&*zone.id)) {
        return Ok((ZoneId::Region(zone.into()), start + length));
    }
    let prefix = ["UTC", "GMT", "UT"]
        .into_iter()
        .find(|prefix| rest.starts_with(prefix));
    if let Some(prefix) = prefix {
        let after = start + prefix.len();
        return match offset_at(after) {
            Ok((offset, end)) if rest[prefix.len()..].starts_with(['+', '-']) => {
                Ok((zoned::region(prefix, offset), end))
            }
            Err(Failure::At(at)) if at == start => Err(Failure::At(at)),
            Err(Failure::Invalid(message)) => Err(Failure::Invalid(message)),
            _ => Ok((zoned::region(prefix, 0), after)),
        };
    }
    if rest.starts_with('Z') {
        return Ok((ZoneId::Offset(0), start + 1));
    }
    Err(Failure::At(start))
}

fn store(fields: &mut Fields, field: Field, value: i64, start: usize) -> Parsing<()> {
    match fields[field as usize].replace(value) {
        Some(old) if old != value => Err(Failure::At(start)),
        _ => Ok(()),
    }
}

fn read_number(number: &Number, text: &[u16], start: usize, fields: &mut Fields) -> Parsing<usize> {
    let sign = text.get(start).copied().ok_or(Failure::At(start))?;
    let negative = sign == u16::from(b'-');
    let positive = sign == u16::from(b'+');
    let accepted = match number.sign {
        Sign::Normal => !positive,
        Sign::ExceedsPad => true,
        Sign::NotNegative => !positive && !negative,
    };
    if !accepted {
        return Err(Failure::At(start));
    }
    let first = start + usize::from(positive || negative);
    let digits = text[first..]
        .iter()
        .take(number.max + number.reserved)
        .take_while(|unit| digit(Some(unit)).is_some())
        .count();
    if digits < number.min {
        return Err(Failure::At(first));
    }
    let length = digits.saturating_sub(number.reserved).max(number.min);
    if length > 18 {
        let feature = "reading numbers with this many digits in a date";
        return Err(Failure::Fault(Fault::unsupported(feature)));
    }
    let end = first + length;
    let digits = text[first..end].iter();
    let mut value = digits.fold(0, |value, unit| value * 10 + digit(Some(unit)).unwrap_or(0));
    if negative {
        if value == 0 {
            return Err(Failure::At(start));
        }
        value = -value;
    } else if number.sign == Sign::ExceedsPad && positive != (length > number.min) {
        // A plus sign is needed for more digits than usual, and only then.
        return Err(Failure::At(start));
    }
    if number.reduced {
        value += 2000;
    }
    store(fields, number.field, value, first)?;
    Ok(end)
}

/// Makes the value that was asked for out of the fields.
fn resolve(parsed: Parsed, strict: bool, class: Class) -> Parsing<Time> {
    let Parsed {
        mut fields,
        offset,
        zone,
    } = parsed;
    let mut date = resolve_date(&mut fields, strict)?;
    let time = resolve_time(&mut fields, strict)?;
    let left = Field::ALL.into_iter().filter_map(|field| {
        let value = fields[field as usize]?;
        Some((field, value))
    });
    let left: Vec<_> = left.collect();
    let one = |mut errors: Vec<String>| match errors.len() {
        0 => Ok(()),
        1 => Err(Failure::Invalid(errors.remove(0))),
        // Java finds them in the order of a hash table.
        _ => Err(Failure::Fault(Fault::unsupported(
            "a date with several errors",
        ))),
    };
    // Java does not check a time that has an hour but lacks a part in between.
    let unchecked = fields[Field::Hour as usize].is_some();
    let times = left
        .iter()
        .filter(|(field, _)| field.is_of_time() && !unchecked);
    let invalid = times.filter_map(|(field, value)| field.check(*value).err());
    let invalid = invalid.map(|fault| match Failure::from(fault) {
        Failure::Invalid(message) => message,
        _ => unreachable!("a check fails with a message"),
    });
    one(invalid.collect())?;
    for whole in [
        date.map(Time::Date),
        time.map(|(clock, _)| Time::Clock(clock)),
    ]
    .into_iter()
    .flatten()
    {
        let conflicts = left.iter().filter_map(|&(field, value)| {
            let found = get(&whole, field).filter(|found| *found != value)?;
            let field = field.name();
            Some(format!(
                "Conflict found: Field {field} {found} differs from {field} {value} derived from \
                 {whole}"
            ))
        });
        one(conflicts.collect())?;
    }
    if let (Some(day), Some((_, true))) = (date, time)
        && let Time::Date(next) = plus(&Time::Date(day), 1, crate::time::DAYS_UNIT)?
    {
        date = Some(next);
    }
    let clock = time.map(|(clock, _)| clock);
    let whole = date.zip(clock);
    if let (Some(_), Some(offset)) = (whole, offset) {
        offset_of_seconds(offset)?;
    }
    let found = match (class, date, clock) {
        (Class::LocalDate, Some(date), _) => Some(Time::Date(date)),
        (Class::LocalTime, _, Some(clock)) => Some(Time::Clock(clock)),
        (Class::LocalDateTime, Some(date), Some(clock)) => Some(Time::DateTime(date, clock)),
        (Class::ZonedDateTime, Some(date), Some(clock)) => match (offset, &zone) {
            (Some(offset), _) => {
                let zone = zone.clone().unwrap_or(ZoneId::Offset(offset));
                let nanos = Time::OffsetDateTime(date, clock, offset).instant();
                let found = of_instant(nanos.unwrap_or(0), &zone);
                let far = |_| Failure::Fault(Fault::unsupported("reading times this far away"));
                Some(zoned::zoned(found.map_err(far)?))
            }
            (None, Some(zone)) => Some(zoned::zoned(of_local(date, clock, zone, None)?)),
            (None, None) => None,
        },
        (Class::OffsetDateTime, Some(date), Some(clock)) => {
            let of_zone = match zone {
                Some(ZoneId::Offset(offset)) => Some(offset),
                _ => None,
            };
            let offset = offset.or(of_zone);
            offset.map(|offset| Time::OffsetDateTime(date, clock, offset))
        }
        _ => None,
    };
    if let Some(found) = found {
        return Ok(found);
    }
    let shown = match whole {
        Some((date, clock)) => Some(Time::DateTime(date, clock)),
        None => date.map(Time::Date).or(clock.map(Time::Clock)),
    };
    let left = left.iter().filter(|(field, _)| {
        // The others were compared with the date or the time above.
        shown
            .as_ref()
            .is_none_or(|shown| get(shown, *field).is_none())
    });
    let mut left: Vec<_> = left.map(|(field, value)| (field.name(), *value)).collect();
    if let Some(offset) = offset {
        left.push(("OffsetSeconds", offset.into()));
    }
    if let (Some((date, clock)), Some(zone)) = (whole, &zone) {
        let start = zoned::zoned(of_local(date, clock, zone, None)?);
        let second = start.instant().unwrap_or(0).div_euclid(SECOND.into());
        left.push(("InstantSeconds", second as i64));
    }
    // Java also lists the milliseconds and microseconds next to the seconds.
    if left.len() > 1 || matches!(left[..], [("SecondOfMinute", _)]) {
        let feature = "the message for a text without a whole date or time";
        return Err(Failure::Fault(Fault::unsupported(feature)));
    }
    let left = left.first();
    let left = left.map_or(String::new(), |(name, value)| format!("{name}={value}"));
    let zone = zone.map_or(String::new(), |zone| format!(",{zone},-1"));
    let shown = shown.map_or(String::new(), |shown| format!(" resolved to {shown}"));
    let class = class.simple_name();
    Err(Failure::Invalid(format!(
        "Unable to obtain {class} from TemporalAccessor: {{{left}}},ISO{zone}{shown} of type \
         java.time.format.Parsed"
    )))
}

/// The date that the fields give, if they give a whole one.
///
/// Fields that only repeat a part of it stay, so that `resolve` can compare them.
fn resolve_date(fields: &mut Fields, strict: bool) -> Parsing<Option<Date>> {
    if let Some(of_era) = fields[Field::YearOfEra as usize].take() {
        let of_era = Field::YearOfEra.check(of_era)?;
        let known = fields[Field::Year as usize];
        // Without a year that tells the era, it is the current one.
        let year = match known {
            Some(..=0) => 1 - of_era,
            _ => of_era,
        };
        if let Some(known) = known.filter(|known| *known != year) {
            return Err(Failure::Invalid(format!(
                "Conflict found: Year {known} differs from Year {year}"
            )));
        }
        fields[Field::Year as usize] = Some(year);
    }
    let [year, month, day, day_of_year] = [
        Field::Year,
        Field::Month,
        Field::DayOfMonth,
        Field::DayOfYear,
    ]
    .map(|field| fields[field as usize]);
    let date = match (year, month, day, day_of_year) {
        (Some(year), Some(month), Some(mut day), _) => {
            if !strict {
                let year = Field::Year.check(year)? as i32;
                let month = Field::Month.check(month)? as u8;
                let last = days_of_month(year, month);
                day = Field::DayOfMonth.check(day)?.min(last.into());
            }
            // The day can differ from that of the date now.
            fields[Field::DayOfMonth as usize] = None;
            new_date(year, month, day)?
        }
        (Some(year), _, _, Some(day)) => year_day(year, day)?,
        _ => return Ok(None),
    };
    Ok(Some(date))
}

/// Sets an hour that follows from another field, unless the text has a different one.
fn derive_hour(fields: &mut Fields, field: Field, hour: i64, from: Field) -> Parsing<()> {
    match fields[field as usize].replace(hour) {
        Some(known) if known != hour => {
            let (field, from) = (field.name(), from.name());
            Err(Failure::Invalid(format!(
                "Conflict found: {field} {known} differs from {field} {hour} while resolving  \
                 {from}"
            )))
        }
        _ => Ok(()),
    }
}

/// The time, and whether it is the midnight after the date.
fn resolve_time(fields: &mut Fields, strict: bool) -> Parsing<Option<(i64, bool)>> {
    // These hours count from 1, and only patterns have them, which accept 0 too.
    for (field, hour, count) in [
        (Field::ClockHour, Field::Hour, 24),
        (Field::ClockHourOfAmPm, Field::HourOfAmPm, 12),
    ] {
        if let Some(value) = fields[field as usize].take() {
            if value != 0 {
                field.check(value)?;
            }
            derive_hour(fields, hour, value % count, field)?;
        }
    }
    let half = fields[Field::AmPm as usize];
    if let (Some(half), Some(hour)) = (half, fields[Field::HourOfAmPm as usize]) {
        let hour = 12 * half + Field::HourOfAmPm.check(hour)?;
        fields[Field::AmPm as usize] = None;
        fields[Field::HourOfAmPm as usize] = None;
        derive_hour(fields, Field::Hour, hour, Field::AmPm)?;
    }

    let smaller = [Field::Minute, Field::Second, Field::Nano].map(|field| fields[field as usize]);
    let Some(hour) = fields[Field::Hour as usize] else {
        // AM or PM alone stands for the middle of that half of the day.
        let alone = half.filter(|_| smaller == [None; 3]);
        return Ok(alone.map(|half| ((12 * half + 6) * HOUR, false)));
    };
    // Only the smallest parts of a time can be missing.
    if !smaller.is_sorted_by_key(Option::is_none) {
        return Ok(None);
    }
    let [minute, second, nano] = smaller.map(Option::unwrap_or_default);
    for field in [Field::Hour, Field::Minute, Field::Second, Field::Nano] {
        fields[field as usize] = None;
    }
    if !strict && (hour, minute, second, nano) == (24, 0, 0, 0) {
        return Ok(Some((0, true)));
    }
    // Java reports a wrong minute before a wrong hour.
    let minute = Field::Minute.check(minute)?;
    let hour = Field::Hour.check(hour)?;
    let second = Field::Second.check(second)?;
    let clock = hour * HOUR + minute * MINUTE + second * SECOND + nano;
    Ok(Some((clock, false)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_date(text: &str, pattern: &str) -> Option<String> {
        let date = parse(&Text::from(text), pattern, None, Class::LocalDate);
        date.ok().map(|date| date.to_string())
    }

    #[test]
    fn numbers_share_digits_with_those_that_follow() {
        let date = Some("2024-03-05".to_owned());
        assert_eq!(read_date("20240305", "yyyyMMdd"), date);
        assert_eq!(read_date("240305", "yyMMdd"), date);
        assert_eq!(read_date("2024065", "yyyyDDD"), date);
        assert_eq!(read_date("2024305", "yyyyMMdd"), None);
        assert_eq!(read_date("5032024", "dMMyyyy"), None);
        assert_eq!(read_date("50324", "dMMyy"), date);
    }

    #[test]
    fn only_patterns_accept_days_after_the_end_of_a_month() {
        let date = Some("2024-04-30".to_owned());
        assert_eq!(read_date("2024-04-31", "yyyy-MM-dd"), date);
        assert_eq!(read_date("2024-04-31", "ISO_LOCAL_DATE"), None);
    }

    #[test]
    fn letters_that_are_missing_here_are_refused() {
        for letter in "GQqwWecYFnNABgvp".chars() {
            let fault = check_pattern(&letter.to_string()).expect_err("not supported");
            assert!(matches!(*fault, Fault::Unsupported(..)), "{letter}");
        }
        let fault = check_pattern("b").expect_err("unknown");
        assert!(matches!(*fault, Fault::Exception { .. }));
    }
}
