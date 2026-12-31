//! `java.util.GregorianCalendar`.

use std::rc::Rc;

use crate::calendar::{
    CUTOVER, DAY, MAX_DAY, OldTime, days_of_month, from_old_day, local, old_day, too_far,
};
use crate::{Date, Fault, Result, Zone};

/// The numbers of the fields, which are the values of constants such as `Calendar.YEAR`.
pub mod field {
    pub const ERA: usize = 0;
    pub const YEAR: usize = 1;
    pub const MONTH: usize = 2;
    pub const WEEK_OF_YEAR: usize = 3;
    pub const WEEK_OF_MONTH: usize = 4;
    pub const DATE: usize = 5;
    pub const DAY_OF_YEAR: usize = 6;
    pub const DAY_OF_WEEK: usize = 7;
    pub const DAY_OF_WEEK_IN_MONTH: usize = 8;
    pub const AM_PM: usize = 9;
    pub const HOUR: usize = 10;
    pub const HOUR_OF_DAY: usize = 11;
    pub const MINUTE: usize = 12;
    pub const SECOND: usize = 13;
    pub const MILLISECOND: usize = 14;
    pub const ZONE_OFFSET: usize = 15;
    pub const DST_OFFSET: usize = 16;
}
use field::*;

pub const FIELDS: usize = 17;

/// The highest number of weeks, days or halves of a day. Beyond it, the numbers of Java overflow.
pub const MAX_COUNT: u32 = 100_000_000;

/// How weeks are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weeks {
    /// The first day of a week, where Sunday is 1.
    pub first_day: i32,
    /// How many days the first week of a month or year has at least.
    pub min_days: i32,
}

/// Weeks start on Sunday, and the first week of a year has its first day.
pub const US_WEEKS: Weeks = Weeks {
    first_day: 1,
    min_days: 1,
};

impl Weeks {
    /// The first day of the week with this day.
    fn start(self, day: i64) -> i64 {
        day - (day + 5 - i64::from(self.first_day)).rem_euclid(7)
    }

    /// The first day of the first week in a month or year that starts with this day.
    pub fn first(self, start: i64) -> i64 {
        let week = self.start(start);
        if week + 7 - start < self.min_days.into() {
            week + 7
        } else {
            week
        }
    }

    /// The number of the week with this day in a month or year.
    pub fn number(self, day: i64, start: i64) -> i64 {
        (day - self.first(start)).div_euclid(7) + 1
    }

    /// The year that the week of a day belongs to, and the number of the week in it.
    pub fn of_year(self, day: i64, year: i64) -> (i64, i64) {
        let year = if day >= self.first(old_day(year + 1, 0, 1)) {
            year + 1
        } else if day < self.first(old_day(year, 0, 1)) {
            year - 1
        } else {
            year
        };
        (year, self.number(day, old_day(year, 0, 1)))
    }
}

/// A field of a calendar.
#[derive(Debug, Clone, Copy, Default)]
struct Field {
    value: i32,
    /// 0 if the field is not set, 1 if it follows from the time, and more the later a script
    /// set it.
    order: u32,
}

#[derive(Debug, Clone)]
pub struct Calendar {
    pub zone: Rc<Zone>,
    pub weeks: Weeks,
    /// The milliseconds since 1970, which already include what was set.
    pub millis: i64,
    /// What `get` returned last and what was set after that, or `None` if nothing was set.
    pending: Option<[Field; FIELDS]>,
    state: State,
}

/// What happened last to a calendar with pending fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// A field was set or cleared.
    Changed,
    /// `getTime` was called, so the next field that is set does not see the older ones.
    Read,
    /// The time zone was changed, but the fields are still those of the old one.
    Moved,
}

impl PartialEq for Calendar {
    fn eq(&self, other: &Self) -> bool {
        self.millis == other.millis && self.weeks == other.weeks && self.zone == other.zone
    }
}

/// Whether a year has weeks and days that are counted across the change of the calendar.
pub fn is_near_cutover(year: i64) -> bool {
    (1582..=1583).contains(&year)
}

impl Calendar {
    pub fn new(millis: i64, zone: Rc<Zone>) -> Self {
        Self {
            zone,
            weeks: US_WEEKS,
            millis,
            pending: None,
            state: State::Changed,
        }
    }

