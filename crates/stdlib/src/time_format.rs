//! `java.time.format.DateTimeFormatter`: patterns, and writing and reading
//! dates and times with them. Names are those of US English.
//!
//! The behavior is that of `DateTimeFormatter` in OpenJDK 27.

use rustgroovy_runtime::{Class, DAYS, Date, Fault, MONTHS, Result, SECOND, Text, Time};

use crate::time::{
    Field, HOUR, MINUTE, date_error, days_of_month, get, new_date, plus, unsupported_type, year_day,
};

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
    Optional(Vec<Part>),
}

struct Formatter {
    parts: Vec<Part>,
    /// Whether days that a month does not have are errors.
    strict: bool,
    /// Whether Java also reads an offset from UTC after the rest.
    offset: bool,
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
        "ISO_DATE",
        "ISO_TIME",
        "ISO_DATE_TIME",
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
            offset: false,
        });
    };
    let mut section = Section::default();
    if name == "BASIC_ISO_DATE" {
        section.number(Field::Year, 4, 4, Sign::NotNegative);
        section.number(Field::Month, 2, 2, Sign::NotNegative);
        section.number(Field::DayOfMonth, 2, 2, Sign::NotNegative);
    } else {
        if name.contains("DATE") {
            section.number(Field::Year, 4, 10, Sign::ExceedsPad);
            section.push(literal("-"));
            section.number(Field::Month, 2, 2, Sign::NotNegative);
            section.push(literal("-"));
            section.number(Field::DayOfMonth, 2, 2, Sign::NotNegative);
        }
        if name.contains("DATE_TIME") {
            section.push(Part::Separator);
        }
        if name.contains("TIME") {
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
            section.push(Part::Optional(seconds.finish()));
        }
    }
    Ok(Formatter {
        parts: section.finish(),
        strict: true,
        offset: !name.contains("LOCAL"),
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

/// `formatter.format(value)`
pub(crate) fn format(value: &Time, pattern: &str) -> Result<String> {
    let mut out = String::new();
    write(value, &formatter(pattern)?.parts, &mut out)?;
    Ok(out)
}

fn write(value: &Time, parts: &[Part], out: &mut String) -> Result<()> {
    let read = |field: Field| {
        get(value, field)
            .ok_or_else(|| unsupported_type(format!("Unsupported field: {}", field.name())))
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
            // Left out if the value lacks one of the fields.
            Part::Optional(parts) => {
                if has_fields(value, parts) {
                    write(value, parts, out)?;
                }
            }
        }
    }
    Ok(())
}

fn has_fields(value: &Time, parts: &[Part]) -> bool {
    parts.iter().all(|part| match part {
        Part::Number(Number { field, .. }) | Part::Name(field, _) => get(value, *field).is_some(),
        Part::Fraction { .. } => get(value, Field::Nano).is_some(),
        Part::Literal(_) | Part::Separator | Part::Optional(_) => true,
    })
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

/// `LocalDate.parse(text, formatter)` and the same for the other classes.
pub(crate) fn parse(text: &Text, pattern: &str, class: Class) -> Result<Time> {
    let formatter = formatter(pattern)?;
    let units: Vec<u16> = text.units().collect();
    let error = |reason: String| {
        let shown = match units.len() {
            ..=64 => text.to_output(),
            _ => format!("{}...", text.slice(0, 64).to_output()),
        };
        let message = format!("Text '{shown}' could not be parsed{reason}");
        Fault::exception(PARSE_ERROR, message)
    };
    let mut fields = Fields::default();
    let result = read(&formatter.parts, &units, 0, &mut fields).and_then(|end| {
        if end == units.len() {
            return resolve(fields, formatter.strict, class);
        }
        Err(Failure::Fault(if formatter.offset {
            Fault::unsupported("reading the offset of a time")
        } else {
            error(format!(", unparsed text found at index {end}"))
        }))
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
fn read(parts: &[Part], text: &[u16], start: usize, fields: &mut Fields) -> Parsing<usize> {
    let mut at = start;
    for part in parts {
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
            Part::Optional(parts) => {
                let mut with = *fields;
                match read(parts, text, at, &mut with) {
                    Ok(end) => {
                        *fields = with;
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
fn resolve(mut fields: Fields, strict: bool, class: Class) -> Parsing<Time> {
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
    let found = match (class, date, clock) {
        (Class::LocalDate, Some(date), _) => Some(Time::Date(date)),
        (Class::LocalTime, _, Some(clock)) => Some(Time::Clock(clock)),
        (Class::LocalDateTime, Some(date), Some(clock)) => Some(Time::DateTime(date, clock)),
        _ => None,
    };
    if let Some(found) = found {
        return Ok(found);
    }
    let whole = date.map(Time::Date).or(clock.map(Time::Clock));
    let left = left.iter().filter(|(field, _)| {
        // The others were compared with the date or the time above.
        whole
            .as_ref()
            .is_none_or(|whole| get(whole, *field).is_none())
    });
    let left: Vec<_> = left.collect();
    // Java also lists the milliseconds and microseconds next to the seconds.
    if left.len() > 1 || matches!(left[..], [(Field::Second, _)]) {
        let feature = "the message for a text without a whole date or time";
        return Err(Failure::Fault(Fault::unsupported(feature)));
    }
    let left = left.first();
    let left = left.map_or(String::new(), |(field, value)| {
        format!("{}={value}", field.name())
    });
    let whole = whole.map_or(String::new(), |whole| format!(" resolved to {whole}"));
    let class = class.simple_name();
    Err(Failure::Invalid(format!(
        "Unable to obtain {class} from TemporalAccessor: {{{left}}},ISO{whole} of type \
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
        let date = parse(&Text::from(text), pattern, Class::LocalDate);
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
        for letter in "GQqwWecYFnNABgzVOXxZvp".chars() {
            let fault = check_pattern(&letter.to_string()).expect_err("not supported");
            assert!(matches!(*fault, Fault::Unsupported(..)), "{letter}");
        }
        let fault = check_pattern("b").expect_err("unknown");
        assert!(matches!(*fault, Fault::Exception { .. }));
    }
}
