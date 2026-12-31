//! `java.text.SimpleDateFormat`, with the names of US English.

use std::fmt::Write;

use rustgroovy_runtime::calendar::{OldTime, local, old_day, short_name};
use rustgroovy_runtime::{
    Class, DAYS, DateFormat, Fault, Host, LOCALES, MONTHS, Object, Result, Text, Time, Value,
};

use crate::date::{DAY, now};
use crate::time::{Arg, Found};

/// The first year in which every day is one of the Gregorian calendar.
const FIRST_GREGORIAN_YEAR: i32 = 1583;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// A letter of the pattern and how often it is there.
    Field(char, usize),
    Literal(char),
}

/// Creates a format with the default time zone.
pub(crate) fn new(host: &dyn Host, pattern: &str) -> Result<DateFormat> {
    compile(pattern)?;
    let zone = host.heap().default_zone()?;
    let now = OldTime::new(now(), &zone);
    let start = old_day(
        i64::from(now.date.year) - 80,
        i64::from(now.date.month) - 1,
        now.date.day.into(),
    );
    let century = zone.from_old_local(start * DAY + now.clock);
    Ok(DateFormat {
        pattern: pattern.into(),
        zone,
        is_lenient: true,
        century,
    })
}

/// Creates an object, or returns `None` for arguments that are not supported.
pub(crate) fn new_object(host: &mut dyn Host, args: &[Value]) -> Result<Option<Value>> {
    let args = Arg::all(host, args)?;
    let pattern = match &args[..] {
        [] => "M/d/yy, h:mm\u{202f}a".to_owned(),
        [Arg::Text(pattern)] => pattern.to_output(),
        [Arg::Text(pattern), Arg::Time(Time::Locale(locale))]
            if LOCALES[usize::from(*locale)].0 != "ROOT" =>
        {
            pattern.to_output()
        }
        _ => return Ok(None),
    };
    let format = new(host, &pattern)?;
    let format = Object::Time(Time::DateFormat(format.into()));
    Ok(Some(host.heap_mut().allocate(format)))
}

impl Part {
    fn is_number(&self) -> bool {
        match self {
            Self::Field('M' | 'L', count) => *count < 3,
            Self::Field(letter, _) => !"EazZX".contains(*letter),
            Self::Literal(_) => false,
        }
    }
}

/// Fails for a pattern that is not valid.
pub(crate) fn check(pattern: &str) -> Result<()> {
    compile(pattern).map(|_| ())
}

fn compile(pattern: &str) -> Result<Vec<Part>> {
    let mut parts = Vec::new();
    let mut chars = pattern.chars().peekable();
    let mut is_quoted = false;
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.next_if_eq(&'\'').is_some() {
                parts.push(Part::Literal('\''));
            } else {
                is_quoted = !is_quoted;
            }
        } else if is_quoted || !c.is_ascii_alphabetic() {
            parts.push(Part::Literal(c));
        } else {
            let mut count = 1;
            while chars.next_if_eq(&c).is_some() {
                count += 1;
            }
            if !"GyMdkHmsSEDFwWahKzZYuXL".contains(c) {
                let message = format!("Illegal pattern character '{c}'");
                return Err(Fault::illegal_argument(message));
            }
            if c == 'X' && count > 3 {
                let message = format!("invalid ISO 8601 format: length={count}");
                return Err(Fault::illegal_argument(message));
            }
            parts.push(Part::Field(c, count));
        }
    }
    if is_quoted {
        return Err(Fault::illegal_argument("Unterminated quote"));
    }
    Ok(parts)
}

pub(crate) fn format(format: &DateFormat, millis: i64) -> Result<String> {
    write(&format.pattern, &OldTime::new(millis, &format.zone))
}

/// The text of a time for a pattern.
pub(crate) fn write(pattern: &str, time: &OldTime) -> Result<String> {
    let mut out = String::new();
    for part in compile(pattern)? {
        match part {
            Part::Literal(c) => out.push(c),
            Part::Field(letter, count) => write_field(letter, count, time, &mut out)?,
        }
    }
    Ok(out)
}

