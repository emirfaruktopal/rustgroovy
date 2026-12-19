import groovy.transform.Canonical

def attempt(String label, Closure action) {
    try {
        println "$label: ${action()}"
    } catch (e) {
        println "$label: ${e.class.name}: ${e.message}"
    }
}

@Canonical
class Person {
    String name
    int age
    List tags
}

def ann = new Person('Ann', 3, ['a'])
println ann
println new Person('Bob')
println new Person()
println new Person(name: 'Cy', age: 9)
println ann == new Person('Ann', 3, ['a'])
println ann == new Person('Ann', 4, ['a'])
println ann.equals(null)
println ann == 'text'
println ann.hashCode()
println new Person().hashCode()
println([ann, new Person('Ann', 3, ['a'])].toSet().size())
ann.age = 5
println ann
attempt('too many') { new Person('a', 1, [], 4) }
attempt('wrong type') { new Person(1, 'x') }
println new Person(tags: [1]) == new Person(tags: [1L])

@Canonical
class Values {
    boolean flag
    def any
    long big
    double real
    Integer boxed
    String text
}

println new Values(true, true, 5L, 1.5d, 7, 'x').hashCode()
println new Values(false, false, -7L, 1e300d, null, null).hashCode()
println new Values()

@Canonical
class Point {
    def x
    def y = 'origin'
}

println new Point(1)
println new Point()
println new Point(x: 1, y: 2)
println new Point(y: 2)
attempt('unknown name') { new Point(z: 1) }
println new Point([1, 2])

@Canonical
class Box {
    static int count = 3
    private int hidden = 1
    public int open
    def value
}

println new Box(4)
println new Box(4) == new Box(4)

@Canonical
class Own {
    def a
    String toString() { 'own toString' }
    int hashCode() { 7 }
}

println new Own(1)
println new Own(1).hashCode()
println new Own(1) == new Own(1)
println new Own(1) == new Own(2)

@Canonical
class Made {
    String s
    Made(String s, int n) { this.s = s * n }
}

println new Made('x', 2)
attempt('no tuple constructor') { new Made('x') }

class Base {
    def b = 'base'
}

@Canonical
class Sub extends Base {
    def s
}

println new Sub('x')
println new Sub(s: 1)
println new Sub('x') == new Sub('x')
println new Sub(b: 5).b

@Canonical
class Getter {
    def v
    def getV() { 'from getter' }
}

println new Getter(1)
println new Getter(1) == new Getter(2)

@Canonical
class Node {
    String name
    List<Node> kids = []
}

println new Node('root', [new Node('leaf')])
def counts = [:]
counts[new Node('n')] = 1
counts[new Node('n')] = 2
println counts

class Single {
    def x
    Single(String s) { x = s }
}

attempt('named arguments') { new Single(x: 1) }
