// `@Field` makes a variable of the script that its methods can use.
import groovy.transform.Field

def log(text) { println text; text }

println "start $first"
@Field first = log('first')
@Field String second = log(first + ' second')
@Field int count = 1, other
@Field List<Integer> list = []
@Field final int LIMIT = 10
@Field static final Map NAMES = [a: 'b']
@Field private twice = { it * 2 }
@groovy.transform.Field Set unique = [1, 1]

def increase(by = count) {
    count += by
    list << count
    count++
    this.other = '7'
    [1, 2].each { count += it }
    count
}

def hide(count) { count + this.count }
def call() { twice(4) + LIMIT }

println increase()
println increase(5)
println "$count $list $other $second $unique ${unique.class.simpleName}"
println([hide(100), call(), twice(5), this.twice(6), NAMES.a, this.count, this.Count])

// Values are converted to the type, and null is allowed.
count = 2.9
println count
count = 'c'
println count
println((count = 5L).class.simpleName + count.class.simpleName)
count = null
println count
@Field long wide = 3
@Field boolean yes = 'x'
@Field empty
@Field int zero
println "$wide ${wide.class.simpleName} $yes $empty $zero"
try {
    other = 'text'
} catch (e) {
    println e.message
}

// Closures find it like a property of the script.
def show = { "$first $other" }
println show()
show.delegate = [first: 'delegate']
println show()
show.resolveStrategy = Closure.DELEGATE_FIRST
println show()

// A field that holds a closure comes before a method, but not in methods.
@Field both = { 'closure' }
def both() { 'method' }
def callBoth() { both() }
println([both(), callBoth()])

class Other {
    def script
    def read() { script.first }
    def miss() { first }
}
println new Other(script: this).read()
try {
    new Other().miss()
} catch (MissingPropertyException e) {
    println e.message
}
println secondd
