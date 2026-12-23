// Default values share the variables of a method that only passes them on.

def show(name, value) {
    print "$name "
    value
}

def assigns(a, b = (a = 5)) { [a, b] }
println assigns(1)
println assigns(1, 2)

def assignsBefore(a, b = (a = 5), c = a) { [a, b, c] }
println assignsBefore(1)
println assignsBefore(1, 2)

def captures(a, b = { a }) {
    a = 9
    [a, b()]
}
println captures(1)

def capturesChanged(a, b = { a }, c = (a = 7)) { [a, b(), c] }
println capturesChanged(1)
println capturesChanged(1, { 4 })

def changesLater(a, b = { a++ }, c = b(), d = a) { [a, b(), c, d] }
println changesLater(1)

def keepsType(int a, long b = (a = 5), c = { a + b }) { [a, b, b.class.simpleName, c()] }
println keepsType(1)

// Values that other ones use come first, in the order of their uses.
def ordered(a = show('a', 1), b = show('b', 2), c = show('c', 3), d = show('d', { [c, b] })) {
    [a, b, c, d()]
}
println ordered()
println ordered(7)
println ordered(7, 8)

def target(a = show('a', 1), b = show('b', 2), c = show('c', b = a)) { [a, b, c] }
println target()

def targets(a = show('a', 1), b = show('b', 2), c = show('c', { (b, a) = [a, 7]; [a, b] }())) { [a, b, c] }
println targets()

def called(a = show('a', { it }), b = show('b', 2), c = show('c', a(b))) { c }
println called()

def nested(a = show('a', 1), b = show('b', 2), c = show('c', { def x = 1; { -> [x, b, a] } })) { c()() }
println nested()

def closure = { a, b = (a = 5), c = { a } ->
    a = 8
    [a, b, c()]
}
println closure(1)
println closure(1, 2)

class Counter {
    def values
    def step = 1

    Counter(a, b = (a = 5), c = { a }) {
        a = 8
        values = [a, b, c()]
    }

    def next(a, b = { step + a }, c = (step = 4)) {
        a = 20
        [a, b(), c, step]
    }

    static twice(a, b = (a = 5), c = [a, b]) {
        a = 6
        [a, b, c]
    }
}
println new Counter(1).values
println new Counter(1, 2).values
println new Counter(1).next(2)
println Counter.twice(1)

trait Scaled {
    def factor = 3

    def scale(a, b = (a = factor), c = { [a, b, factor] }) {
        a = 7
        factor = 8
        [a, b, c()]
    }
}
class Plain implements Scaled {}
println new Plain().scale(1)
