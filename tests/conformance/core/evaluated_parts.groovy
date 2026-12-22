// The parts of literals, spread arguments, computed names, default values and
// assertions are evaluated once each. Spread values come after all others.
def show = { print "$it "; it }

// Literals.
int i = 0
println([i++, i, *[i++, i], i])
println([(i++): i, b: i++, *: [c: i], (i): i += 5])
println("${i++} ${i} ${i = 1}")
println((i..(i += 3)).toList())
println([*null, *'a'.toList(), *[] as Set])
try { println([show(1), *show(2), show(3)]) } catch (IllegalArgumentException e) { println e.message }

// Spread arguments.
def join(a, b = [a], c = "$a$b") { "$a $b $c" }
def all(Object... rest) { rest.toList() }
println join(*[1, 2, 3])
println join(*[1], show(4))
println all(show(1), *[show(2), show(3)], show(4))
println 'text'.replace(*['t', 'T'])
println([[1, 2, 3], [4, 5, 6]]*.subList(*[0, 2]))
class Pair {
    def first, second
    Pair() { this(*['one', 'two']) }
    Pair(first, second = first) { this.first = first; this.second = second }
    def with(Object... more) { [first, second, *more] }
}
class Triple extends Pair {
    def third
    Triple(third, Object... rest) { super(*rest); this.third = third }
    def with(Object... more) { super.with(*more, third) }
}
println new Pair().with()
println new Pair(*[5]).with(*[6, 7], 8)
println new Triple(3, 1, 2).with(0)

// Default values see the parameters before them, also in closures.
def grow(a, b = { a + 1 }, c = b()) { [b(), c] }
println grow(1)
def late = { a, b = show(a) + 1 -> [a, b] }
println late(1)
println late(1, 2)

// Computed names are evaluated for reading and for writing.
def map = [a: 1, b: 2]
def names = ['a', 'b', 'a', 'a'].iterator()
map."${names.next()}" += 10
map."${names.next()}"++
println map
show(map)."${show('c')}" = show(3)
println map
def nothing = null
println nothing?."${show('name')}"
println nothing?."${show('call')}"(show(1))
println([map, null]*."${'a'}")
println 'text'."${show('sub') + 'string'}"(show(1), show(2))
println "${'jo'}in"(1, 2)

// Assertions only show what was evaluated.
def failed(Closure check) {
    try { check(); println 'holds' } catch (AssertionError e) { println e.message }
}
def list = [1, 2], none = null
failed { assert list.size() > 1 && list[0] == 1 }
failed { assert list.size() > 2 && list[0] == 1 }
failed { assert list.size() == 3 || list*.toString() == ['1'] }
failed { assert none?.name ?: list.contains(*[7]) }
failed { assert (list[1] as String).length() in [2, 3] }
failed { assert !list.size() : "size of $list" }
failed { assert list == [3] : null }
def inner() {
    try { assert 1 > 2 } catch (AssertionError e) { return 1 }
}
failed { assert inner() + inner() == 3 }
def broken() { assert [0].first(); 5 }
failed { assert 1 + broken() == 6 }
try {
    assert list[0] == 1 && list.missing()
} catch (MissingMethodException e) {
    failed { assert list[0] == 2 }
}
def outer = { n -> n == 0 ? 0 : 1 + owner.call(n - 1) }
failed { assert { it * 2 }(4) == 9 }

// Operators and conversions.
def text = 'one two'
println([(text =~ /\w+/).collect { it }, text ==~ /\w+/, 'o' in text.toList(), -(i), +i, ~i])
println([(int) 'c', (long) 3.7, 3 as String, [1, 1] as Set, '5' as int, 1 instanceof Number])
def size = list.&size
println size()
Comparator<String> order = { a, b -> b <=> a }
println order.compare('a', 'b')
println(['a', 'c', 'b'].toSorted(order))
