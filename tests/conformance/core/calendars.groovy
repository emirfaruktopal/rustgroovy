// java.util.Calendar: reading, comparing and moving.
import static java.util.Calendar.*

def attempt = { try { it() } catch (e) { "${e.class.name}: $e.message" } }
def at = { String zone, long millis ->
    def c = Calendar.getInstance(TimeZone.getTimeZone(zone))
    c.timeInMillis = millis
    c
}
def show = { it.format('yyyy-MM-dd HH:mm:ss.SSS Z') }

def c = at('Europe/Berlin', 1700000000123L)
println c.class
println([c instanceof Calendar, c instanceof Comparable, c.calendarType, c.lenient, c.weekDateSupported])
println show(c)
println((0..16).collect { c.get(it) })
println([c[YEAR], c[Calendar.MONTH], c[DATE], c[DAY_OF_WEEK] == TUESDAY, c.YEAR, c.JUNE])
println c[[YEAR, MONTH, [DAY_OF_MONTH, HOUR_OF_DAY]]]
println([c.time, c.time.time, c.timeInMillis, c.timeZone.ID, c.zoneId, c.zoneOffset])
println Calendar.instance.timeInMillis > c.timeInMillis
println([JANUARY, UNDECIMBER, SUNDAY, SATURDAY, AM, PM, FIELD_COUNT, GregorianCalendar.BC, GregorianCalendar.AD])
println([c.getDisplayName(MONTH, LONG, Locale.US), c.getDisplayName(DAY_OF_WEEK, SHORT, Locale.US), c.getDisplayName(AM_PM, LONG, Locale.US), c.getDisplayName(YEAR, LONG, Locale.US)])

// New calendars.
println show(new GregorianCalendar(2024, FEBRUARY, 29))
println show(new GregorianCalendar(2024, FEBRUARY, 30, 25, 61))
println show(new GregorianCalendar(2023, 14, -3, 1, 2, 3))
println show(new Date(5).toCalendar())
def copy = c.clone()
copy.add(DATE, 1)
println([show(c), show(copy), c == c.clone(), c.is(c.clone())])

// Comparing.
println([c < copy, c <=> copy, c.before(copy), c.after(copy), c.before('x'), c == copy, c.equals(5)])
println([c == at('UTC', 1700000000123L), c <=> at('UTC', 1700000000123L), c <=> null])
println([copy - c, c - copy, c - c])
println([copy, c].sort().collect(show))

// Counting in days.
println([show(c.next()), show(c.previous()), show(c)])
println show(at('Europe/Berlin', 1711756800000L).next())
def seen = []
c.upto(copy) { seen << it[DATE] }
copy.downto(c) { seen << it[DATE] }
println seen
println((c..c.next().next()).collect { it[DATE] })

// Adding.
[(YEAR): 1, (MONTH): 15, (WEEK_OF_YEAR): -46, (DATE): 100, (DAY_OF_WEEK): 3, (AM_PM): 1, (HOUR): 30, (MINUTE): -90, (SECOND): 86400, (MILLISECOND): 900].each { field, count ->
    def moved = c.clone()
    moved.add(field, count)
    println "$field ${show(moved)}"
}
def leap = new GregorianCalendar(2024, FEBRUARY, 29)
leap.add(YEAR, 1)
println show(leap)
def end = new GregorianCalendar(2024, JANUARY, 31)
end.add(MONTH, 1)
println show(end)
def spring = at('Europe/Berlin', 1711756800000L)
spring.add(DATE, 1)
println show(spring)
spring.add(HOUR_OF_DAY, -24)
println show(spring)

// Rolling leaves larger fields as they are.
[(YEAR): 2, (MONTH): 3, (DATE): 20, (DAY_OF_YEAR): 100, (DAY_OF_WEEK): 5, (AM_PM): 1, (HOUR): 5, (HOUR_OF_DAY): 5, (MINUTE): 59, (SECOND): -30].each { field, count ->
    def rolled = c.clone()
    rolled.roll(field, count)
    println "$field ${show(rolled)}"
}
end.roll(DATE, true)
println show(end)

// Limits.
println((0..14).collect { [c.getMinimum(it), c.getMaximum(it), c.getLeastMaximum(it)] })
println((2..14).collect { c.getActualMaximum(it) })
println new GregorianCalendar(2024, FEBRUARY, 1).getActualMaximum(DATE)
println([c.isLeapYear(2000), c.isLeapYear(1900), c.isLeapYear(2024)])

// Before the Gregorian calendar.
def old = at('UTC', -12219292800000L)
println show(old)
println show(old.previous())
def bc = at('UTC', -70000000000000L)
println([bc[ERA], bc[YEAR], bc[MONTH], bc[DATE]])

println attempt { c.get(17) }
println attempt { c.isSet(-1) }
println attempt { c.add(17, 1) }
println attempt { c.roll(-1, 1) }
println attempt { c.nothing }
println attempt { c + 1 }
