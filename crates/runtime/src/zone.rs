//! The time zones of Java and their offsets from UTC.
//!
//! `data/zones.txt` has them, and `data/zones.groovy` describes how it is written.

use std::fmt::{self, Display, Formatter};
use std::path::Path;
use std::rc::Rc;

use crate::calendar::{clamped, day_of_week, epoch_day, from_epoch_day};
use crate::{Fault, Result};

const DAY: i64 = 24 * 60 * 60;

/// 1900-01-01 and 2100-01-01 in seconds since 1970. Outside of these years,
/// `TimeZone` has simpler rules than `ZoneId`.
const YEAR_1900: i64 = -2_208_988_800;
const YEAR_2100: i64 = 4_102_444_800;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offset {
    pub seconds: i32,
    pub is_daylight_saving: bool,
}

/// What a clock in a zone shows around a local date and time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Local {
    Once(Offset),
    /// The clock was moved forward past this time, `at` seconds since 1970.
    Never {
        at: i64,
        before: Offset,
        after: Offset,
    },
    /// The clock was moved back over this time.
    Twice {
        before: Offset,
        after: Offset,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    pub id: String,
    /// The short names without and with daylight saving time.
    pub names: [String; 2],
    first: Offset,
    /// When the offset changed, in seconds since 1970, and the new offset.
    changes: Vec<(i64, Offset)>,
    /// The changes of each year after the last one of `changes`.
    yearly: Vec<Yearly>,
    /// The only offset with the second name in the text of a date format, where that is
    /// not the same as daylight saving time.
    daylight_name_for: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Yearly {
    month: u8,
    /// The first day of the month that it can be.
    day: u8,
    /// Where Monday is 0, or `None` if it is always on `day`.
    day_of_week: Option<u8>,
    time: i64,
    clock: Clock,
    standard: i32,
    after: Offset,
}

/// What the time of a yearly change refers to.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Clock {
    Wall,
    Standard,
    Utc,
}

/// A `java.time.ZoneId`.
#[derive(Debug, Clone, PartialEq)]
pub enum ZoneId {
    /// A `ZoneOffset` in seconds.
    Offset(i32),
    Region(Rc<Zone>),
}

impl ZoneId {
    /// The offset in seconds at a time in seconds since 1970.
    pub fn offset_at(&self, second: i64) -> i32 {
        match self {
            Self::Offset(offset) => *offset,
            Self::Region(zone) => zone.offset_at(second).seconds,
        }
    }
}

impl Display for ZoneId {
    fn fmt(&self, out: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Offset(0) => out.write_str("Z"),
            Self::Offset(offset) => {
                let sign = if *offset < 0 { '-' } else { '+' };
                let all = offset.unsigned_abs();
                write!(out, "{sign}{:02}:{:02}", all / 3600, all / 60 % 60)?;
                match all % 60 {
                    0 => Ok(()),
                    seconds => write!(out, ":{seconds:02}"),
                }
            }
            Self::Region(zone) => out.write_str(&zone.id),
        }
    }
}

struct Change {
    at: i64,
    before: Offset,
    after: Offset,
}

impl Zone {
    /// The zone with this name for `ZoneId.of`.
    pub fn find(id: &str) -> Option<Self> {
        Self::find_marked(id, " ")
    }

    fn find_marked(id: &str, marks: &str) -> Option<Self> {
        let mut entry = "";
        for line in include_str!("../data/zones.txt").lines() {
            let Some(zone) = line.strip_prefix([' ', '~']) else {
                entry = line;
                continue;
            };
            let mut words = zone.split(' ');
            if words.next() == Some(id) && line.starts_with(|mark| marks.contains(mark)) {
                let names = [words.next()?.to_owned(), words.next()?.to_owned()];
                let mut zone = Self::read(id.to_owned(), names, entry)?;
                zone.daylight_name_for = words.next().and_then(|offset| offset.parse().ok());
                return Some(zone);
            }
        }
        None
    }

    /// `TimeZone.getTimeZone(id)`, or `None` if Java returns GMT for want of a zone.
    pub fn of_time_zone(id: &str) -> Option<Self> {
        let Some(mut zone) = Self::find_marked(id, " ~") else {
            return Self::custom(id);
        };
        let standard = Offset {
            seconds: zone.standard(),
            is_daylight_saving: false,
        };
        let start = zone.offset_at(YEAR_1900);
        zone.changes.retain(|(at, _)| *at > YEAR_1900);
        if start != standard {
            zone.changes.insert(0, (YEAR_1900, start));
        }
        zone.first = standard;
        if zone.yearly.is_empty() && zone.offset_at(YEAR_2100) != standard {
            let end = YEAR_2100 - i64::from(standard.seconds);
            zone.changes.push((end, standard));
        }
        Some(zone)
    }

