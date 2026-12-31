// A map calls the closure under the name of a method that it does not have. If
// there is none, `withDefault` makes one.
def attempt = { action ->
    try {
        println action()
    } catch (MissingMethodException | NullPointerException | IllegalStateException e) {
        println "${e.class.simpleName} ${e.message?.readLines()?.first()}"
    }
}

def made = []
def makers = [:].withDefault { name ->
    made << name
    return { x -> "$name $x" }
}
def name = 'dynamic'
attempt { makers.first(1, 2) }
attempt { makers.call(1) }
attempt { makers.call(2) }
attempt { makers."$name"(3) }
attempt { makers?.safe([4, 5]) }
attempt { makers.none() }
attempt { [makers]*.spread(6) }
attempt { makers.size(7) }
attempt { makers.size() }
println made
println makers.keySet()

println '-- other defaults'
def values = [:].withDefault { 5 }
attempt { values.f(1) }
println values
def failing = [:].withDefault { throw new IllegalStateException("no $it") }
attempt { failing.f(1) }
println failing
def nested = [:].withDefault { a -> [:].withDefault { b -> { x -> "$a.$b $x" } } }
attempt { nested.a.b(1) }
attempt { new TreeMap().withDefault { k -> { x -> "tree $k $x" } }.f(1) }

println '-- closures'
def helper(x) { "script $x" }
def delegated = { map, strategy, body ->
    body.delegate = map
    body.resolveStrategy = strategy
    body()
}
def strategies = [Closure.OWNER_FIRST, Closure.DELEGATE_FIRST]
strategies.each { strategy ->
    def map = [:].withDefault { k -> { x -> "made $k $x" } }
    attempt { delegated(map, strategy) { [helper(1), other(2)] } }
    println map.keySet()
}
attempt { [:].withDefault { 'value' }.with { helper(3) } }
attempt { [:].withDefault { { a, b -> 'two' } }.with { helper(4) } }

println '-- arguments'
def plain = [
    two: { a, b -> "two $a $b" },
    text: { String s -> "text $s" },
    none: { -> 'none' },
    inner: { x -> x.missing() },
    helper: { a, b -> "map $a $b" },
]
attempt { plain.two(1) }
attempt { plain.two(1, 2) }
attempt { plain.two([3, 4]) }
attempt { plain.two(null) }
attempt { plain.text(5) }
attempt { plain.text(null) }
attempt { plain.none(6) }
attempt { plain.inner(7) }
attempt { plain.with { two(8) } }
attempt { plain.with { helper(9) } }
attempt { plain.with { helper(9, 10) } }

println '-- curried and method closures'
class Counter {
    def count(int x) { "count $x" }
    def failing(x) { x.missing() }
    def sum = { int a, int b -> "sum ${a + b}" }.curry(1)
    def method = this.&count
}

def only(int x) { "only $x" }
def pair = { int a, int b -> "pair $a $b" }
def counter = new Counter()
def bound = [
    left: pair.curry(1),
    right: pair.rcurry(1),
    both: pair.curry(1).curry(2),
    count: counter.&count,
    failing: counter.&failing,
    only: this.&only,
    chars: 'abc'.&substring,
    helper: pair.curry(1),
]
attempt { bound.left(2) }
attempt { bound.left('a') }
attempt { bound.left() }
attempt { bound.right(2) }
attempt { bound.right(2, 3) }
attempt { bound.both() }
attempt { bound.both(3) }
attempt { bound.count(4) }
attempt { bound.count([5]) }
attempt { bound.count('b') }
attempt { bound.failing(6) }
attempt { bound.only(7) }
attempt { bound.only('c') }
attempt { bound.chars(1) }
attempt { bound.chars('d') }
attempt { bound.with { [helper(8), helper('e'), helper(9)] } }
attempt { bound.with { count('f') } }
attempt { [:].withDefault { pair.curry(1) }.with { helper('g') } }
attempt { counter.sum(2) }
attempt { counter.sum('h') }
attempt { counter.method(3) }
attempt { counter.method('i') }

println '-- closures made of others'
def composed = [twice: pair >> { it * 2 }, known: pair.memoize(), helper: pair.curry(1).memoize()]
attempt { composed.twice(1, 2) }
attempt { composed.twice(1) }
attempt { composed.known('j') }
attempt { composed.with { helper('k') } }
