import java.time.LocalDate
import java.time.format.DateTimeFormatter

println String.format(Locale.US, '%,.2f', 1234567.891)
println String.format(Locale.ROOT, '%s has %05d', 'Ada', 42)
println 'title'.toUpperCase(Locale.ROOT) + ' ' + 'LOUD'.toLowerCase(Locale.ENGLISH)
println([Locale.US, Locale.ENGLISH, Locale.ROOT])
println LocalDate.of(2026, 9, 7).format(DateTimeFormatter.ofPattern('EEEE, d MMM yyyy', Locale.ENGLISH))

println System.getProperty('no.such.key')
println System.getProperty('no.such.key', 'a default')
println System.getProperty('file.separator').size()
println System.lineSeparator() == System.getProperty('line.separator')
println new File(System.getProperty('java.io.tmpdir')).directory
println new File(System.getProperty('user.dir')).directory
try {
    System.getProperty('')
} catch (IllegalArgumentException e) {
    println e.message
}
