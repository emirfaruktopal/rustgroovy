import java.util.concurrent.TimeUnit
import java.awt.Point

// Getters, setters and fields.
def date = new Date(1000)
println date.time
date.time = 5
println date.time
date.time += 7
println date.getTime()
println date.with { time * 2 }
println([new Date(1), new Date(2)]*.time)
println([new Date(1), new Date(2)].time)
Date none = null
println none?.time

def point = new Point(1, 2)
point.x = 5
point.@y = 6
point.x++
println point.x + ' ' + point.@x + ' ' + point.@y
println new Point(x: 3, y: 4)
def name = 'y'
println point."$name"

// Constants.
println TimeUnit.DAYS
println TimeUnit.DAYS.toHours(2)
println TimeUnit.values().length
println TimeUnit.valueOf('DAYS').is(TimeUnit.DAYS)
println([(TimeUnit.DAYS): 1][TimeUnit.DAYS])
println Calendar.MONDAY
println StringTokenizer.name

try {
    new Random().class = 1
} catch (ReadOnlyPropertyException e) {
    println e.message
}