    /// A zone with a name such as `GMT+3`, `GMT-0530` or `GMT+01:02:03`.
    fn custom(id: &str) -> Option<Self> {
        let rest = id.strip_prefix("GMT")?;
        let digits = rest.strip_prefix(['+', '-'])?;
        let number = |text: &str, lengths: &[usize], max: i32| {
            let valid = lengths.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
            let number = if valid { text.parse().ok() } else { None };
            number.filter(|number| *number <= max)
        };
        let parts: Vec<&str> = digits.split(':').collect();
        let (hours, minutes, seconds) = match parts[..] {
            [digits] if digits.len() > 2 => {
                let (hours, minutes) = digits.split_at_checked(digits.len() - 2)?;
                (number(hours, &[1, 2], 23)?, number(minutes, &[2], 59)?, 0)
            }
            [hours] => (number(hours, &[1, 2], 23)?, 0, 0),
            [hours, minutes] => (number(hours, &[1, 2], 23)?, number(minutes, &[2], 59)?, 0),
            [hours, minutes, seconds] => (
                number(hours, &[1, 2], 23)?,
                number(minutes, &[2], 59)?,
                number(seconds, &[2], 59)?,
            ),
            _ => return None,
        };
        let sign = &rest[..1];
        let mut id = format!("GMT{sign}{hours:02}:{minutes:02}");
        if seconds != 0 {
            id += &format!(":{seconds:02}");
        }
        let seconds = hours * 3600 + minutes * 60 + seconds;
        Some(Self::fixed(
            id,
            if sign == "-" { -seconds } else { seconds },
        ))
    }

    /// A zone that always has the same offset.
    pub fn fixed(id: String, seconds: i32) -> Self {
        Self {
            names: [id.clone(), id.clone()],
            id,
            first: Offset {
                seconds,
                is_daylight_saving: false,
            },
            changes: Vec::new(),
            yearly: Vec::new(),
            daylight_name_for: None,
        }
    }

    /// The time zone `GMT`.
    pub fn gmt() -> Self {
        Self::fixed("GMT".to_owned(), 0)
    }

    /// The time zone that Java starts with.
    pub(crate) fn of_system() -> Result<Self> {
        let variable = std::env::var_os("TZ").filter(|name| !name.is_empty() && !cfg!(windows));
        if let Some(name) = variable {
            return Self::of_variable(&name.to_string_lossy());
        }
        const FILE: &str = "/etc/localtime";
        let id = iana_time_zone::get_timezone().ok();
        let id = id.or_else(|| same_file(Path::new(FILE), Path::new("/usr/share/zoneinfo")));
        match id {
            Some(id) => Self::of_time_zone(&id)
                .ok_or_else(|| Fault::unsupported(format!("the time zone {id} of the system"))),
            None if cfg!(windows) || Path::new(FILE).exists() => {
                Err(Fault::unsupported("the time zone of the system"))
            }
            None => Ok(Self::gmt()),
        }
    }

    /// The time zone for the variable `TZ`.
    fn of_variable(name: &str) -> Result<Self> {
        let id = name.strip_prefix(':').unwrap_or(name);
        let id = id.strip_prefix("posix/").unwrap_or(id);
        if let Some(zone) = Self::of_time_zone(id) {
            return Ok(zone);
        }
        // The C library takes an offset after a name as one to the west.
        let end = id.find(|c: char| !c.is_ascii_alphabetic());
        let (letters, offset) = id.split_at(end.unwrap_or(id.len()));
        if letters.len() >= 3 && !offset.is_empty() {
            let (sign, offset) = match offset.strip_prefix('-') {
                Some(offset) => ('+', offset),
                None => ('-', offset.strip_prefix('+').unwrap_or(offset)),
            };
            let zone = Self::custom(&format!("GMT{sign}{offset}"));
            if let Some(zone) = zone.filter(|_| offset.contains(':') || offset.len() <= 2) {
                return Ok(match zone.first.seconds {
                    0 => Self::gmt(),
                    _ => zone,
                });
            }
        }
        if id.starts_with('/')
            || id.contains(|c: char| !c.is_ascii_alphabetic() && !"/_".contains(c))
        {
            let feature = format!("the time zone {name} in the variable TZ");
            return Err(Fault::unsupported(feature));
        }
        Ok(Self::gmt())
    }

