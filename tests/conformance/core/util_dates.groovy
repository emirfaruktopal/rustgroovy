// java.util.Date with the methods that Groovy adds.
def show = { it instanceof Date ? "$it.time $it" : it.inspect() }
def attempt = { try { show(it()) } catch (e) { "${e.class.name}: $e.message" } }

def d = new Date(1700000000123L)
println d
println d.class
println "${[d]} ${[a: d]} ${d.inspect()}"
println([d.year, d.month, d.date, d.day, d.hours, d.minutes, d.seconds, d.timezoneOffset, d.hashCode()])
println([d.dateString, d.timeString, d.dateTimeString, d.toGMTString()].inspect())
println show(new Date(124, 0, 31))
println show(new Date(124, 1, 31, 25, 61))
println show(new Date(124, 1, 31, 25, 61, 61))
println Date.UTC(124, 0, 2, 3, 4, 5)
println new Date().time >= d.time

// Counting in days.
println show(d + 30)
println show(d - 365)
println show(d.next()) + show(d.previous())
println((d + 100) - d)
println new Date(0) - new Date(86400000L * 40)
def x = new Date(0)
x++
println show(x)
println show(--x)
println attempt { d + 1.5 }
println attempt { d + 1L }
println attempt { d - 'x' }
println attempt { -d }

// Comparing.
println new Date(5) == new Date(5)
println new Date(5).is(new Date(5))
println new Date(0) == 0
println new Date(0) < new Date(5)
println(new Date(0) <=> null)
println([d.before(x), d.after(x), d.compareTo(x), d.equals(d.clone())])
println attempt { new Date(0) < 5 }
def list = [new Date(5), new Date(3), new Date(5)]
println list.sort()*.time + list.max().time + (list as Set).size() + list.unique()*.time
println([(new Date(5)): 'found'][new Date(5)])
switch (new Date(5)) {
    case new Date(4): println 'four'; break
    case new Date(5): println 'five'
}

// Ranges.
println((new Date(0)..new Date(86400000L * 3))*.date)
println((new Date(0)..new Date(86400000L * 3)).step(2)*.time)
def seen = []
new Date(0).upto(new Date(86400000L * 2)) { seen << it.date }
new Date(0).downto(new Date(-86400000L)) { seen << it.date }
println seen
println attempt { new Date(5000).upto(new Date(0)) { } }
println attempt { new Date(0).downto(new Date(5000)) { } }

// Changing.
x = new Date(1700000000123L)
def y = x.clone()
println y.clearTime().is(y)
println show(x) + show(y)
x.month = 14
println show(x)
x.date = -5
x.hours = 30
x.minutes = 61
x.seconds = -1
x.year = 124
println show(x)
x.time = 5
println x.time
x.setTime(6)
println x.time
println attempt { x.day = 5 }
println attempt { x.foo = 5 }
println attempt { x.foo }
println attempt { x.foo() }
println show(new Date(0).copyWith(year: 2024, month: 1, date: 31, hourOfDay: 25, minute: 61, second: 61))
println show(new Date(0).copyWith(dayOfMonth: 5, unknown: 1))
x.set(year: 2020, hourOfDay: 3)
println show(x)

// Other types.
println([d.toLocalDate(), d.toLocalTime(), d.toLocalDateTime(), d.toMonth(), d.toDayOfWeek()])
println show(java.time.LocalDate.of(2024, 2, 29).toDate())
println show(java.time.LocalDateTime.of(2024, 1, 2, 3, 4, 5, 6789012).toDate())
println java.time.LocalTime.of(3, 4).toDate().format('HH:mm:ss.SSS')
println attempt { new Date(0) as Long }
println attempt { 5L as Date }
println attempt { 'x' as Date }
Date typed = new Date(7)
println typed.time
println d instanceof Comparable
println d instanceof Serializable

// Before 1582 the calendar is the Julian one.
println show(new Date(-12219292800000L)) + show(new Date(-12219292800001L))
println show(new Date(-12219292800000L) - 1)
println show(new Date(-62135769600001L))
println new Date(-62135769600001L).year
