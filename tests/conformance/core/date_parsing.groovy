// Reading dates with java.text.SimpleDateFormat.
import java.text.ParseException
import java.text.SimpleDateFormat

def cases = [
    'yyyy-MM-dd': ['2024-02-29', '2023-02-29', '2024-13-01', '2024-1-5', '24-1-5', ' 2024- 1- 5', '2024-01-05x', '2024/01/05', '2024-01', '', 'x', '2024--1-05', '0-1-1', '1582-10-10', '1500-02-29'],
    'yy-M-d': ['24-1-5', '2024-1-5', '5-1-5', '00-1-1', '-0-1-1'],
    'yyyyMMdd': ['20240105', '2024015', '202401051', '2024 1 5'],
    'yyyyMMddHHmmss': ['20240105123456', '20240105 23456', '2024010512345'],
    'dMMMyyyy': ['12Jan2024', '12january2024', '5 Feb 2024'],
    'dd MMM yyyy': ['05 Jan 2024', '5 January 2024', '05 Foo 2024', '05  Jan 2024'],
    'EEE MMM dd HH:mm:ss zzz yyyy': ['Tue Jan 02 03:04:05 UTC 2024', 'Mon Jan 02 03:04:05 GMT+03:00 2024'],
    "yyyy-MM-dd'T'HH:mm:ss.SSSXXX": ['2024-01-02T03:04:05.678Z', '2024-01-02T03:04:05.6+01:30', '2024-01-02T03:04:05.6'],
    "yyyy-MM-dd'T'HH:mm:ssZ": ['2024-01-02T03:04:05+0200', '2024-01-02T03:04:05GMT'],
    'hh:mm a': ['12:00 AM', '12:00 PM', '1:05 pm', '13:05 PM', '00:10 AM', '01:05'],
    'HH a hh': ['05 PM 03'], 'a hh HH': ['PM 03 05'], 'kk:mm': ['24:10', '00:10'], 'KK:mm a': ['00:10 PM'],
    'yyyy-DDD': ['2024-060', '2023-366'], 'yyyy-MM-dd u': ['2024-01-02 2', '2024-01-02 3', '2024-01-07 0'],
    'HH:mm:ss': ['25:61:61', '-1:00:00', '1:2:3'], 'yyyy': ['2024abc'], 'MMMM yyyy': ['January 2024'],
]
cases.each { pattern, texts ->
    println pattern
    for (text in texts) {
        def results = [true, false].collect { lenient ->
            def f = new SimpleDateFormat(pattern)
            f.lenient = lenient
            try {
                def date = f.parse(text)
                "$date.time $date"
            } catch (ParseException e) {
                e.toString()
            }
        }
        println "  '$text' ${results[0]} | ${results[0] == results[1] ? 'same' : results[1]}"
    }
}

println Date.parse('yyyy-MM-dd HH:mm', '2024-07-02 03:04')
println Date.parse('yyyy-MM-dd HH:mm', '2024-07-02 03:04', TimeZone.getTimeZone('Asia/Tokyo'))
println Date.parseToStringDate(new Date(0).toString()) == new Date(0)
def f = new SimpleDateFormat('yyyy-MM-dd HH:mm z')
f.timeZone = TimeZone.getTimeZone('Europe/Berlin')
println(['2024-01-02 03:04 CET', '2024-07-02 03:04 CET', '2024-07-02 03:04 CEST'].collect { f.parse(it) })
println f.parse('2024-07-02 03:04 UTC').time + ' ' + f.timeZone.ID
f.applyPattern('yyyy-MM-dd HH:mm')
f.timeZone = TimeZone.getTimeZone('Europe/Berlin')
println(['2024-03-31 02:30', '2024-10-27 02:30'].collect { f.parse(it) })
try {
    Date.parse('yyyy', 'x')
} catch (Exception e) {
    println e.class.name + ' ' + e.message + ' ' + (e instanceof RuntimeException)
}