    fn read(id: String, names: [String; 2], entry: &str) -> Option<Self> {
        let mut parts = entry.split('|');
        let offsets: Option<Vec<Offset>> = parts.next()?.split(' ').map(read_offset).collect();
        let offsets = offsets?;
        let offset = |letter: u8| offsets.get(usize::from(letter.checked_sub(b'A')?)).copied();

        let text = parts.next()?;
        let first = offset(*text.as_bytes().first()?)?;
        let mut rest = &text[1..];
        let mut at = 0;
        let mut changes = Vec::new();
        while let Some(letter) = rest.bytes().next() {
            let end = rest[1..].find(|c: char| c.is_ascii_uppercase());
            let end = end.map_or(rest.len(), |end| end + 1);
            at += i64::from_str_radix(&rest[1..end], 36).ok()?;
            changes.push((at, offset(letter)?));
            rest = &rest[end..];
        }
        let yearly = parts.next()?.split_terminator(',').map(read_yearly);
        Some(Self {
            id,
            names,
            first,
            changes,
            yearly: yearly.collect::<Option<_>>()?,
            daylight_name_for: None,
        })
    }

    /// The offset of a zone that never has another one.
    pub fn only_offset(&self) -> Option<i32> {
        let is_fixed = self.changes.is_empty() && self.yearly.is_empty();
        is_fixed.then_some(self.first.seconds)
    }

    /// The short name for one of the offsets in the text of a date format.
    pub fn name_in_format(&self, offset: Offset) -> &str {
        let is_second = match self.daylight_name_for {
            Some(daylight) => offset.seconds == daylight,
            None => offset.is_daylight_saving,
        };
        &self.names[usize::from(is_second)]
    }

    /// The offset at a time in seconds since 1970.
    pub fn offset_at(&self, second: i64) -> Offset {
        self.last_change(second, |change| change.at <= second)
            .map_or(self.first, |change| change.after)
    }

    /// The offsets for a local date and time, in seconds since 1970-01-01T00:00 on the same clock.
    pub fn offsets_of(&self, second: i64) -> Local {
        let last = self.last_change(second, |change| {
            second >= change.at + i64::from(change.before.seconds.min(change.after.seconds))
        });
        let Some(Change { at, before, after }) = last else {
            return Local::Once(self.first);
        };
        if second >= at + i64::from(before.seconds.max(after.seconds)) {
            Local::Once(after)
        } else if before.seconds < after.seconds {
            Local::Never { at, before, after }
        } else {
            Local::Twice { before, after }
        }
    }

    /// The offset without daylight saving time that is used now, in seconds.
    pub fn standard(&self) -> i32 {
        if let Some(yearly) = self.yearly.first() {
            return yearly.standard;
        }
        let last = self.changes.last().map_or(self.first, |change| change.1);
        last.seconds - if last.is_daylight_saving { 3600 } else { 0 }
    }

    /// How many seconds the clock is moved each year, or 0.
    pub fn savings(&self) -> i32 {
        let mut savings = self
            .yearly
            .iter()
            .map(|yearly| yearly.after.seconds - yearly.standard);
        savings.find(|savings| *savings != 0).unwrap_or(0)
    }

    /// Whether date formats of Java choose between the names by the offset, and not by
    /// whether it is daylight saving time.
    pub fn is_named_by_offset(&self) -> bool {
        self.daylight_name_for.is_some()
    }

    /// The time in milliseconds since 1970 when the clock shows a local one, for the
    /// classes of `java.util`.
    pub fn from_old_local(&self, local: i64) -> i64 {
        let offset = match self.offsets_of(local.div_euclid(1000)) {
            Local::Once(offset) => offset,
            Local::Never { before, .. } => before,
            Local::Twice { after, .. } => after,
        };
        local - i64::from(offset.seconds) * 1000
    }

    /// The last change that `is_past` accepts, which is near `second` if it is a yearly one.
    fn last_change(&self, second: i64, is_past: impl Fn(&Change) -> bool) -> Option<Change> {
        let last = self.changes.last().copied();
        if let Some((end, mut before)) = last
            && !self.yearly.is_empty()
        {
            let year = from_epoch_day(second.div_euclid(DAY)).year;
            let mut found = None;
            for year in year - 1..=year + 1 {
                for yearly in &self.yearly {
                    let after = yearly.after;
                    let at = yearly.in_year(year, before);
                    let change = Change { at, before, after };
                    before = after;
                    if at > end && is_past(&change) {
                        found = Some(change);
                    }
                }
            }
            if found.is_some() {
                return found;
            }
        }
        let change = |index: usize| {
            let (at, after) = self.changes[index];
            let before = index
                .checked_sub(1)
                .map_or(self.first, |i| self.changes[i].1);
            Change { at, before, after }
        };
        let mut indexes = (0..self.changes.len()).rev();
        indexes.find(|index| is_past(&change(*index))).map(change)
    }
}

