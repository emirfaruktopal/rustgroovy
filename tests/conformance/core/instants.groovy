// java.time.Instant: a point in time without a time zone.
import java.time.*
import java.time.temporal.ChronoUnit
import groovy.json.JsonOutput

def failure = { action ->
    try { "${action()}" } catch (e) { "${e.class.name}: $e.message" }
}

println([Instant.EPOCH, Instant.MIN, Instant.MAX])
def instant = Instant.ofEpochSecond(1711846799, 123456789)
println([instant, instant.epochSecond, instant.nano, instant.toEpochMilli(), instant.hashCode(), instant.class])
println([Instant.ofEpochMilli(-1), Instant.ofEpochMilli(1500), Instant.ofEpochSecond(5), Instant.ofEpochSecond(5, -1)])

println([instant + 5, instant - 5, instant + Duration.ofMinutes(3), instant.next(), instant.previous()])
println([instant.plusMillis(1), instant.plusNanos(1), instant.minusSeconds(1)])
println ChronoUnit.values().collect { unit -> failure { instant.plus(3, unit) } }.join('\n')
println ChronoUnit.values().collect { unit -> failure { instant.truncatedTo(unit) } }.join('\n')

def later = Instant.ofEpochSecond(1720000000)
println([instant.until(later, ChronoUnit.HOURS), later.until(instant, ChronoUnit.MILLIS), instant.until(later)])
println([Duration.between(instant, later), instant >> later, ChronoUnit.DAYS.between(instant, later)])
println([instant <=> later, later.compareTo(instant), instant.compareTo(instant + Duration.ofNanos(7))])
println([instant < later, instant.isBefore(later), instant.isAfter(later), instant == Instant.ofEpochSecond(1711846799, 123456789)])
println([later, instant].sort() == [instant, later])
println((Instant.EPOCH..Instant.ofEpochSecond(3)).toList())
Instant.EPOCH.upto(Instant.ofEpochSecond(7200), ChronoUnit.HOURS) { print "$it " }
println()

println(['2024-03-31T01:00:00Z', '2024-03-31t01:00:00.5z', '2024-03-31T01:00:00+02:00', '2024-03-31T01:00:00-0130',
    '2024-03-31T24:00:00Z', '2024-03-31T23:59:60Z', '-0044-03-15T12:00:00Z', '+12024-01-01T00:00:00Z'].collect { Instant.parse(it) })
println(['', '2024-03-31', '2024-03-31T01:00Z', '2024-03-31T01:00:00', '2024-02-30T01:00:00Z', '2024-03-31T25:00:00Z',
    '2024-03-31T01:00:00Zx', '2024-03-31T01:00:00+24:00'].collect { text -> failure { Instant.parse(text) } }.join('\n'))
println([{ Instant.MAX + 1 }, { Instant.MIN - 1 }, { Instant.ofEpochSecond(Long.MAX_VALUE) },
    { Instant.EPOCH.plus(Long.MAX_VALUE, ChronoUnit.DAYS) }, { Instant.EPOCH.until(Instant.MAX, ChronoUnit.NANOS) },
    { Instant.EPOCH.until(LocalDate.EPOCH, ChronoUnit.DAYS) }, { Instant.EPOCH >> LocalDate.EPOCH }].collect(failure).join('\n'))

println new Date(1500).toInstant()
println([Date.from(instant).time, instant.toDate().time, failure { Date.from(Instant.MAX) }])
println JsonOutput.toJson([at: instant])
def now = Instant.now()
println Math.abs(new Date().time - now.toEpochMilli()) < 60000
println([(instant): 'found'][Instant.ofEpochSecond(1711846799, 123456789)])
