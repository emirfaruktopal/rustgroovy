// java.time.ZonedDateTime. The clock in Berlin goes forward on 2024-03-31 at 2:00
// and back on 2024-10-27 at 3:00.
import java.time.*
import java.time.temporal.ChronoUnit
import static java.time.temporal.ChronoUnit.*

def failure = { action ->
    try { "${action()}" } catch (e) { "${e.class.name}: $e.message" }
}

def berlin = ZoneId.of('Europe/Berlin')
def at = { month, day, hour, minute = 0 -> ZonedDateTime.of(2024, month, day, hour, minute, 0, 0, berlin) }
def value = ZonedDateTime.of(LocalDateTime.of(2024, 7, 1, 10, 20, 30, 5), berlin)
println([value, value.zone, value.offset, value.toLocalDate(), value.toLocalTime(), value.toLocalDateTime(), value.toOffsetDateTime()])
println([value.year, value.month, value.monthValue, value.dayOfMonth, value.dayOfWeek, value.dayOfYear, value.hour, value.minute, value.second, value.nano])
println([value.toInstant(), value.toEpochSecond(), value.hashCode(), value.class, ZonedDateTime.of(LocalDate.EPOCH, LocalTime.NOON, ZoneOffset.UTC)])
println([value.dateString, value.timeString, value.dateTimeString])

println([at(3, 31, 2, 30), at(10, 27, 2, 30), at(10, 27, 2, 30).withLaterOffsetAtOverlap(), at(10, 27, 2, 30).withLaterOffsetAtOverlap().withEarlierOffsetAtOverlap()])
for (start in [at(3, 30, 2, 30), at(10, 26, 2, 30), at(10, 27, 2, 30)]) {
    println ChronoUnit.values().findAll { !(it in [ERAS, FOREVER]) }.collect { start.plus(1, it) }.join('\n')
    println([start + 1, start + Duration.ofDays(1), start + Period.ofDays(1), start.plusHours(24), start.plusDays(1), start.minusMonths(1), start.next(), start.previous()])
}
println([at(3, 31, 1).withHour(2), at(3, 31, 5).with(LocalTime.of(2, 15)), at(10, 27, 2).withLaterOffsetAtOverlap().withMinute(5), at(3, 1, 2, 30).with(LocalDate.of(2024, 3, 31))])
println([at(10, 27, 2).with(ZoneOffset.ofHours(1)), at(10, 27, 2).with(ZoneOffset.ofHours(5)), at(1, 1, 1).with(Instant.EPOCH), at(1, 1, 1).with(DayOfWeek.FRIDAY)])
println([at(10, 27, 2, 30).withLaterOffsetAtOverlap().truncatedTo(HOURS), value.truncatedTo(DAYS), value.clearTime()])

println([value.withZoneSameInstant(ZoneId.of('Asia/Kolkata')), value.withZoneSameLocal(ZoneId.of('Asia/Kolkata')), value.withFixedOffsetZone()])
def other = ZonedDateTime.of(2024, 12, 1, 0, 0, 0, 0, ZoneId.of('America/New_York'))
println ChronoUnit.values().findAll { !(it in [NANOS, FOREVER]) }.collect { "$it ${value.until(other, it)} ${other.until(value, it)}" }.join('\n')
println([value >> other, Duration.between(other, value), DAYS.between(at(3, 30, 12), at(3, 31, 12)), HOURS.between(at(3, 30, 12), at(3, 31, 12))])

def same = value.withZoneSameInstant(ZoneOffset.UTC)
println([value == same, value.isEqual(same), value <=> same, value.compareTo(same), same.toInstant() == value.toInstant()])
println([value.isBefore(other), value.isAfter(other), value < other, [other, value].min() == value])
println value == ZonedDateTime.parse('2024-07-01T10:20:30.000000005+02:00[Europe/Berlin]')

println([LocalDateTime.of(2024, 3, 31, 2, 30).atZone(berlin), LocalDateTime.of(2024, 1, 1, 0, 0) << berlin, berlin << LocalDateTime.of(2024, 1, 1, 0, 0)])
println([LocalDate.of(2024, 7, 1).atStartOfDay(berlin), LocalDate.of(1919, 3, 31).atStartOfDay(ZoneId.of('America/Toronto')), Instant.EPOCH.atZone(berlin)])
println([ZonedDateTime.ofInstant(Instant.EPOCH, berlin), ZonedDateTime.ofLocal(LocalDateTime.of(2024, 10, 27, 2, 0), berlin, ZoneOffset.ofHours(1))])
println([LocalDateTime.ofInstant(Instant.EPOCH, berlin), LocalDate.ofInstant(Instant.EPOCH, berlin), LocalTime.ofInstant(Instant.EPOCH, berlin)])
println([{ ZonedDateTime.ofStrict(LocalDateTime.of(2024, 7, 1, 0, 0), ZoneOffset.UTC, berlin) },
    { ZonedDateTime.ofStrict(LocalDateTime.of(2024, 3, 31, 2, 30), ZoneOffset.ofHours(1), berlin) },
    { ZonedDateTime.of(2024, 2, 30, 0, 0, 0, 0, berlin) }, { value.plusYears(1_000_000_000) }, { value.plus(1, FOREVER) },
    { value.until(LocalDate.EPOCH, DAYS) }, { value >> Instant.EPOCH }].collect(failure).join('\n'))

println([value.toDate().time, new Date(0).toInstant().atZone(berlin), new Date(0).toZonedDateTime().toInstant()])
at(10, 27, 0, 30).upto(at(10, 27, 3), HOURS) { println it }
println ZonedDateTime.now(berlin).zone
println LocalDateTime.now(ZoneOffset.ofHours(9)).isAfter(LocalDateTime.now(ZoneOffset.UTC))
println([LocalDate.now(berlin), LocalTime.now(berlin), OffsetDateTime.now(berlin)]*.class)

@groovy.transform.Immutable class Event { ZonedDateTime start; Instant created; ZoneOffset offset; OffsetDateTime end }
println new Event(value, Instant.EPOCH, ZoneOffset.UTC, value.toOffsetDateTime())
