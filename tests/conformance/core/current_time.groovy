// The clock of the system, with only what is the same in every run.
import java.time.*
import static java.time.LocalDate.now as today

def before = LocalDateTime.now()
def date = LocalDate.now()
def after = LocalDateTime.now()

println([date, LocalTime.now(), after]*.class)
println before <= after
println date in [before.toLocalDate(), after.toLocalDate()]
println Duration.between(before, after) < Duration.ofMinutes(1)
println today() >= date
println date.plusDays(1) > date
println date.year >= 2026
println LocalTime.now().hour in 0..23

def method = 'now'
println LocalDate."$method"().class.simpleName
println([1, 2].collect { LocalDate.now() }.every { it >= date })
