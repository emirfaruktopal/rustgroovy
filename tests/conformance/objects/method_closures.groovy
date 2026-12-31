// A method closure takes as many arguments as the method with the most, which
// decides what it gets from maps and sorting, and whether it can be curried.
def attempt = { action ->
    try {
        println action()
    } catch (MissingMethodException | IllegalArgumentException e) {
        println "${e.class.simpleName} ${e.message.readLines().first()}"
    }
}

class Rules {
    def none() { 'none' }
    def pair(key, value) { "$key-$value" }
    def entry(entry) { "<$entry>" }
    def swap(key, value) { [value, key] }
    def isLarge(key, value) { value > 2 }
    def negated(int x) { -x }
    def reversed(int a, int b) { b <=> a }
    def some(int a, int b = 5) { "some $a $b" }
    def either(int a) { "one $a" }
    def either(int a, int b) { "two $a $b" }
    static joined(key, value) { "$key+$value" }

    private hidden(a, b) { "hidden $a $b" }
    def curriedHidden() { this.&hidden.curry(1)(2) }
    def mapHidden(map) { map.collect(this.&hidden) }
}

class Stricter extends Rules {
    def pair(key, value) { "strict $key $value" }
    def none(a, b, c) { "none $a $b $c" }
}

trait Greeting {
    def greet(a, b) { "greet $a $b" }
}

class Greeter implements Greeting { }

enum Unit {
    METER

    def scaled(a, b) { "$this $a $b" }
}

def function(a, b) { "function $a $b" }

def rules = new Rules()
def stricter = new Stricter()
println '-- numbers of parameters'
def closures = [
    rules.&none, rules.&pair, rules.&some, rules.&either, rules.&joined, rules.&missing,
    rules.&hidden, rules.&toString, Rules.&joined, Rules.&pair, stricter.&none, stricter.&swap,
    stricter.&hidden, new Greeter().&greet, Unit.METER.&scaled, this.&function,
]
println closures*.maximumNumberOfParameters

println '-- currying'
attempt { rules.&pair.curry(1)(2) }
attempt { rules.&pair.rcurry(1)(2) }
attempt { rules.&pair.ncurry(1, 3)(4) }
attempt { rules.&pair.curry(1, 2)() }
attempt { rules.&pair.curry(1, 2, 3) }
attempt { rules.&pair.curry(1)() }
attempt { rules.&some.curry(1)() }
attempt { rules.&either.curry(1)() }
attempt { rules.&either.curry(1)(2) }
attempt { rules.&none.curry(1) }
attempt { Rules.&joined.curry(1)(2) }
attempt { Unit.METER.&scaled.curry(1)(2) }
attempt { this.&function.rcurry(1)(2) }
attempt { rules.curriedHidden() }
attempt { stricter.curriedHidden() }
attempt { [f: rules.&pair.curry(1)].f(2) }
attempt { [f: rules.&pair.curry(1)].f(2, 3) }

println '-- maps and lists'
def map = [a: 1, b: 3]
attempt { map.collect(rules.&pair) }
attempt { map.collect(rules.&entry) }
attempt { map.collect(Rules.&joined) }
attempt { map.collect(stricter.&pair) }
attempt { map.findAll(rules.&isLarge) }
attempt { map.any(rules.&isLarge) }
attempt { map.collectEntries(rules.&swap) }
attempt { stricter.mapHidden(map) }
attempt { [1, 3, 2].sort(rules.&negated) }
attempt { [1, 3, 2].sort(rules.&reversed) }
attempt { [1, 3, 2].max(rules.&negated) }
attempt { [1, 3, 2].min(rules.&reversed) }

println '-- added methods'
Rules.metaClass.added = { a, b -> "added $a $b" }
Rules.metaClass.static.addedStatic = { a, b -> "static $a $b" }
String.metaClass.framed = { a, b -> "$a$delegate$b" }
attempt { new Rules().&added.curry(1)(2) }
attempt { map.collect(new Rules().&added) }
attempt { map.collect(Rules.&addedStatic) }
attempt { 'text'.&framed.curry('<')('>') }
