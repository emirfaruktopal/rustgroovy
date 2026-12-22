// Text turns into a constant wherever an enum is expected.
import groovy.transform.Immutable
import java.time.LocalDate
import java.time.Month

enum Level { LOW, HIGH }

class Alarm {
    Level level
    Month month
    void setMonth(Month month) { this.month = month.plus(1) }
}

@Immutable
class Entry {
    LocalDate day
    Level level
}

Level level = 'LOW'
println level
println level.getClass().name
println 'HIGH' as Level
println((Level) "${'HI'}GH")
def alarm = new Alarm(level: 'HIGH', month: 'DECEMBER')
println "$alarm.level $alarm.month"
alarm.level = 'LOW'
println alarm.level
println new Entry(LocalDate.of(2024, 1, 2), Level.HIGH)
println Level.values().findAll { it > Level.LOW }.getClass().name

for (value in ['low', ['LOW'], 1]) {
    try {
        level = value
    } catch (e) {
        println "${e.getClass().simpleName}: $e.message"
    }
}
