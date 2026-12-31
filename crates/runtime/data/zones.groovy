// Writes zones.txt: the time zones that Java knows, with their offsets.
//
//     JAVA_OPTS="-Duser.language=en -Duser.country=US" groovy zones.groovy > zones.txt
//
// Zones with the same offsets share an entry. Its first line has three parts
// with a `|` between them:
//
// - The offsets in seconds, with a `*` for daylight saving time. They are called
//   `A`, `B` and so on.
// - The name of the first offset, and the changes: the name of the new offset
//   and the seconds since the last change (at first since 1970) in base 36.
// - The changes of each year after that: the month, the first day it can be, the
//   day of the week (0 for any), the time in seconds, what the time refers to
//   (`WALL`, `STANDARD` or `UTC`), the standard offset, and the new offset.
//
// The other lines are the zones: a space, the name, and the short names of the
// time zone without and with daylight saving time. Those with a `~` instead of the
// space are only known to `TimeZone`. A number after the names is the only offset for
// which date formats write the second one, where that is not the same as daylight saving
// time.
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.zone.ZoneRulesProvider

def nameOf = { rules, long second ->
    def at = Instant.ofEpochSecond(second)
    "${rules.getOffset(at).totalSeconds}${rules.isDaylightSavings(at) ? '*' : ''}".toString()
}

// The standard offset can change while the offset stays the same. Java does not list
// these changes, so the time between two others is searched in steps of ten days.
def silentChanges = { rules, long start, long end ->
    def found = []
    while (start < end) {
        def name = nameOf(rules, start)
        def next = Math.min(start + 864_000, end)
        if (nameOf(rules, next) != name) {
            def same = start
            while (next - same > 1) {
                def middle = same + (next - same).intdiv(2)
                if (nameOf(rules, middle) == name) same = middle else next = middle
            }
            found << next
        }
        start = next
    }
    found
}

def nameLetter = DateTimeFormatter.ofPattern('z', Locale.US)
def offsetWithSecondName = { id, rules, names, seconds ->
    def times = seconds.collect { Instant.ofEpochSecond(it) }
    def hasSecond = times.collect { nameLetter.format(it.atZone(ZoneId.of(id))) == names[1] }
    if (names[0] == names[1] || hasSecond == times.collect { rules.isDaylightSavings(it) }) return ''
    def (second, first) = [times, hasSecond].transpose().split { it[1] }*.collect { rules.getOffset(it[0]).totalSeconds }
    assert second.toSet().size() == 1 && !(second[0] in first)
    " ${second[0]}"
}

println "# tz database ${ZoneRulesProvider.getVersions('UTC').lastKey()}, from Java ${System.getProperty('java.version')}"
def known = ZoneId.availableZoneIds
def all = known.sort() + ((TimeZone.availableIDs as List) - known).sort()
all.groupBy { ZoneId.of(it, ZoneId.SHORT_IDS).rules }.each { rules, ids ->
    def seconds = rules.transitions*.toEpochSecond()
    def limits = [-10_000_000_000L] + seconds + [rules.transitionRules ? seconds.last() + 1 : 10_000_000_000L]
    def changes = (seconds + (1..<limits.size()).collectMany { silentChanges(rules, limits[it - 1], limits[it] - 1) }).sort()
    def first = nameOf(rules, limits[0])
    def names = changes.collect { nameOf(rules, it) }
    def offsets = ([first] + names).unique()
    assert offsets.size() <= 26
    def letter = { ((char) ('A' as char) + offsets.indexOf(it)) as char }
    def last = 0L
    def text = [changes, names].transpose().collect { second, name ->
        def gap = second - last
        last = second
        "${letter(name)}${Long.toString(gap, 36)}"
    }
    def yearly = rules.transitionRules.collect {
        assert it.dayOfMonthIndicator > 0 && !it.midnightEndOfDay
        [it.month.value, it.dayOfMonthIndicator, it.dayOfWeek?.value ?: 0, it.localTime.toSecondOfDay(),
         it.timeDefinition, it.standardOffset.totalSeconds, it.offsetAfter.totalSeconds].join(' ')
    }
    println "${offsets.join(' ')}|${letter(first)}${text.join('')}|${yearly.join(',')}"
    ids.each {
        def zone = TimeZone.getTimeZone(it)
        def shortNames = [false, true].collect { zone.getDisplayName(it, TimeZone.SHORT, Locale.US) }
        def offset = it in known ? offsetWithSecondName(it, rules, shortNames, limits[0..0] + changes) : ''
        println "${it in known ? ' ' : '~'}$it ${shortNames.join(' ')}$offset"
    }
}