fn write_field(letter: char, count: usize, time: &OldTime, out: &mut String) -> Result<()> {
    let date = time.date;
    let (month, day) = (usize::from(date.month), i64::from(date.day));
    let weekday = time.day_of_week();
    let first_of_year = old_day(date.year.into(), 0, 1);
    let day_of_year = time.day - first_of_year + 1;
    if "YwWF".contains(letter) && date.year < FIRST_GREGORIAN_YEAR {
        let feature = format!("the letter {letter} in a date format for years before 1583");
        return Err(Fault::unsupported(feature));
    }
    let next_year = old_day(i64::from(date.year) + 1, 0, 1);
    // Weeks start on Sunday, and the first week of a year has its first day.
    let sunday = time.day - weekday as i64;
    let in_next_year = sunday + 6 >= next_year;
    let number = match letter {
        'G' => {
            out.push_str(if date.year < 1 { "BC" } else { "AD" });
            return Ok(());
        }
        'y' | 'Y' => {
            let year = match letter {
                'Y' => i64::from(date.year) + i64::from(in_next_year),
                _ => time.year_of_era().into(),
            };
            if count == 2 { year % 100 } else { year }
        }
        'M' | 'L' if count >= 3 => {
            push_name(MONTHS[month - 1], count, out);
            return Ok(());
        }
        'E' => {
            push_name(DAYS[(weekday + 6) % 7], count, out);
            return Ok(());
        }
        'a' => {
            out.push_str(if time.hour() < 12 { "AM" } else { "PM" });
            return Ok(());
        }
        'z' if count >= 4 => {
            return Err(Fault::unsupported("the long name of a time zone"));
        }
        'z' => {
            out.push_str(time.zone_name_in_format());
            return Ok(());
        }
        'Z' | 'X' => {
            write_offset(letter, count, time.offset.seconds / 60, out);
            return Ok(());
        }
        'M' | 'L' => month as i64,
        'd' => day,
        'k' => (time.hour() + 23) % 24 + 1,
        'H' => time.hour(),
        'm' => time.minute(),
        's' => time.second(),
        'S' => time.clock % 1000,
        'D' => day_of_year,
        'F' => (day - 1) / 7 + 1,
        'w' if in_next_year => 1,
        'w' => (sunday - first_of_year + 6).div_euclid(7) + 1,
        'W' => {
            let first_of_month = time.day - day + 1;
            (sunday - first_of_month + 6).div_euclid(7) + 1
        }
        'h' => (time.hour() + 11) % 12 + 1,
        'K' => time.hour() % 12,
        _ => (weekday as i64 + 6) % 7 + 1,
    };
    let _ = write!(out, "{number:0count$}");
    Ok(())
}

fn push_name(name: &str, count: usize, out: &mut String) {
    if count >= 4 {
        *out += &name[..1];
        *out += &name[1..].to_ascii_lowercase();
    } else {
        *out += &short_name(name);
    }
}

fn write_offset(letter: char, count: usize, minutes: i32, out: &mut String) {
    if letter == 'X' && minutes == 0 {
        out.push('Z');
        return;
    }
    let sign = if minutes < 0 { '-' } else { '+' };
    let (hours, minutes) = (minutes.abs() / 60, minutes.abs() % 60);
    let _ = match (letter, count) {
        ('X', 1) => write!(out, "{sign}{hours:02}"),
        ('X', 3) => write!(out, "{sign}{hours:02}:{minutes:02}"),
        _ => write!(out, "{sign}{hours:02}{minutes:02}"),
    };
}

fn parse_error(text: &Text) -> Box<Fault> {
    let message = format!("Unparseable date: \"{}\"", text.to_output());
    Fault::exception("java.text.ParseException", message)
}

/// The parts of a date that a text has.
#[derive(Debug, Default)]
struct Parsed {
    year: Option<i64>,
    /// Whether the year has two digits and is in one of the 100 years of the format.
    has_century: bool,
    /// Where January is 0.
    month: Option<i64>,
    day: Option<i64>,
    day_of_year: Option<i64>,
    /// Where Sunday is 0.
    weekday: Option<i64>,
    hour: Option<i64>,
    /// The hour from 0 to 11.
    half_hour: Option<i64>,
    /// 1 for the afternoon.
    half: Option<i64>,
    /// Whether the hour of the half came after that of the day.
    is_half_last: bool,
    minute: Option<i64>,
    second: Option<i64>,
    milli: Option<i64>,
    /// The offset from UTC in seconds.
    offset: Option<i64>,
    /// Whether a part has a number that only a lenient format takes.
    is_out_of_range: bool,
}

