// Fields, properties, constructors and the order in which they run.
class Point {
    int x, y
    Point(int x, int y) { this.x = x; this.y = y }
    Point plus(Point o) { new Point(x + o.x, y + o.y) }
    String toString() { "($x, $y)" }
}
def p = new Point(1, 2) + new Point(3, 4)
println p
Point q = [5, 6]
println q
println([7, 8] as Point)

class Person { String name; int age }
def bob = new Person(name: 'Bob', age: 40)
bob.age++
println "$bob.name $bob.age ${bob.getName()}"

class Base {
    String b = 'b'
    Base() { println 'Base'; hook() }
    def hook() { println 'Base.hook' }
}
class Derived extends Base {
    def d = 1;
    { println "block $d" }
    Derived() { println 'Derived' }
    def hook() { println "Derived.hook $d" }
}
new Derived()

class Counter {
    static int count
    final int id
    Counter() { id = ++count }
}
3.times { new Counter() }
println Counter.count
println new Counter().id

class Acc {
    private int total
    Acc add(int n) { total += n; this }
    int getTotal() { total }
}
println new Acc().add(2).add(3).total

class Ops {
    def getAt(i) { i * 10 }
    def leftShift(x) { println "<< $x"; this }
    boolean asBoolean() { false }
    def negative() { 'negative' }
    def call(x) { "called $x" }
}
def ops = new Ops()
println ops[3]
ops << 1 << 2
println ops ? 'true' : 'false'
println(-ops)
println ops(4)
