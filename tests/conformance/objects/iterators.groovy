// Methods that need only some items do not ask the iterator for more.
class Squares implements Iterator {
    List log
    int n = 0

    boolean hasNext() { log << 'hasNext'; true }

    Object next() { log << 'next'; n++; n * n }
}

class Endless implements Iterable {
    List log = []

    Iterator iterator() { new Squares(log: log) }
}

def show(String name, Closure closure) {
    def endless = new Endless()
    println "$name: ${closure(endless)} ${endless.log}"
}

show('first') { it.first() }
show('head') { it.head() }
show('take 0') { it.take(0) }
show('take 1') { it.take(1) }
show('take 3') { it.take(3) }
show('find') { it.find { n -> n > 5 } }
show('any') { it.any { n -> n > 1 } }
show('every') { it.every { n -> n < 4 } }

println new HashSet([33, 1, 17, 65]).take(2)
println([b: 1, a: 2, c: 3].take(2))
println([b: 1, a: 2, c: 3].sort().take(2))
