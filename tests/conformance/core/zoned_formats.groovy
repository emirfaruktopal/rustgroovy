// Time zones and offsets in java.time.format.DateTimeFormatter.
import java.time.*
import java.time.format.DateTimeFormatter

def failure = { action ->
    try { "${action()}" } catch (e) { "${e.class.name}: $e.message" }
}

def summer = ZonedDateTime.of(2024, 7, 1, 10, 20, 30, 500_000_000, ZoneId.of('Europe/Berlin'))
def values = [summer, summer.withZoneSameInstant(ZoneOffset.UTC), summer.withZoneSameInstant(ZoneId.of('UTC')),
    summer.toOffsetDateTime(), summer.toOffsetDateTime().withOffsetSameInstant(ZoneOffset.of('-01:30:15')), summer.toInstant(), summer.toLocalDateTime()]
def patterns = ['VV', 'z', 'O', 'OOOO', 'x', 'xx', 'xxx', 'xxxx', 'xxxxx', 'X', 'XX', 'XXX', 'XXXX', 'XXXXX', 'Z', 'ZZZZ', 'ZZZZZ', 'yyyy', 'HH:mm[ xxx][ VV]']
for (value in values) {
    println value
    patterns.each { pattern -> println "  $pattern ${failure { value instanceof Instant ? DateTimeFormatter.ofPattern(pattern).format(value) : value.format(pattern) }}" }
}
def constants = [DateTimeFormatter.ISO_DATE, DateTimeFormatter.ISO_TIME, DateTimeFormatter.ISO_DATE_TIME, DateTimeFormatter.BASIC_ISO_DATE,
    DateTimeFormatter.ISO_OFFSET_DATE, DateTimeFormatter.ISO_OFFSET_TIME, DateTimeFormatter.ISO_OFFSET_DATE_TIME,
    DateTimeFormatter.ISO_ZONED_DATE_TIME, DateTimeFormatter.ISO_INSTANT]
def tokyo = ZoneId.of('Asia/Tokyo')
constants.each { formatter ->
    println values.collect { value -> failure { formatter.format(value) } }.join('\n')
    println values.collect { value -> failure { formatter.withZone(tokyo).format(value) } }.join('\n')
}
println([DateTimeFormatter.ISO_DATE.zone, DateTimeFormatter.ISO_DATE.withZone(tokyo).zone])
println(['V', 'xxxxxx', 'ZZZZZZ', 'OO', 'zzzzz'].collect { pattern -> failure { DateTimeFormatter.ofPattern(pattern) } }.join('\n'))

// The names of zones that changed their rules.
for (id in ['America/New_York', 'America/Vancouver', 'Europe/Dublin', 'Europe/Istanbul', 'Asia/Kolkata', 'America/Inuvik']) {
    println id + ' ' + [0L, 75000000L, 1705000000L, 1720000000L, 1800000000L].collect { Instant.ofEpochSecond(it).atZone(ZoneId.of(id)).format('z xxx') }
}

def texts = ['2024-07-01T10:20+02:00[Europe/Berlin]', '2024-07-01T10:20+05:00[Europe/Berlin]', '2024-03-31T02:30+01:00[Europe/Berlin]',
    '2024-07-01T10:20Z', '2024-07-01T10:20z', '2024-07-01T10:20+02', '2024-07-01T10:20-03:30:15', '2024-07-01T10:20Z[UTC]', '2024-07-01T10:20+01:00[UTC+01:00]',
    '2024-07-01T10:20', '2024-07-01T10:20+0200', '2024-07-01T10:20+19:00', '2024-07-01T10:20+24:00', '2024-07-01T10:20Z[Nowhere]', '2024-07-01T10:20[UTC]']
texts.each { text ->
    println text
    println([{ ZonedDateTime.parse(text) }, { OffsetDateTime.parse(text) }, { LocalDateTime.parse(text, DateTimeFormatter.ISO_DATE_TIME) },
        { ZonedDateTime.parse(text, DateTimeFormatter.ISO_DATE_TIME.withZone(tokyo)) }].collect { '  ' + failure(it) }.join('\n'))
}
println([['2024-07-01 10:20 Europe/Berlin', 'VV'], ['2024-07-01 10:20 UTC+03:00', 'VV'], ['2024-07-01 10:20 -02:00', 'VV'], ['2024-07-01 10:20 Europe/Nowhere', 'VV'],
    ['2024-07-01 10:20 +0230', 'Z'], ['2024-07-01 10:20 +02', 'x'], ['2024-07-01 10:20 +0230', 'x'], ['2024-07-01 10:20 Z', 'X'], ['2024-07-01 10:20 Z', 'x'],
    ['2024-07-01 10:20 +02:30', 'xxx'], ['2024-07-01 10:20 +023015', 'xxxx'], ['2024-07-01 10:20 GMT+2', 'O'], ['2024-07-01 10:20 GMT+02:30', 'OOOO'], ['2024-07-01 10:20 GMT', 'O']].collect { text, letters ->
    "$letters ${failure { ZonedDateTime.parse(text, "yyyy-MM-dd HH:mm $letters") }} ${failure { OffsetDateTime.parse(text, "yyyy-MM-dd HH:mm $letters") }}"
}.join('\n'))
println LocalDate.parse('2024-07-01+02:00', DateTimeFormatter.ISO_DATE)
println LocalTime.parse('10:20Z', DateTimeFormatter.ISO_TIME)
println LocalDateTime.parse('20240701102030Z', 'yyyyMMddHHmmssX')