    pub fn time(&self) -> OldTime<'_> {
        OldTime::new(self.millis, &self.zone)
    }

    /// What `get` returns for a field.
    pub fn get(&self, field: usize) -> Result<i32> {
        let time = self.time();
        let Date { year, month, day } = time.date;
        let (month, day) = (i64::from(month), i64::from(day));
        let is_of_week = matches!(field, WEEK_OF_YEAR | WEEK_OF_MONTH);
        if (is_of_week || field == DAY_OF_YEAR) && is_near_cutover(year.into()) {
            return Err(Fault::unsupported(
                "weeks and days of the years 1582 and 1583 in a Calendar",
            ));
        }
        let year = i64::from(year);
        Ok(match field {
            ERA => i32::from(year > 0),
            YEAR => time.year_of_era(),
            MONTH => month as i32 - 1,
            WEEK_OF_YEAR => self.weeks.of_year(time.day, year).1 as i32,
            WEEK_OF_MONTH => self.weeks.number(time.day, time.day - day + 1) as i32,
            DATE => day as i32,
            DAY_OF_YEAR => (time.day - old_day(year, 0, 1)) as i32 + 1,
            DAY_OF_WEEK => time.day_of_week() as i32 + 1,
            DAY_OF_WEEK_IN_MONTH => (day as i32 - 1) / 7 + 1,
            AM_PM => (time.hour() / 12) as i32,
            HOUR => (time.hour() % 12) as i32,
            HOUR_OF_DAY => time.hour() as i32,
            MINUTE => time.minute() as i32,
            SECOND => time.second() as i32,
            MILLISECOND => (time.clock % 1000) as i32,
            ZONE_OFFSET => (time.offset.seconds - self.savings()?) * 1000,
            _ => self.savings()? * 1000,
        })
    }

    /// The daylight saving time in seconds, as far as the zone tells. In the 1940s, some
    /// clocks were two hours ahead of a standard time that has changed since.
    fn savings(&self) -> Result<i32> {
        let offset = self.time().offset;
        let (standard, savings) = (self.zone.standard(), self.zone.savings());
        if !offset.is_daylight_saving {
            Ok(0)
        } else if savings != 0 && offset.seconds == standard + savings && self.millis >= 0 {
            Ok(savings)
        } else {
            Err(Fault::unsupported(
                "the daylight saving time of a Calendar at this time",
            ))
        }
    }

    /// Makes the fields follow from the time.
    pub fn complete(&mut self) {
        self.pending = None;
    }

    /// Does the same for `getTime`, after which fields that were not set still are not until
    /// another one is.
    pub fn read(&mut self) {
        if self.is_changed()
            && let Some(mut fields) = self.pending
        {
            self.complete();
            for (new, old) in self.fields().iter().zip(&mut fields) {
                *old = Field {
                    value: new.value,
                    order: old.order.min(1),
                };
            }
            self.pending = Some(fields);
            self.state = State::Read;
        }
    }

    /// `calendar.setTimeZone(zone)`
    pub fn set_zone(&mut self, zone: Rc<Zone>) -> Result<()> {
        // Java keeps the fields of the old zone until something reads them.
        let is_changed = self.is_changed();
        self.pending = Some(self.fields());
        self.zone = zone;
        if is_changed {
            return self.resolve();
        }
        self.state = State::Moved;
        Ok(())
    }

    /// Whether a field was set or cleared since the time was read.
    fn is_changed(&self) -> bool {
        self.pending.is_some() && self.state == State::Changed
    }

    /// Whether the time zone was changed and nothing read the fields after that.
    pub fn has_fields_of_old_zone(&self) -> bool {
        self.pending.is_some() && self.state == State::Moved
    }

    /// Changes how weeks are counted.
    pub fn set_weeks(&mut self, weeks: Weeks) -> Result<()> {
        self.weeks = weeks;
        let Some(mut fields) = self.pending else {
            return Ok(());
        };
        if [WEEK_OF_YEAR, WEEK_OF_MONTH]
            .iter()
            .all(|field| fields[*field].order != 1)
        {
            return self.resolve();
        }
        if self.state != State::Moved
            || fields[ERA].value == 0
            || is_near_cutover(fields[YEAR].value.into())
        {
            return Err(Fault::unsupported(
                "changing the weeks of a Calendar after setting a field",
            ));
        }
        let [year, month, date] = [YEAR, MONTH, DATE].map(|field| i64::from(fields[field].value));
        let start = old_day(year, month, 1);
        let day = start + date - 1;
        fields[WEEK_OF_YEAR].value = weeks.of_year(day, year).1 as i32;
        fields[WEEK_OF_MONTH].value = weeks.number(day, start) as i32;
        self.pending = Some(fields);
        Ok(())
    }

    pub fn is_set(&self, field: usize) -> bool {
        self.pending.is_none_or(|fields| fields[field].order > 0)
    }

    /// `calendar.clear()`
    pub fn clear(&mut self) -> Result<()> {
        self.pending = Some([Field::default(); FIELDS]);
        self.state = State::Changed;
        self.resolve()
    }

    /// What the fields are now.
    fn fields(&self) -> [Field; FIELDS] {
        self.pending.unwrap_or_else(|| {
            std::array::from_fn(|field| Field {
                // The numbers of weeks and days are only missing near the year 1582, where
                // `day` does not use them.
                value: self.get(field).unwrap_or_default(),
                order: 1,
            })
        })
    }

    fn change(&mut self, field: usize, value: i32, order: impl Fn(u32) -> u32) -> Result<()> {
        if (self.millis / DAY).abs() > MAX_DAY {
            return Err(too_far());
        }
        let is_in_range = match field {
            ERA => (0..=1).contains(&value),
            YEAR => value.unsigned_abs() <= 3 * MAX_COUNT,
            WEEK_OF_YEAR..=AM_PM => value.unsigned_abs() <= MAX_COUNT,
            _ => true,
        };
        if !is_in_range {
            return Err(Fault::unsupported(format!(
                "the number {value} for a field of a Calendar"
            )));
        }
        let mut fields = self.fields();
        let last = fields.iter().map(|field| field.order).max();
        let order = order(last.unwrap_or_default().max(1));
        fields[field] = Field { value, order };
        self.pending = Some(fields);
        self.state = State::Changed;
        self.resolve()
    }

    /// `calendar.set(field, value)`
    pub fn set(&mut self, field: usize, value: i32) -> Result<()> {
        if self.state == State::Read {
            self.complete();
        }
        self.change(field, value, |last| last + 1)
    }

    /// `calendar.clear(field)`
    pub fn clear_field(&mut self, field: usize) -> Result<()> {
        self.change(field, 0, |_| 0)
    }

    /// Sets the time after a field was added to or rolled.
    pub fn move_to(&mut self, field: usize, millis: i64, is_added: bool) -> Result<()> {
        // Java only sets some fields for these, so the others follow later.
        let set: &[usize] = match field {
            YEAR | MONTH => &[ERA, YEAR, MONTH, DATE],
            DAY_OF_WEEK if !is_added => &[WEEK_OF_YEAR, DAY_OF_WEEK],
            DATE..=AM_PM | MINUTE..=MILLISECOND if !is_added => &[field],
            _ => &[],
        };
        self.complete();
        let old = self.clone();
        let new = Self {
            millis,
            ..old.clone()
        };
        for other in set {
            let value = new.get(*other)?;
            if *other == field || field == DAY_OF_WEEK || value != old.get(*other)? {
                self.set(*other, value)?;
            }
        }
        self.millis = millis;
        Ok(())
    }

    /// Sets the time from the fields.
    fn resolve(&mut self) -> Result<()> {
        let Some(fields) = self.pending else {
            return Ok(());
        };
        let order = |field: usize| fields[field].order;
        let value = |field: usize, default: i64| match fields[field] {
            Field { order: 0, .. } => default,
            Field { value, .. } => value.into(),
        };
        let year = value(YEAR, 1970);
        let year = if order(ERA) > 0 && value(ERA, 1) == 0 {
            1 - year
        } else {
            year
        };
        let is_half_missing = order(HOUR).min(order(AM_PM)) == 0;
        let hour = if order(HOUR_OF_DAY) >= order(HOUR).max(order(AM_PM))
            || order(HOUR_OF_DAY) > 0 && is_half_missing
        {
            value(HOUR_OF_DAY, 0)
        } else {
            value(HOUR, 0) + 12 * value(AM_PM, 0)
        };
        let clock =
            ((hour * 60 + value(MINUTE, 0)) * 60 + value(SECOND, 0)) * 1000 + value(MILLISECOND, 0);
        let day = self.day(year, &fields)?;
        let local = local(day, clock)?;
        let is_julian = local.div_euclid(DAY) < CUTOVER;
        if year < 1582 && !is_julian || year > 1582 && is_julian {
            return Err(Fault::unsupported(
                "fields of a Calendar that lead to the other side of October 1582",
            ));
        }
        self.millis = self.zone.from_old_local(local);
        Ok(())
    }

    fn day(&self, year: i64, fields: &[Field; FIELDS]) -> Result<i64> {
        let value = |field: usize, default: i64| match fields[field] {
            Field { order: 0, .. } => default,
            Field { value, .. } => value.into(),
        };
        // When the fields of a way were set, the last one first, or nothing if one is missing.
        let latest = |names: &[usize]| {
            let mut orders: Vec<u32> = names.iter().map(|name| fields[*name].order).collect();
            orders.sort_unstable_by(|a, b| b.cmp(a));
            if orders.contains(&0) {
                orders.clear();
            }
            orders
        };
        let ways = [
            (DATE, latest(&[DATE])),
            (WEEK_OF_MONTH, latest(&[WEEK_OF_MONTH, DAY_OF_WEEK])),
            (
                DAY_OF_WEEK_IN_MONTH,
                latest(&[DAY_OF_WEEK_IN_MONTH, DAY_OF_WEEK]),
            ),
            (DAY_OF_YEAR, latest(&[DAY_OF_YEAR])),
            (WEEK_OF_YEAR, latest(&[WEEK_OF_YEAR, DAY_OF_WEEK])),
        ];
        let mut way = &ways[0];
        for other in &ways[1..] {
            let mut orders = other.1.iter().zip(&way.1);
            let difference = orders.find(|(a, b)| a != b);
            if way.1.is_empty() || difference.is_some_and(|(a, b)| a > b) {
                way = other;
            }
        }
        let (mut way, is_missing) = (way.0, way.1.is_empty());
        if is_missing {
            let set = [
                DAY_OF_WEEK,
                WEEK_OF_MONTH,
                DAY_OF_WEEK_IN_MONTH,
                WEEK_OF_YEAR,
            ];
            let set = set.into_iter().filter(|field| fields[*field].order > 0);
            // A day of a week does not count if there is something else.
            let set = set.max_by_key(|field| match *field {
                DAY_OF_WEEK => 0,
                field => fields[field].order,
            });
            way = match set {
                Some(DAY_OF_WEEK) => DAY_OF_WEEK_IN_MONTH,
                Some(field) => field,
                None => DATE,
            };
        }
        if way != DATE && is_near_cutover(year) {
            return Err(Fault::unsupported(
                "weeks and days of the years 1582 and 1583 in a Calendar",
            ));
        }
        let month = value(MONTH, 0);
        let weeks = self.weeks;
        // The days from the first one of a week.
        let weekday = value(DAY_OF_WEEK, weeks.first_day.into());
        let in_week = (weekday - i64::from(weeks.first_day)).rem_euclid(7);
        Ok(match way {
            WEEK_OF_MONTH => {
                weeks.first(old_day(year, month, 1)) + 7 * (value(way, 1) - 1) + in_week
            }
            DAY_OF_WEEK_IN_MONTH => {
                let start = old_day(year, month, 1);
                let count = value(way, 1);
                // The last ones have negative numbers.
                if count < 0 {
                    let last = old_day(year, month + 1, 0);
                    last - (last + 5 - weekday).rem_euclid(7) + 7 * (count + 1)
                } else {
                    start + (weekday - 5 - start).rem_euclid(7) + 7 * (count - 1)
                }
            }
            DAY_OF_YEAR => old_day(year, 0, 1) + value(way, 1) - 1,
            WEEK_OF_YEAR => weeks.first(old_day(year, 0, 1)) + 7 * (value(way, 1) - 1) + in_week,
            _ => old_day(year, month, value(DATE, 1)),
        })
    }

    /// The day some months later, or an earlier one if the month is shorter.
    pub fn month_later(&self, months: i64) -> i64 {
        let Date { year, month, day } = self.time().date;
        let first = old_day(year.into(), i64::from(month) - 1 + months, 1);
        first + i64::from(day.min(self.last_of_month(from_old_day(first)))) - 1
    }

    fn last_of_month(&self, date: Date) -> u8 {
        let first = old_day(date.year.into(), i64::from(date.month) - 1, 1);
        match old_day(date.year.into(), date.month.into(), 1) - first {
            days @ 28..=31 => days as u8,
            _ => days_of_month(date.year, date.month),
        }
    }
}
