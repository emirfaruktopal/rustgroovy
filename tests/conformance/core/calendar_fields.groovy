// Setting fields of a java.util.Calendar, where the ones that were set last count.
import static java.util.Calendar.*

def show = { it.format('yyyy-MM-dd HH:mm:ss.SSS EEE') }
def make = { new GregorianCalendar(2024, JANUARY, 31, 10, 20, 30) }

def c = make()
c.set(MONTH, FEBRUARY)
println show(c)
c = make()
c.set(YEAR, 2023)
c.set(DATE, 5)
c[HOUR_OF_DAY] = 25
println show(c)
c = make()
c.set(2023, 14, 1)
println show(c)
c.set(2023, 1, 29, 1, 2)
println show(c)
c.set(2023, 1, 29, 1, 2, 63)
println show(c)

// Which day counts.
c = make()
c.set(DAY_OF_WEEK, MONDAY)
println show(c)
c = make()
c.set(DAY_OF_YEAR, 60)
println show(c)
c = make()
c.set(DAY_OF_YEAR, 60)
c.set(DATE, 3)
println show(c)
c = make()
c.set(WEEK_OF_YEAR, 10)
c.set(DAY_OF_WEEK, FRIDAY)
println show(c)
c = make()
c.set(WEEK_OF_MONTH, 2)
println show(c)
[1, 2, 5, -1, -2].each {
    c = make()
    c.set(DAY_OF_WEEK, TUESDAY)
    c.set(DAY_OF_WEEK_IN_MONTH, it)
    println "$it ${show(c)}"
}

// Which hour counts.
c = make()
c.set(HOUR, 3)
println show(c)
c.set(AM_PM, PM)
println show(c)
c.set(HOUR_OF_DAY, 4)
println show(c)

// Reading in between.
c = make()
c.set(MONTH, FEBRUARY)
println c.get(MONTH)
c.set(DATE, 1)
println show(c)

// Clearing.
c = make()
println((0..14).collect { c.isSet(it) })
c.clear(MINUTE)
println([c.isSet(MINUTE), show(c), c.isSet(MINUTE)])
c.clearTime()
println show(c)
c.clear()
println([show(c), c.isSet(YEAR)])
c.set(YEAR, 2000)
println show(c)

// Weeks.
c = new GregorianCalendar(2021, JANUARY, 3)
println([c.firstDayOfWeek, c.minimalDaysInFirstWeek, c[WEEK_OF_YEAR], c.weekYear])
c.firstDayOfWeek = MONDAY
c.minimalDaysInFirstWeek = 4
println([c.firstDayOfWeek, c.minimalDaysInFirstWeek, c[WEEK_OF_YEAR], c.weekYear, c[WEEK_OF_MONTH]])
println c.getActualMaximum(WEEK_OF_YEAR)

// Another time and another zone.
c = make()
c.time = new Date(0)
println show(c)
c.timeZone = TimeZone.getTimeZone('Asia/Tokyo')
println([show(c), c[HOUR_OF_DAY]])
c.set(HOUR_OF_DAY, 0)
println([show(c), c.timeInMillis])
c.timeInMillis = 5
println show(c)
def berlin = Calendar.getInstance(TimeZone.getTimeZone('Europe/Berlin'))
berlin.clear()
berlin.set(2024, MARCH, 31, 2, 30)
println berlin.format('HH:mm Z')
berlin.set(2024, OCTOBER, 27, 2, 30)
println berlin.format('HH:mm Z')

// Several fields at once.
c = make()
c.set(year: 2020, month: FEBRUARY, date: 29)
println show(c)
println([show(c.updated(hourOfDay: 1)), show(c.copyWith(minute: 2, second: 3)), show(c)])

// Fields of a date.
def date = new Date(1700000000123L)
println([date[YEAR], date[MONTH], date[[DATE, HOUR_OF_DAY]]])
date[YEAR] = 2000
println date
date.set(month: JANUARY, dayOfMonth: 5)
println date
println([date.updated(year: 1999), date.copyWith(hourOfDay: 0), date])
c.timeZone = TimeZone.getTimeZone('Europe/Berlin')
println([c.toLocalTime(), c.toLocalDateTime(), c.toZonedDateTime(), c.toInstant(), c.toMonth(), c.toDayOfWeek()])
