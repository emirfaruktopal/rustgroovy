// Summarizes a web server's access log.
import java.time.LocalDateTime
import java.time.format.DateTimeFormatter

def log = '''\
10.0.0.1 - - [12/Mar/2024:08:15:02] "GET /index.html HTTP/1.1" 200 5120
10.0.0.2 - - [12/Mar/2024:08:15:09] "GET /style.css HTTP/1.1" 200 812
10.0.0.1 - - [12/Mar/2024:08:16:44] "POST /login HTTP/1.1" 302 0
192.168.7.9 - - [12/Mar/2024:09:01:10] "GET /admin HTTP/1.1" 403 199
this line is damaged
10.0.0.3 - - [12/Mar/2024:09:20:31] "GET /report.pdf HTTP/1.1" 500 87
10.0.0.1 - - [12/Mar/2024:09:59:59] "GET /index.html HTTP/1.1" 304 0
10.0.0.3 - - [12/Mar/2024:10:00:00] "GET /report.pdf HTTP/1.1" 200 1048576
'''

class Request {
    String host, method, path
    LocalDateTime time
    int status
    long bytes

    boolean isError() { status >= 400 }
}

def pattern = ~/^(\S+) \S+ \S+ \[([^\]]+)\] "(\w+) (\S+) [^"]*" (\d{3}) (\d+)$/
def format = DateTimeFormatter.ofPattern('dd/MMM/yyyy:HH:mm:ss', Locale.ENGLISH)

def requests = []
def damaged = 0
log.eachLine { line, number ->
    def matcher = line =~ pattern
    if (!matcher) {
        damaged++
        println "line ${number + 1} skipped: $line"
        return
    }
    def (_, host, time, method, path, status, bytes) = matcher[0]
    requests << new Request(host: host, method: method, path: path,
        time: LocalDateTime.parse(time, format), status: status as int, bytes: bytes.toLong())
}

String size(long bytes) {
    def units = ['B', 'KB', 'MB', 'GB']
    double value = bytes
    int unit = 0
    while (value >= 1024 && unit < units.size() - 1) {
        value /= 1024
        unit++
    }
    unit == 0 ? "$bytes B" : String.format('%.1f %s', value, units[unit])
}

println "${requests.size()} requests, $damaged damaged"
println "Transferred: ${size(requests.sum { it.bytes })}"

println '\nRequests per host'
requests.countBy { it.host }
    .sort { a, b -> b.value <=> a.value ?: a.key <=> b.key }
    .each { host, count -> println "  ${host.padRight(12)} ${'#' * count} $count" }

println '\nRequests per hour'
requests.groupBy { it.time.hour }.each { hour, list ->
    printf('  %02d:00 %3d %s%n', hour, list.size(), list*.path.unique().join(', '))
}

println '\nErrors'
requests.findAll { it.error }.each {
    println "  $it.status $it.method $it.path at ${it.time.toLocalTime()}"
}

def (ok, failed) = requests.split { it.status < 400 }
println "\nSuccess rate: ${(ok.size() * 100 / requests.size()).setScale(1, java.math.RoundingMode.HALF_UP)}%"
def slowest = requests.max { it.bytes }
println "Largest answer: $slowest.path (${size(slowest.bytes)})"
println "Period: ${java.time.Duration.between(requests.first().time, requests.last().time)}"
