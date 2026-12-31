// java.util.TimeZone and dates in other time zones.
def berlin = TimeZone.getTimeZone('Europe/Berlin')
println berlin.class
println([berlin.ID, berlin.rawOffset, berlin.DSTSavings, berlin.useDaylightTime(), berlin.observesDaylightTime()])
println([berlin.inDaylightTime(new Date(0)), berlin.inDaylightTime(new Date(1720000000000L))])
println([berlin.getOffset(0), berlin.getOffset(1720000000000L), berlin.getOffset(-1700000000000L)])
println([berlin.getDisplayName(false, TimeZone.SHORT), berlin.getDisplayName(true, TimeZone.SHORT), TimeZone.LONG])
println berlin == TimeZone.getTimeZone('Europe/Berlin')
println berlin == TimeZone.getTimeZone('Europe/Paris')
println berlin.is(TimeZone.getTimeZone('Europe/Berlin'))
println(['GMT+3', 'GMT-11:30', 'GMT+0530', 'GMT+24', 'nope', 'EST', 'PST', 'Asia/Kolkata', 'Etc/GMT+5'].collect {
    def zone = TimeZone.getTimeZone(it)
    "$it $zone.ID $zone.rawOffset ${zone.getDisplayName(false, 0)}"
}.join('\n'))

def dates = [0L, 1711846799000L, 1711846800000L, 1729990799000L, 1729990800000L, -3000000000000L].collect { new Date(it) }
def pattern = 'yyyy-MM-dd HH:mm:ss z Z X XX XXX'
for (id in ['UTC', 'Europe/Berlin', 'America/New_York', 'Asia/Kolkata', 'Europe/Istanbul', 'Australia/Lord_Howe', 'Europe/Dublin', 'America/Vancouver']) {
    println id
    dates.each { println '  ' + it.format(pattern, TimeZone.getTimeZone(id)) }
}

def before = TimeZone.default
TimeZone.default = berlin
println TimeZone.getDefault().ID
println new Date(0)
println new Date(0).timezoneOffset
println new Date(124, 6, 1).time
// The clock goes forward on 2024-03-31 at 2:00 and back on 2024-10-27 at 3:00.
println new Date(124, 2, 31, 2, 30)
println new Date(124, 9, 27, 2, 30)
println new Date(124, 2, 30, 2, 30) + 1
println new Date(124, 9, 26, 2, 30) + 1
println((new Date(124, 3, 1) - new Date(124, 2, 30)) + ' ' + (new Date(124, 2, 30)..new Date(124, 3, 1))*.time)
def date = new Date(1711846800000L)
date.clearTime()
println date
println new Date(1720000000000L).toLocalDateTime()
println java.time.LocalDate.of(2024, 7, 1).toDate().time
TimeZone.setDefault(before)
println TimeZone.default == before
println new Date(0)
