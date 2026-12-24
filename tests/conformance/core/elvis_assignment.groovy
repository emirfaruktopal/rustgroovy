// `target ?= value` sets the value only if the target is false in the sense of Groovy.
def a = null
a ?= 5
a ?= 6
def text = ''
def chained
def result = (text ?= chained ?= 'x')
println([a, text, chained, result])

int whole = 0
def wide = (whole ?= 2.5d)
println "$whole $wide ${wide.class.name}"
int kept = 3
def widened = (kept ?= 1.5d)
println "$kept $widened ${widened.class.name}"
String converted = null
converted ?= 3
println converted.class.name

class Settings {
    def log = []
    def value
    int count
    static shared

    def self(name = 'self') { log << name; this }
    def getWatched() { log << 'get'; value }
    void setWatched(value) { log << "set $value"; this.value = value }
    def fill() { value ?= 'filled'; this.count ?= 4; "$value $count" }
}

println new Settings().fill()
Settings.shared ?= 'static'
Settings.shared ?= 'again'
println Settings.shared

// The object is evaluated twice, and the property is always set.
def settings = new Settings()
settings.self().watched ?= 1
settings.self().watched ?= 2
settings.@value ?= 3
settings."${'count'}" ?= 7
println "$settings.log $settings.value $settings.count"

// With an index, both are evaluated once.
def list = [0, 0, 8]
int i = 0
list[i++] ?= 9
list[i] ?= (i = 2)
list[i--] ?= 1
list[4] ?= 'end'
println "$list $i"
def map = [b: 0, c: 1].withDefault { null }
map.a ?= 'x'
map['b'] ?= 'y'
map.c ?= 'z'
println map
int[] numbers = [0, 1]
numbers[0] ?= 2.9d
println numbers

def nothing = null
def calls = 0
println(nothing?.name ?= ++calls)
println "$nothing $calls"
a ?= ++calls
println calls

def captured
def fill = { captured ?= 'closure' }
fill()
println captured
def twice = { it * 2 }
def command
command ?= twice 4
println command
if (nothing ?= 'set') println nothing
missing ?= 1
