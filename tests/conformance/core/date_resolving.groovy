// How the numbers of a text share their digits and become a date and a time.
import java.time.*
import java.time.format.DateTimeFormatter

def attempt = { Class type, String text, String pattern ->
    try {
        println type.parse(text, DateTimeFormatter.ofPattern(pattern))
    } catch (DateTimeException e) {
        println e.message
    }
}

attempt(LocalDate, '20240305', 'yMMdd')
attempt(LocalDate, '5032024', 'dMMyyyy')
attempt(LocalDate, '20240305', 'yyyy[]MMdd')
attempt(LocalTime, '91112345', 'HmmssSSS')

attempt(LocalDate, '2024 65 3', 'yyyy D M')
attempt(LocalDate, '2024 65 2', 'yyyy D M')
attempt(LocalDate, '2023-366', 'yyyy-DDD')
attempt(LocalDate, '-0002 0003-02-30', 'uuuu yyyy-MM-dd')
attempt(LocalDate, '2023 2024', 'uuuu yyyy')
attempt(LocalDate, '0000', 'yyyy')

attempt(LocalTime, '24:30', 'kk:mm')
attempt(LocalTime, '0 PM', 'h a')
attempt(LocalTime, '24:01', 'HH:mm')
attempt(LocalTime, '25:61:61', 'HH:mm:ss')
attempt(LocalTime, '25:00:61', 'HH:mm:ss')
attempt(LocalTime, '13 2', 'H h')
attempt(LocalTime, '1 2', 'H k')
attempt(LocalTime, '13 2 PM', 'H h a')
attempt(LocalTime, 'PM', 'a')
attempt(LocalDate, '2024-01-01 25:70', 'yyyy-MM-dd HH:ss')
try {
    LocalTime.parse('24:00')
} catch (DateTimeException e) {
    println e.message
}
