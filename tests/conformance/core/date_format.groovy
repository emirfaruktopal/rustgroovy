// Writing and reading dates with patterns.
import java.time.*
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeParseException

def moment = LocalDateTime.of(2024, 3, 5, 15, 7, 9, 45_000_000)
for (pattern in ['dd/MM/yyyy', 'd MMM yy', 'EEEE, MMMM d', 'EEE HH:mm', 'h:mm a', 'hh.mm.ss', 'HHmmssSSS',
                 "yyyy-MM-dd'T'HH:mm", "'day' D 'of' uuuu", "h 'o''clock'", 'kk K']) {
    println moment.format(pattern)
}
println moment.format(DateTimeFormatter.ISO_LOCAL_DATE)
println moment.format(DateTimeFormatter.BASIC_ISO_DATE)
println DateTimeFormatter.ofPattern('yyyy[ HH:mm]').format(moment.toLocalDate())

println LocalDate.parse('2024-12-24')
println LocalDate.parse('24.12.2024', 'dd.MM.yyyy')
println LocalDate.parse('20241224', DateTimeFormatter.BASIC_ISO_DATE)
println LocalDate.parse('Tue, 5 Mar 2024', 'EEE, d MMM yyyy')
println LocalDate.parse('31/02/24', 'dd/MM/yy')
println LocalTime.parse('09:30')
println LocalTime.parse('12:05 AM', 'hh:mm a')
println LocalDateTime.parse('2024-12-24T18:30:15.5')
println LocalDateTime.parse('2024-12-31 24:00', 'yyyy-MM-dd HH:mm')

def attempt = { Closure read ->
    try {
        println read()
    } catch (DateTimeException e) {
        println "${e.getClass().simpleName}: $e.message"
    }
}
attempt { LocalDate.parse('2023-02-29') }
attempt { LocalDate.parse('24-12-2024') }
attempt { LocalDate.parse('2024-12-24 ') }
attempt { LocalDate.parse('Wed, 5 Mar 2024', 'EEE, d MMM yyyy') }
attempt { LocalTime.parse('25:00') }
attempt { LocalDate.parse('2024', 'yyyy') }
attempt { LocalDate.of(2024, 13, 1) }
attempt { LocalDate.of(2024, 4, 31) }
attempt { LocalDate.EPOCH.format('HH:mm') }
attempt { LocalDate.EPOCH + Duration.ofHours(1) }
attempt { Duration.parse('1h') }
try {
    DateTimeFormatter.ofPattern('yyyy-MM-dd]')
} catch (IllegalArgumentException e) {
    println e.message
}
