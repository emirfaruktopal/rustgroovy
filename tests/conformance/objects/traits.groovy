// Traits: their fields and methods are copied into the classes that
// implement them.
interface Named { String who() }

trait Greeter implements Named {
    String name = 'anon'
    def greet() { "hi $name from ${who()}" }
    static def make() { 'static in a trait' }
}
trait Loud {
    def greet() { 'loud greet' }
    def shout() { greet().reverse() }
}
trait Counter {
    private int count = 0
    def add(int by = 1) { count += by; count }
    int getCount() { count }
}
trait Base1 { def first() { 'first' } }
trait Base2 extends Base1 { def second() { "second after ${first()}" } }

class Person implements Greeter {
    String who() { 'person' }
}
class Both implements Greeter, Loud {
    String who() { 'both' }
}
class Own implements Greeter {
    String who() { 'own' }
    def greet() { 'own greet' }
    def greet(String to) { "greet $to" }
}
class Tally implements Counter {}
class Parent { def hello() { 'parent hello' } }
trait Hello { def hello() { 'trait hello' } }
class Child extends Parent implements Hello {}
class Chained implements Base2 {}
enum Level implements Counter { LOW, HIGH }
abstract class Shape implements Greeter {
    abstract def area()
}
class Square extends Shape {
    String who() { 'square' }
    def area() { 4 }
}
class Order {
    def log = []
    def field = { log << 'class field'; 1 }()
    Order() { log << 'constructor' }
}
trait Tracked { def tracked = { log << 'trait field'; 2 }() }
class TrackedOrder extends Order implements Tracked {
    def own = { log << 'subclass field'; 3 }()
}

def person = new Person()
println person.greet()
person.name = 'Ann'
println([person.greet(), person.name, Person.make()])
println([new Both().greet(), new Both().shout()])
def own = new Own()
println([own.greet(), own.greet('you')])
def tally = new Tally()
tally.add()
tally.add(5)
println([tally.count, new Tally().count])
println new Child().hello()
println([new Chained().second(), new Chained().first()])
Level.HIGH.add(2)
println([Level.LOW.count, Level.HIGH.count])
println([new Square().greet(), new Square().area()])
println new TrackedOrder().log
println([person instanceof Greeter, person instanceof Named, tally instanceof Greeter])
println([new Chained() instanceof Base1, Level.LOW instanceof Counter])
