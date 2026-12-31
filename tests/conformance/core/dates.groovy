// Calendar arithmetic with the classes of java.time.
import java.time.*
import java.time.temporal.ChronoUnit

def leap = LocalDate.of(2024, 2, 29)
println leap
println leap.getClass().name
println([leap.year, leap.month, leap.monthValue, leap.dayOfMonth, leap.dayOfWeek, leap.dayOfYear])
println leap + 1
println leap - 60
println leap.plusYears(1)
println leap.plusMonths(12).minusWeeks(2)
println leap.withDayOfMonth(1).with(DayOfWeek.MONDAY)
println leap - LocalDate.of(2023, 12, 31)
println leap >> LocalDate.of(2025, 4, 1)
println ChronoUnit.WEEKS.between(leap, LocalDate.of(2024, 12, 25))
println([leap.leapYear, leap.lengthOfMonth(), leap.toEpochDay()])
println leap < LocalDate.of(2024, 3, 1)
println leap == LocalDate.parse('2024-02-29')
println leap.dayOfWeek.weekend

println((leap..leap + 3).collect { it.dayOfWeek.name()[0..2] })
leap.upto(leap + 2) { print "$it " }
println()
def day = LocalDate.of(2023, 12, 31)
day++
println day
println([LocalDate.of(2024, 5, 1), LocalDate.EPOCH, day].sort())
println([(leap): 'leap'][LocalDate.of(2024, 2, 29)])

def time = LocalTime.of(23, 59, 30)
println time + 45
println time.minusMinutes(90)
println LocalTime.of(1, 2, 3, 4000)
println LocalTime.NOON.truncatedTo(ChronoUnit.DAYS)

def start = leap << LocalTime.of(22, 15)
println start
println start + Duration.ofHours(3)
println start + Period.ofMonths(1)
println start.toLocalTime().hour
println start.dateTimeString
println start >> start.plusDays(1).plusSeconds(1)
println LocalDateTime.of(2024, 1, 1, 0, 0).plus(300, ChronoUnit.HALF_DAYS)

println Month.JANUARY - 1
println Month.of(2).maxLength()
println DayOfWeek.values().findAll { it.weekend }
println((Month.MARCH..Month.MAY).toList())
for (unit in [ChronoUnit.HOURS, ChronoUnit.MONTHS]) println "$unit ${unit.duration}"
println LocalDate.MIN
println LocalDate.MAX
println leap.MIN
println([leap, time, start, Duration.ofMillis(-1), Period.of(1, 2, 3)]*.hashCode())
