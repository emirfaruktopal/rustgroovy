// java.time.ZoneId and ZoneOffset.
import java.time.*

def failure = { action ->
    try { def result = action(); "$result ${result.class.simpleName}" } catch (e) { "${e.class.name}: $e.message" }
}

println(['Europe/Berlin', 'Etc/GMT+5', 'UTC', 'GMT', 'UT', 'GMT0', 'UTC+3', 'GMT-03:30', 'UT+01:02:03', 'UTC+00:00', 'Z', '+2', '-0130',
    '+01:02:03', '', 'X', 'x/y', 'europe/berlin', 'Europe/Berlin ', 'EST', 'UTC+19', 'UTC3', '1/2'].collect { id ->
    "'$id' ${failure { ZoneId.of(id) }}"
}.join('\n'))
println(['Z', '+2', '-02', '+0230', '-02:30', '+023015', '+02:30:15', '+18:00', '+18:01', '+19', '+02:60', '2', '+a', '02:30', '+2:30',
    '+02-30', '', 'UTC'].collect { id -> "'$id' ${failure { ZoneOffset.of(id) }}" }.join('\n'))
println([{ ZoneOffset.ofHours(-5) }, { ZoneOffset.ofHoursMinutes(5, 45) }, { ZoneOffset.ofHoursMinutesSeconds(0, -1, -2) },
    { ZoneOffset.ofTotalSeconds(-3601) }, { ZoneOffset.ofHours(19) }, { ZoneOffset.ofHoursMinutes(1, -1) },
    { ZoneOffset.ofHoursMinutes(-1, 1) }, { ZoneOffset.ofHoursMinutesSeconds(0, 1, -1) }, { ZoneOffset.ofHoursMinutes(1, 60) },
    { ZoneOffset.ofTotalSeconds(64801) }, { ZoneId.ofOffset('UTC', ZoneOffset.ofHours(2)) }, { ZoneId.ofOffset('', ZoneOffset.ofHours(2)) },
    { ZoneId.ofOffset('X', ZoneOffset.UTC) }].collect(failure).join('\n'))

def offset = ZoneOffset.of('-03:30')
println([offset.id, offset.totalSeconds, offset.hours, offset.minutes, offset.seconds, offset.hashCode(), offset.normalized()])
println([ZoneOffset.UTC, ZoneOffset.MIN, ZoneOffset.MAX, ZoneOffset.UTC == ZoneOffset.of('+00:00')])
println([ZoneOffset.MAX, ZoneOffset.UTC, offset].sort())
println([offset <=> ZoneOffset.UTC, offset.compareTo(ZoneOffset.UTC), offset < ZoneOffset.UTC])
def berlin = ZoneId.of('Europe/Berlin')
println([berlin == ZoneId.of('Europe/Berlin'), berlin == ZoneId.of('Europe/Paris'), berlin.hashCode(), berlin.id, berlin.normalized()])
println([ZoneId.of('UTC').normalized(), ZoneId.of('GMT+2').normalized(), ZoneId.of('UTC') == ZoneOffset.UTC])
println([berlin.getOffset(Instant.EPOCH), berlin.getOffset(Instant.ofEpochSecond(1720000000)), offset.getOffset(Instant.EPOCH)])
println([berlin instanceof ZoneId, offset instanceof ZoneId, berlin instanceof ZoneOffset, ZoneId.isInstance(offset)])

println([berlin, offset, ZoneOffset.UTC, ZoneId.of('UTC'), ZoneId.of('UTC+3'), ZoneOffset.ofTotalSeconds(-30)].collect {
    [it.toTimeZone().ID, TimeZone.getTimeZone(it).ID]
})
println(['Europe/Berlin', 'GMT+3', 'GMT', 'UTC', 'GMT+23:00'].collect { id ->
    [failure { TimeZone.getTimeZone(id).toZoneId() }, failure { TimeZone.getTimeZone(id).toZoneOffset(Instant.EPOCH) }]
}.join('\n'))
def before = TimeZone.default
TimeZone.default = TimeZone.getTimeZone('Asia/Tokyo')
println([ZoneId.systemDefault(), ZoneOffset.systemDefault()])
println([ZonedDateTime.now().zone, OffsetDateTime.now().offset])
TimeZone.default = before
