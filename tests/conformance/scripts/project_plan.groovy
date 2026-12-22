// Plans tasks on working days and prints a small calendar.
import groovy.transform.Immutable
import java.time.DayOfWeek
import java.time.LocalDate
import java.time.temporal.ChronoUnit

@Immutable
class Task {
    String name
    int days
    List<String> after
}

class Planner {
    static final WEEKEND = [DayOfWeek.SATURDAY, DayOfWeek.SUNDAY]
    final LocalDate start
    final Set<LocalDate> holidays
    private final Map<String, List<LocalDate>> plan = [:]

    Planner(LocalDate start, Collection<LocalDate> holidays = []) {
        this.start = start
        this.holidays = holidays as Set
    }

    boolean isFree(LocalDate day) { day.dayOfWeek in WEEKEND || day in holidays }

    LocalDate workday(LocalDate day) {
        while (isFree(day)) day++
        day
    }

    List<LocalDate> schedule(Task task) {
        def missing = task.after.findAll { !plan.containsKey(it) }
        if (missing) throw new IllegalStateException("$task.name needs ${missing.join(' and ')} first")
        def from = task.after.collect { plan[it][1] + 1 }.max() ?: start
        def first = workday(from)
        def last = first
        (task.days - 1).times { last = workday(last + 1) }
        plan[task.name] = [first, last]
    }

    Map<String, List<LocalDate>> getPlan() { plan.asImmutable() }
}

def planner = new Planner(LocalDate.of(2024, 4, 25), [LocalDate.parse('2024-05-01'), LocalDate.of(2024, 5, 9)])
def tasks = [
    new Task('Design', 4, []),
    new Task('Texts', 2, []),
    new Task('Build', 6, ['Design']),
    new Task(name: 'Launch', days: 1, after: ['Build', 'Texts']),
]
tasks.each { task ->
    def (first, last) = planner.schedule(task)
    def length = ChronoUnit.DAYS.between(first, last) + 1
    println "${task.name.padRight(8)}${first.format('EEE dd MMM')} - ${last.format('EEE dd MMM')}  ($length calendar days)"
}

def end = planner.plan.values()*.last().max()
println "Done on $end, ${end - planner.start} days after the start"

try {
    planner.schedule(new Task('Party', 1, ['Launch', 'Payment', 'Cake']))
} catch (IllegalStateException e) {
    println "Problem: $e.message"
}

def month = LocalDate.of(2024, 5, 1)
println '\n' + month.format('MMMM yyyy').center(20)
println 'Mo Tu We Th Fr Sa Su'
print '   ' * (month.dayOfWeek.value - 1)
(month..month.withDayOfMonth(month.lengthOfMonth())).each { day ->
    def busy = planner.plan.any { name, range -> day in range[0]..range[1] && !planner.isFree(day) }
    print((busy ? "$day.dayOfMonth*" : "$day.dayOfMonth").padLeft(2).padRight(3))
    if (day.dayOfWeek == DayOfWeek.SUNDAY) println()
}
println()