/// Reads a date, and tells whether its text named the time zone UTC, which the format
/// has from then on.
pub(crate) fn parse(format: &DateFormat, text: &Text) -> Result<(i64, bool)> {
    let parts = compile(&format.pattern)?;
    let is_used = |letters: &str| {
        let mut parts = parts.iter();
        parts.any(|part| matches!(part, Part::Field(letter, _) if letters.contains(*letter)))
    };
    // How Java combines these depends on the order in which they were set.
    if is_used("GYwWF") || (is_used("Eu") && !is_used("dD")) || (is_used("D") && is_used("dML")) {
        let feature = format!("reading dates with the pattern {}", format.pattern);
        return Err(Fault::unsupported(feature));
    }
    let output = text.to_output();
    if output.chars().any(|c| !c.is_ascii() && c.is_numeric()) || output.contains("NaN") {
        return Err(Fault::unsupported("reading dates with these digits"));
    }
    let mut reader = Reader {
        text: &output,
        parsed: Parsed::default(),
        names_utc: false,
    };
    for (index, part) in parts.iter().enumerate() {
        let is_read = match *part {
            Part::Literal(c) => match reader.text.strip_prefix(c) {
                Some(rest) => {
                    reader.text = rest;
                    true
                }
                None => false,
            },
            Part::Field(letter, count) => {
                let is_joined = parts.get(index + 1).is_some_and(Part::is_number);
                reader.read(letter, count, is_joined, format)?
            }
        };
        if !is_read {
            return Err(parse_error(text));
        }
    }
    let names_utc = reader.names_utc;
    match reader.parsed.to_millis(format)? {
        Some(millis) => Ok((millis, names_utc)),
        None => Err(parse_error(text)),
    }
}

impl Parsed {
    /// The milliseconds since 1970, or `None` for a date that a strict format refuses.
    fn to_millis(&self, format: &DateFormat) -> Result<Option<i64>> {
        let year = self.year.unwrap_or(1970);
        let millis = self.in_year(format, year)?;
        let is_early = self.has_century && millis < format.century;
        let millis = if is_early {
            self.in_year(format, year + 100)?
        } else {
            millis
        };
        Ok((format.is_lenient || self.is_exact(format, millis)).then_some(millis))
    }

    fn in_year(&self, format: &DateFormat, year: i64) -> Result<i64> {
        let day = match self.day_of_year {
            Some(day) => old_day(year, 0, day),
            None => old_day(year, self.month.unwrap_or(0), self.day.unwrap_or(1)),
        };
        let hour = match self.hour {
            Some(hour) if !(self.is_half_last && self.half.is_some()) => hour,
            _ => self.half_hour.unwrap_or(0) + 12 * self.half.unwrap_or(0),
        };
        let minutes = hour * 60 + self.minute.unwrap_or(0);
        let seconds = minutes * 60 + self.second.unwrap_or(0);
        let local = local(day, seconds * 1000 + self.milli.unwrap_or(0))?;
        Ok(match self.offset {
            Some(offset) => local - offset * 1000,
            None => format.zone.from_old_local(local),
        })
    }

    /// Whether a time has all the parts that were read.
    fn is_exact(&self, format: &DateFormat, millis: i64) -> bool {
        let offset = self.offset.unwrap_or_else(|| {
            let offset = format.zone.offset_at(millis.div_euclid(1000));
            offset.seconds.into()
        });
        let utc = rustgroovy_runtime::Zone::gmt();
        let time = OldTime::new(millis + offset * 1000, &utc);
        let year = i64::from(time.date.year);
        let parts = [
            (self.month, i64::from(time.date.month) - 1),
            (self.day, time.date.day.into()),
            (self.day_of_year, time.day - old_day(year, 0, 1) + 1),
            (self.weekday, time.day_of_week() as i64),
            (self.hour, time.hour()),
            (self.half_hour, time.hour() % 12),
            (self.half, time.hour() / 12),
            (self.minute, time.minute()),
            (self.second, time.second()),
            (self.milli, time.clock % 1000),
        ];
        let is_same = |(wanted, found): (Option<i64>, i64)| wanted.is_none_or(|n| n == found);
        !self.is_out_of_range
            && year >= 1
            && self.year.is_none_or(|n| n % 100 == year % 100)
            && parts.into_iter().all(is_same)
    }
}

struct Reader<'a> {
    /// What is left of the text.
    text: &'a str,
    parsed: Parsed,
    names_utc: bool,
}

