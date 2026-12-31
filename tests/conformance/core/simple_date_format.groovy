// Writing dates with java.text.SimpleDateFormat.
import java.text.DateFormat
import java.text.SimpleDateFormat

def attempt = { try { it() } catch (e) { "${e.class.name}: $e.message" } }
def dates = [1700000000123L, 0L, 1704067199999L, 1735603200000L, 951782400000L, -11000000000000L].collect { new Date(it) }

for (letter in 'GyYMLwWDdFEuaHkKhmsSzZX') {
    println letter + ' ' + (1..(letter in ['X', 'z'] ? 3 : 5)).collect { count ->
        dates.collect { new SimpleDateFormat(letter * count).format(it) }
    }
}
println attempt { new SimpleDateFormat('b') }
println attempt { new SimpleDateFormat('yyyy XXXX') }
println attempt { new SimpleDateFormat("yyyy 'x") }
def d = dates[0]
println new SimpleDateFormat("'at' yyyy ''yy'' 'it''s' d.M. (H:mm)").format(d)
println new SimpleDateFormat('dd MMM yyyy', Locale.ENGLISH).format(d) + new SimpleDateFormat('EEEE', Locale.US).format(d)

def f = new SimpleDateFormat()
println f.toPattern().inspect() + f.format(d).inspect()
println f.class
println f instanceof DateFormat
f.applyPattern('dd/MM/yyyy HH:mm z')
println f.toPattern() + ' ' + f.toLocalizedPattern()
println f.format(d) + ' | ' + f.format(123L)
println f.timeZone == TimeZone.default
println f.lenient
def copy = f.clone()
f.timeZone = TimeZone.getTimeZone('Asia/Tokyo')
println f.format(d) + ' | ' + copy.format(d)
f.setTimeZone(TimeZone.getTimeZone('GMT-3'))
println f.format(d)
println attempt { f.applyPattern('jj') }

println d.format('yyyy-MM-dd')
println d.format("yyyy-MM-dd'T'HH:mm:ss.SSSXXX", TimeZone.getTimeZone('America/New_York'))
println attempt { d.format('q') }
println "${d.format('MMM')} ${[d]*.format('EEE')}"
