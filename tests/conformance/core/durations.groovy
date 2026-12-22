// Lengths of time, exact and by the calendar.
import java.time.Duration
import java.time.Period
import java.time.temporal.ChronoUnit

def lap = Duration.ofMinutes(61) + 5
println lap
println lap.getClass().name
println([lap.toHours(), lap.toMinutesPart(), lap.toSecondsPart(), lap.seconds])
println lap * 24
println lap / 2
println(-lap)
println Duration.ofMillis(-1500)
println Duration.ofSeconds(1, -1)
println Duration.ofDays(2).minusHours(1).truncatedTo(ChronoUnit.HOURS)
println Duration.parse('PT1H30M') == Duration.ofMinutes(90)
println Duration.parse('-P1DT-0.5S')
println([Duration.ofSeconds(90), Duration.ZERO, Duration.ofHours(1)].sort())
println([Duration.ofSeconds(90), Duration.ofSeconds(30)].sum())
println Duration.ofHours(5).dividedBy(Duration.ofMinutes(45))
println lap[ChronoUnit.SECONDS]
println Duration.ZERO ? 'true' : 'false'
println([Duration.ZERO.zero, lap.negative, (-lap).negative])

def term = Period.of(1, 14, 3)
println term
println term.normalized()
println term.toTotalMonths()
println term * -2
println term + Period.parse('P2W')
println([term.years, term.months, term.days])
println Period.ZERO
