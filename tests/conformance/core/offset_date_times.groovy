// java.time.OffsetDateTime.
import java.time.*
import java.time.temporal.ChronoUnit

def failure = { action ->
    try { "${action()}" } catch (e) { "${e.class.name}: $e.message" }
}

def two = ZoneOffset.ofHours(2)
def value = OffsetDateTime.of(2024, 7, 1, 10, 20, 30, 0, two)
println([value, value.offset, value.toInstant(), value.toEpochSecond(), value.toLocalDateTime(), value.toZonedDateTime(), value.hashCode(), value.class])
println([value.dateString, value.timeString, value.dateTimeString, value.dayOfWeek, value.dayOfYear])
println([OffsetDateTime.MIN, OffsetDateTime.MAX, OffsetDateTime.of(LocalDate.EPOCH, LocalTime.NOON, two), OffsetDateTime.of(LocalDateTime.of(2024, 1, 1, 0, 0), two)])
println([value + 1, value - 1, value + Duration.ofHours(20), value + Period.ofMonths(8), value.plusWeeks(1), value.minusYears(1), value.next()])
println([value.withHour(0), value.withDayOfMonth(31), value.with(LocalDate.EPOCH), value.with(two), value.with(Instant.EPOCH), value.truncatedTo(ChronoUnit.HOURS), value.clearTime()])
println([value.withOffsetSameInstant(ZoneOffset.ofHours(-7)), value.withOffsetSameLocal(ZoneOffset.UTC)])
println([value.atZoneSameInstant(ZoneId.of('America/New_York')), value.atZoneSimilarLocal(ZoneId.of('America/New_York'))])
def same = value.withOffsetSameInstant(ZoneOffset.UTC)
println([value == same, value.isEqual(same), value <=> same, value.compareTo(value.plusYears(3)), value.isBefore(same), value.until(same, ChronoUnit.DAYS)])
println([value >> value.plusDays(1), ChronoUnit.DAYS.between(value, OffsetDateTime.parse('2024-07-03T00:00Z'))])
println([LocalDateTime.of(2024, 1, 1, 0, 0).atOffset(two), LocalDateTime.of(2024, 1, 1, 0, 0) << two, two << LocalDateTime.of(2024, 1, 1, 0, 0), Instant.EPOCH.atOffset(two)])
println([LocalDateTime.of(2024, 1, 1, 0, 0).toInstant(two), LocalDateTime.of(2024, 1, 1, 0, 0).toEpochSecond(two), LocalDate.EPOCH.toEpochSecond(LocalTime.NOON, two), LocalTime.NOON.toEpochSecond(LocalDate.EPOCH, two)])
println([LocalDateTime.ofEpochSecond(0, 5, two), OffsetDateTime.ofInstant(Instant.EPOCH, ZoneId.of('Asia/Tokyo')), value.toDate().time, new Date(0).toOffsetDateTime()])
println([{ OffsetDateTime.MAX.plusDays(1) }, { value.withMonth(13) }, { value >> Instant.EPOCH }].collect(failure).join('\n'))
