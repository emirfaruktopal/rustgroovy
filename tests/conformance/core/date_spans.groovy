import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.Period
import java.time.temporal.ChronoUnit

def january = LocalDate.of(2024, 1, 31)
def march = LocalDate.of(2024, 3, 1)

println Period.between(january, march)
println Period.between(march, january)
// Going back counts the days that February does not have.
println Period.between(january, LocalDate.of(2023, 2, 28))
println Period.between(LocalDate.of(2024, 2, 29), LocalDate.of(2021, 12, 30))
println LocalDate.of(-1, 12, 31).until(LocalDate.of(1, 1, 1))

def early = january.atTime(10, 0)
def late = march.atTime(9, 0)
[ChronoUnit.DAYS, ChronoUnit.WEEKS, ChronoUnit.MONTHS].each { unit ->
    println "$unit ${unit.between(january, march)} ${unit.between(early, late)} ${unit.between(late, early)}"
}
def ancient = LocalDateTime.of(0, 12, 31, 10, 0)
def next = LocalDateTime.of(1, 1, 1, 9, 0)
println "${ancient.until(next, ChronoUnit.ERAS)} ${ancient.until(next.plusHours(1), ChronoUnit.ERAS)}"
[ChronoUnit.YEARS, ChronoUnit.DECADES, ChronoUnit.CENTURIES, ChronoUnit.MILLENNIA].each { unit ->
    println "$unit ${early.until(ancient, unit)}"
}
println LocalTime.of(23, 0).until(LocalTime.of(1, 30), ChronoUnit.HOURS)

println LocalTime.MIDNIGHT.minus(Long.MIN_VALUE, ChronoUnit.NANOS)
println early.minus(Long.MIN_VALUE, ChronoUnit.MILLIS)
println early.minus(Long.MAX_VALUE, ChronoUnit.NANOS)

def attempt = { action ->
    try {
        println action()
    } catch (Exception e) {
        println "${e.class.name}: ${e.message}"
    }
}
attempt { january.minus(Long.MIN_VALUE, ChronoUnit.MONTHS) }
attempt { january.minusDays(Long.MIN_VALUE) }
attempt { ChronoUnit.NANOS.between(ancient, early) }
attempt { ChronoUnit.HOURS.between(january, march) }
attempt { ChronoUnit.DAYS.between(LocalTime.MIDNIGHT, LocalTime.NOON) }
attempt { ChronoUnit.FOREVER.between(early, late) }
attempt { ChronoUnit.HOURS.between(early, march) }
