import groovy.transform.Canonical
import groovy.transform.ToString
import groovy.transform.TupleConstructor

def attempt(String label, Closure action) {
    try {
        println "$label: ${action()}"
    } catch (e) {
        println "$label: ${e.class.name}: ${e.message}"
    }
}

@ToString
@TupleConstructor
class Person {
    String name
    int age = 5
    List tags
}

println new Person('Ann', 3, ['a'])
println new Person('Bob')
println new Person()
println new Person(name: 'Cy', age: 9)
attempt('wrong type') { new Person(1, 'x') }
println new Person('a') == new Person('a')

@ToString
@TupleConstructor
class Any {
    def a = 1
    int b
}

println new Any(a: 3, b: 4)
println new Any([1, 2])
attempt('unknown name') { new Any(z: 1) }

@ToString
@TupleConstructor(includes = ['b', 'a'])
class Order {
    int a, b, c
}

println new Order(1, 2)
attempt('too many') { new Order(1, 2, 3) }

@ToString
@TupleConstructor(excludes = 'b')
class Without {
    int a, b, c = 9
}

println new Without(1, 2)

@ToString(includeFields = true)
@TupleConstructor(includeFields = true)
class Fields {
    private int a = 1
    int b
    public int c
}

println new Fields(10, 20, 30)
println new Fields(10)

@TupleConstructor(includeFields = true, includeProperties = false)
class OnlyFields {
    int a
    private int b
    String toString() { "$a $b" }
}

println new OnlyFields(4)

@TupleConstructor(defaults = false)
class All {
    int a, b
}

println new All(1, 2).b
attempt('too few') { new All(1) }

@TupleConstructor
class Declared {
    def a
    Declared(String text) { a = "own $text" }
}

println new Declared('x').a

@TupleConstructor(force = true)
class Forced {
    def a
    Forced(String text, int times, int more) { a = text * times }
}

println new Forced('x').a
println new Forced('x', 2, 0).a

class Base {
    int low = 7
    int high = 8
}

@ToString(includeSuper = false)
@TupleConstructor(includeSuperProperties = true)
class Sub extends Base {
    int own = 1
}

def sub = new Sub(4, 5, 6)
println([sub.low, sub.high, sub.own])
println new Sub().low

class Doubled {
    int size
    Doubled() {}
    Doubled(int size) { this.size = size * 2 }
}

@TupleConstructor(includeSuperProperties = true, callSuper = true)
class Calls extends Doubled {
    int own
}

println new Calls(4, 5).size
println new Calls(size: 4).size

@TupleConstructor
enum Planet {
    EARTH(3), MARS(4, 'red')
    final int place
    String color
}

println Planet.MARS.color + Planet.EARTH.place + Planet.EARTH.color

@TupleConstructor(includes = 'b')
@Canonical
class Both {
    int a, b
}

println new Both(4)

@Canonical
class Holder {
    Map map
}

println new Holder(map: [a: 1])
println new Holder([a: 1])