impl<'a> Reader<'a> {
    /// Reads one part of a date, or returns `false` if the text does not have it.
    fn read(
        &mut self,
        letter: char,
        count: usize,
        is_joined: bool,
        format: &DateFormat,
    ) -> Result<bool> {
        match letter {
            'M' | 'L' if count >= 3 => {
                self.parsed.month = self.name(&MONTHS);
                return Ok(self.parsed.month.is_some());
            }
            'E' => {
                self.parsed.weekday = self.name(&DAYS).map(|day| (day + 1) % 7);
                return Ok(self.parsed.weekday.is_some());
            }
            'a' => {
                self.parsed.half = self.name(&["AM", "PM"]);
                return Ok(self.parsed.half.is_some());
            }
            'z' | 'Z' | 'X' => {
                self.skip_spaces();
                return self.zone(letter, count, format);
            }
            _ => {}
        }
        let Some((number, digits)) = self.number(is_joined.then_some(count))? else {
            return Ok(false);
        };
        let parsed = &mut self.parsed;
        match letter {
            'y' => {
                parsed.has_century = count <= 2 && digits.len() == 2 && !digits.starts_with('-');
                parsed.year = Some(if parsed.has_century {
                    let start = OldTime::new(format.century, &format.zone).date.year;
                    let year = i64::from(start) / 100 * 100 + number;
                    year + if number < i64::from(start) % 100 {
                        100
                    } else {
                        0
                    }
                } else {
                    number
                });
            }
            'M' | 'L' => parsed.month = Some(number - 1),
            'd' => parsed.day = Some(number),
            'D' => parsed.day_of_year = Some(number),
            'u' => {
                parsed.weekday = Some(number.rem_euclid(7));
                parsed.is_out_of_range |= !(1..=7).contains(&number);
            }
            'H' | 'k' => {
                let is_midnight = letter == 'k' && number == 24;
                parsed.hour = Some(if is_midnight { 0 } else { number });
                parsed.is_out_of_range |= letter == 'k' && number == 0;
                parsed.is_half_last = false;
            }
            'h' | 'K' => {
                let is_midnight = letter == 'h' && number == 12;
                parsed.half_hour = Some(if is_midnight { 0 } else { number });
                parsed.is_out_of_range |= letter == 'h' && number == 0;
                parsed.is_half_last = true;
            }
            'm' => parsed.minute = Some(number),
            's' => parsed.second = Some(number),
            _ => parsed.milli = Some(number),
        }
        Ok(true)
    }

    fn skip_spaces(&mut self) {
        self.text = self.text.trim_start_matches([' ', '\t']);
    }

    /// Reads a whole number and returns it with its text. With a width, it and the
    /// spaces before it are in that many characters, which must all be there.
    fn number(&mut self, width: Option<usize>) -> Result<Option<(i64, &'a str)>> {
        let ends = self.text.char_indices().map(|(end, _)| end);
        let mut ends = ends.chain([self.text.len()]);
        let Some(end) = width.map_or(Some(self.text.len()), |width| ends.nth(width)) else {
            return Ok(None);
        };
        let whole = &self.text[..end];
        let text = whole.trim_start_matches([' ', '\t']);
        self.text = &self.text[whole.len() - text.len()..];
        let digits = text.strip_prefix('-').unwrap_or(text);
        let count = digits.bytes().take_while(u8::is_ascii_digit).count();
        let len = text.len() - digits.len() + count;
        if count == 0 {
            return Ok(None);
        }
        let number = text[..len].parse::<i32>();
        match number {
            // Java would read an exponent.
            Ok(number) if !text[len..].starts_with('E') => {
                self.text = &self.text[len..];
                Ok(Some((number.into(), &text[..len])))
            }
            _ => Err(Fault::unsupported("reading dates with these numbers")),
        }
    }

    /// Reads a name in full or its first three letters, and returns its place.
    fn name(&mut self, names: &[&str]) -> Option<i64> {
        let starts_with = |name: &str| {
            let start = self.text.get(..name.len());
            start.is_some_and(|start| start.eq_ignore_ascii_case(name))
        };
        for len in [usize::MAX, 3] {
            for (place, name) in names.iter().enumerate() {
                let name = &name[..name.len().min(len)];
                if starts_with(name) {
                    self.text = &self.text[name.len()..];
                    return Some(place as i64);
                }
            }
        }
        None
    }

