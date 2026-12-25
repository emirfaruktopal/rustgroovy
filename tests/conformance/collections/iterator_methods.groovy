// Shows when an iterator is asked for its items.
class Source implements Iterator {
    List log = []
    int size
    int at = 0

    boolean hasNext() { log << '?'; at < size }
    Object next() { log << "$at".toString(); at++ }
}

def trace(int size, Closure change) {
    def source = new Source(size: size)
    def result = change(source)
    source.log << '|'
    def items = []
    while (result.hasNext()) items << result.next()
    println "$items ${source.log.join(' ')}"
}

trace(4) { it.take(2) }
trace(4) { it.take(0) }
trace(4) { it.drop(2) }
trace(1) { it.drop(2) }
trace(3) { it.tail() }
trace(3) { it.init() }
trace(4) { it.dropRight(2) }
trace(1) { it.dropRight(2) }
trace(3) { it.dropRight(0) }
trace(4) { it.takeWhile { n -> n < 2 } }
trace(4) { it.dropWhile { n -> n < 2 } }
trace(2) { it.dropWhile { true } }
trace(2) { it.withIndex(5) }
trace(2) { it.indexed() }
trace(3) { it.toUnique() }
trace(3) { it.sort { n -> -n } }
trace(3) { it.unique { n -> n % 2 } }

def numbers = { [3, 1, 2, 3].iterator() }
println([numbers().any { it > 2 }, numbers().any { it > 5 }, numbers().any()])
println([numbers().every { it > 0 }, numbers().every { it > 1 }, numbers().every()])
println numbers().inject(0) { a, b -> a + b }
println numbers().inject { a, b -> a * b }
println numbers().findResult { it < 3 ? "found $it" : null }
println numbers().findResult('none') { null }
println([numbers().findIndexOf { it == 2 }, numbers().findLastIndexOf { it == 3 }])
println numbers().split { it > 1 }
println([numbers().grep(3), numbers().grep { it < 3 }])
println numbers().average()
numbers().eachWithIndex { item, index -> print "$index:$item " }
println()

def rest = numbers()
rest.next()
println rest.each { print "$it " }.hasNext()

// The new iterator and the old one share their items.
def shared = numbers()
def two = shared.take(2)
println([two.next(), shared.next(), two.hasNext(), two.next(), two.hasNext(), shared.toList()])
println shared.is(shared.drop(1))

println numbers().take(3).drop(1).collect { it * 2 }
for (n in numbers().takeWhile { it != 2 }) println n
println numbers().sort().toList()
println numbers().toSorted { a, b -> b <=> a }.toList()
println numbers().withIndex().collect { item, index -> item * index }
println numbers().indexed().toList()

for (empty in [{ it.tail() }, { it.init() }, { it.take(1).next() }, { it.inject { a, b -> a } }]) {
    try {
        empty([].iterator())
    } catch (NoSuchElementException e) {
        println e.message
    }
}