impl Yearly {
    fn in_year(&self, year: i32, before: Offset) -> i64 {
        let mut day = epoch_day(clamped(year, self.month, self.day));
        if let Some(wanted) = self.day_of_week {
            let current = day_of_week(from_epoch_day(day));
            day += i64::from((wanted + 7 - current) % 7);
        }
        let offset = match self.clock {
            Clock::Wall => before.seconds,
            Clock::Standard => self.standard,
            Clock::Utc => 0,
        };
        day * DAY + self.time - i64::from(offset)
    }
}

/// The zone whose file in a directory is the same as another file.
fn same_file(file: &Path, zones: &Path) -> Option<String> {
    let wanted = std::fs::read(file).ok()?;
    let lines = include_str!("../data/zones.txt").lines();
    let mut ids = lines.filter_map(|line| line.strip_prefix(' ')?.split(' ').next());
    let found = ids.find(|id| std::fs::read(zones.join(id)).is_ok_and(|data| data == wanted));
    found.map(str::to_owned)
}

fn read_offset(text: &str) -> Option<Offset> {
    let seconds = text.trim_end_matches('*');
    Some(Offset {
        seconds: seconds.parse().ok()?,
        is_daylight_saving: seconds.len() < text.len(),
    })
}

fn read_yearly(text: &str) -> Option<Yearly> {
    let mut words = text.split(' ');
    let month = words.next()?.parse().ok()?;
    let day = words.next()?.parse().ok()?;
    let day_of_week = words.next()?.parse::<u8>().ok()?.checked_sub(1);
    let time = words.next()?.parse().ok()?;
    let clock = match words.next()? {
        "WALL" => Clock::Wall,
        "STANDARD" => Clock::Standard,
        "UTC" => Clock::Utc,
        _ => return None,
    };
    let standard = words.next()?.parse().ok()?;
    let seconds = words.next()?.parse().ok()?;
    Some(Yearly {
        month,
        day,
        day_of_week,
        time,
        clock,
        standard,
        after: Offset {
            seconds,
            is_daylight_saving: seconds != standard,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(id: &str) -> Zone {
        Zone::find(id).unwrap_or_else(|| panic!("{id} cannot be read"))
    }

    fn seconds(date: (i32, u8, u8), hour: i64, minute: i64) -> i64 {
        epoch_day(clamped(date.0, date.1, date.2)) * DAY + (hour * 60 + minute) * 60
    }

    #[test]
    fn every_zone_can_be_read() {
        let lines = include_str!("../data/zones.txt").lines();
        let ids = lines.filter_map(|line| line.strip_prefix(' ')?.split(' ').next());
        assert_eq!(ids.map(|id| assert_eq!(zone(id).id, id)).count(), 604);
        for id in ["", "Europe", "europe/berlin", "EST", "X/Y"] {
            assert!(Zone::find(id).is_none(), "{id}");
        }
    }

    #[test]
    fn offsets_follow_past_and_yearly_changes() {
        let offset = |id, second| {
            let Offset {
                seconds,
                is_daylight_saving,
            } = zone(id).offset_at(second);
            (seconds, is_daylight_saving)
        };
        assert_eq!(offset("Europe/Istanbul", 1_400_000_000), (10_800, true));
        assert_eq!(offset("Europe/Istanbul", 1_700_000_000), (10_800, false));
        assert_eq!(offset("Europe/Berlin", -3_000_000_000), (3208, false));
        let summer = seconds((2124, 3, 26), 1, 0);
        assert_eq!(offset("Europe/Berlin", summer - 1), (3600, false));
        assert_eq!(offset("Europe/Berlin", summer), (7200, true));
        assert_eq!(
            offset("America/Indiana/Knox", 700_046_688),
            (-18_000, false)
        );
    }

    #[test]
    fn local_times_can_be_missing_or_come_twice() {
        let berlin = zone("Europe/Berlin");
        let winter = berlin.offset_at(seconds((2024, 1, 1), 0, 0));
        let summer = berlin.offset_at(seconds((2024, 7, 1), 0, 0));
        let spring = |hour, minute| berlin.offsets_of(seconds((2024, 3, 31), hour, minute));
        assert_eq!(spring(1, 59), Local::Once(winter));
        let (before, after) = (winter, summer);
        let at = seconds((2024, 3, 31), 1, 0);
        assert_eq!(spring(2, 0), Local::Never { at, before, after });
        assert_eq!(spring(3, 0), Local::Once(summer));
        let autumn = |hour, minute| berlin.offsets_of(seconds((2024, 10, 27), hour, minute));
        let (before, after) = (summer, winter);
        assert_eq!(autumn(2, 59), Local::Twice { before, after });
        assert_eq!(autumn(3, 0), Local::Once(winter));
    }
}