    fn zone(&mut self, letter: char, count: usize, format: &DateFormat) -> Result<bool> {
        let text = self.text;
        if letter == 'X' {
            if let Some(rest) = text.strip_prefix('Z') {
                self.text = rest;
                self.parsed.offset = Some(0);
                return Ok(true);
            }
            return if text.starts_with(['+', '-']) {
                self.offset(text, count > 1, count == 3)
            } else {
                Ok(false)
            };
        }
        if text.is_empty() {
            return Ok(false);
        }
        if text.starts_with(['+', '-']) {
            return self.offset(text, true, false);
        }
        if let Some(rest) = text.strip_prefix("GMT") {
            if rest.starts_with(['+', '-']) {
                return self.offset(rest, true, true);
            }
            self.text = rest;
            self.parsed.offset = Some(0);
            return Ok(true);
        }
        let end = text.find(|c: char| !c.is_ascii_alphabetic());
        let (name, rest) = text.split_at(end.unwrap_or(text.len()));
        let zone = &format.zone;
        if name != "UTC" && zone.is_named_by_offset() {
            return Err(Fault::unsupported("reading this time zone of a date"));
        }
        let [standard, daylight] = &zone.names;
        let offset = if name == "UTC" {
            self.names_utc = true;
            Some(0)
        } else if name == standard && standard == daylight {
            // The name says nothing about daylight saving time.
            None
        } else if name == standard {
            Some(zone.standard().into())
        } else if name == daylight && zone.savings() != 0 {
            Some((zone.standard() + zone.savings()).into())
        } else {
            return Err(Fault::unsupported("reading this time zone of a date"));
        };
        self.text = rest;
        self.parsed.offset = offset;
        Ok(true)
    }

    /// Reads an offset such as `+01`, `+0130` or `+01:30`.
    fn offset(&mut self, text: &str, has_minutes: bool, has_colon: bool) -> Result<bool> {
        let len = 3 + if has_minutes { 2 } else { 0 } + usize::from(has_colon);
        let read = || {
            let digits = text.get(1..len)?;
            let (hours, minutes) = digits.split_at(2);
            let minutes = if has_colon {
                minutes.strip_prefix(':')?
            } else {
                minutes
            };
            let number = |text: &str, max: i64| {
                let is_number = text.bytes().all(|b| b.is_ascii_digit());
                let number = if is_number { text.parse().ok() } else { None };
                number.filter(|number| *number <= max)
            };
            let minutes = if has_minutes { number(minutes, 59)? } else { 0 };
            Some(number(hours, 23)? * 60 + minutes)
        };
        let Some(minutes) = read() else {
            return Err(Fault::unsupported("reading this time zone of a date"));
        };
        let start = self.text.len() - text.len() + len;
        self.text = &self.text[start..];
        let sign = if text.starts_with('-') { -1 } else { 1 };
        self.parsed.offset = Some(sign * minutes * 60);
        Ok(true)
    }
}

/// Calls a method of a `SimpleDateFormat`.
pub(crate) fn call(
    host: &mut dyn Host,
    receiver: Value,
    old: &DateFormat,
    name: &str,
    args: &[Arg],
) -> Result<Option<Found>> {
    let mut new = old.clone();
    let found = match (name, args) {
        ("format", [Arg::Time(Time::Moment(millis))]) => {
            return Ok(Some(Found::Text(format(old, *millis)?)));
        }
        ("format", [millis]) if let Some(millis) = millis.long() => {
            return Ok(Some(Found::Text(format(old, millis)?)));
        }
        ("parse", [Arg::Text(text)]) => {
            let (millis, names_utc) = parse(old, text)?;
            let found = Found::Time(Time::Moment(millis));
            if !names_utc || old.zone.id == "UTC" {
                return Ok(Some(found));
            }
            let utc = rustgroovy_runtime::Zone::of_time_zone("UTC");
            new.zone = utc.unwrap_or_else(rustgroovy_runtime::Zone::gmt).into();
            found
        }
        ("toPattern" | "toLocalizedPattern", []) => {
            return Ok(Some(Found::Text(old.pattern.to_string())));
        }
        ("getTimeZone", []) => return Ok(Some(Found::Time(Time::Zone(old.zone.clone())))),
        ("isLenient", []) => return Ok(Some(Found::Boolean(old.is_lenient))),
        ("clone", []) => {
            return Ok(Some(Found::Time(Time::DateFormat(new.into()))));
        }
        ("applyPattern", [Arg::Text(pattern)]) => {
            new.pattern = pattern.to_output().into();
            compile(&new.pattern)?;
            Found::Null
        }
        ("setTimeZone", [Arg::Time(Time::Zone(zone))]) => {
            new.zone = zone.clone();
            Found::Null
        }
        ("setLenient", [Arg::Boolean(is_lenient)]) => {
            new.is_lenient = *is_lenient;
            Found::Null
        }
        _ => return Ok(None),
    };
    if let Some(Object::Time(time)) = host.heap_mut().object_mut(receiver) {
        *time = Time::DateFormat(new.into());
    }
    Ok(Some(found))
}

/// Whether values of the class are the dates and formats of this module and `date`.
pub(crate) fn is_old(class: Class) -> bool {
    matches!(
        class,
        Class::Date | Class::ZoneInfo | Class::SimpleDateFormat | Class::GregorianCalendar
    )
}
