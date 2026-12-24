import groovy.json.JsonBuilder
import groovy.json.JsonOutput
import java.time.*

class Base {
    public int shown = 1
    protected int hidden = 2
    protected int read = 3
    private int secret = 4
    String inherited = 'base'

    int getRead() { 30 }
}

class Item extends Base {
    String zebra = 'z'
    def apple
    private int count = 5
    public List list = [1, null]
    static int total = 6
    int aB = 7
    String URL = 'u'
    boolean ready = true

    int getCount() { count * 10 }
    def getComputed() { [k: shown] }
    boolean isOld() { false }
    Boolean isNoProperty() { true }
    protected int getInternal() { 8 }
    void getNothing() {}
    def getWith(int n) { n }
    void setOnly(int n) {}
}

println JsonOutput.toJson(new Item())
println JsonOutput.toJson(new Base())
println JsonOutput.prettyPrint(JsonOutput.toJson([item: new Base(shown: 9), all: [new Base()]]))

class Loud {
    int b = 1
    def getZ() { print 'z '; 1 }
    int getB() { print 'b '; b }
    def getA() { print 'a '; 2 }
}
println JsonOutput.toJson(new Loud())

class Hides extends Base { private int shown = 5 }
class Replaces extends Base { public int shown = 6 }
println JsonOutput.toJson([new Hides(), new Replaces()])

record Point(int x, String label) {
    int getDouble() { x * 2 }
}
println JsonOutput.toJson(new Point(3, 'é'))

trait Named {
    String name = 'n'
    int getLength() { name.length() }
}
class Person implements Named { int age = 40 }
println JsonOutput.toJson(new Person())

interface Sized {
    int LIMIT = 10
    default int getSize() { 3 }
}
class Box implements Sized { int a = 1 }
println JsonOutput.toJson(new Box())

class Numbers implements Iterable<Integer> {
    int ignored = 1
    Iterator<Integer> iterator() { [1, 2].iterator() }
}
class Countdown implements Iterator<Integer> {
    int n = 2
    boolean hasNext() { n > 0 }
    Integer next() { n-- }
}
println JsonOutput.toJson([new Numbers(), new Countdown()])

class Empty {}
println JsonOutput.toJson(new Empty())
println new JsonBuilder(new Person(age: 2))

class Fails { def getBad() { throw new IllegalStateException('no') } }
try {
    JsonOutput.toJson(new Fails())
} catch (IllegalStateException e) {
    println e.message
}

class Loop { Loop self = this }
try {
    JsonOutput.toJson(new Loop())
} catch (StackOverflowError e) {
    println 'too deep'
}

println JsonOutput.toJson(LocalDate.of(2024, 2, 29))
println JsonOutput.toJson(LocalDate.of(0, 1, 1))
println JsonOutput.toJson(LocalDateTime.of(2024, 1, 2, 3, 4, 5, 6))
println JsonOutput.toJson(LocalTime.of(1, 2))
println JsonOutput.toJson([Duration.ofMillis(-1500), Duration.ZERO])
println JsonOutput.toJson(Period.of(1, -2, 3))
println JsonOutput.toJson([(LocalDate.of(2024, 1, 2)): DayOfWeek.MONDAY])
