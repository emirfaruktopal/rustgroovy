record Point(int x, int y = 0) {
    static final ORIGIN = new Point(0)
    Point plus(Point other) { new Point(x + other.x, y + other.y) }
    static Point of(int both) { new Point(both, both) }
}
record Person(String name, List<String> tags) implements Comparable<Person> {
    Person {
        if (!name) throw new IllegalArgumentException('no name')
        name = name.capitalize()
    }
    int compareTo(Person other) { name <=> other.name }
    String shout() { name.toUpperCase() + '!' }
}
record Any(def value) {}
record Empty() {}

def p = new Point(1, 2)
println p
println p.x + ' ' + p.y() + ' ' + p[1] + ' ' + p['x']
println new Point(5) + Point.of(3)
println new Point(y: 7, x: 6)
println Point.ORIGIN
println p == new Point(1, 2)
println p == new Point(2, 1)
println p.hashCode()
println p.toList() + ' ' + p.toMap() + ' ' + p.size()
def (a, b) = p
println a + b
println([(p): 'found'][new Point(1, 2)])
println p.with { x + y }

def people = [new Person('zoe', ['a']), new Person(name: 'adam', tags: [])]
println people.sort()
println people*.name
println people[0].shout()
try { new Person('', []) } catch (IllegalArgumentException e) { println e.message }

println new Any(value: [a: [1, null]])
println new Any(value: 'x') == new Any(value: "${'x'}")
println new Any(value: 1) == new Any(value: 1L)
println new Any(value: Double.NaN) == new Any(value: Double.NaN)
println new Empty()
println new Empty() == new Empty()

for (code in [{ p.x = 5 }, { new Point(z: 1, x: 1) }, { new Point(y: 1) }, { p[5] }, { p.toList() << 1 }, { p.nope }]) {
    try { code() } catch (Throwable e) { println e.getClass().simpleName + ': ' + e.message }
}

class Shapes {
    record Square(int side) { int area() { side * side } }
    static total(squares) { squares.sum { it.area() } }
}
println Shapes.total([new Shapes.Square(2), new Shapes.Square(3)])

// `record` is still a name.
def record = { "called $it" }
println record(1)
