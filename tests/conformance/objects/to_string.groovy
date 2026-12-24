// `@ToString` writes `toString`, also together with other annotations.
import groovy.transform.*

@ToString
class Point {
    int x = 1
    String name = "it's"
    def nothing
    List items = [null, 'a', [1]]
    byte[] bytes = [1, 2]
    char[] chars = ['a', 'b']
    boolean ready
    int $hidden = 2
    static shared = 3
    private int secret = 4
    public int open = 5

    int getX() { x * 10 }
    def getLast() { 'last' }
    boolean isEven() { true }
    Boolean isOdd() { false }
    def getPart(int number) { number }
    static getCount() { 6 }
    private getOwn() { 'own' }
    def getSecret() { 'not shown' }
}

@ToString(includeNames = true, includeFields = true, excludes = 'b, d')
class Fields {
    private a = 1
    protected b = 2
    def c = 3
    def getD() { 4 }
    def getE() { 5 }
}

@ToString(includeSuper = true, includeNames = true)
class Child extends Fields {
    def own = 'x'
}

@ToString(includeSuper = true, includes = ['f', 'super', 'e'])
class Ordered extends Fields {
    def e = 1, f = 2, g = 3
}

@ToString(ignoreNulls = true, includeNames = true, includePackage = false)
class Sparse {
    static calls = 0
    def a
    def b = false
    def c
    def getD() { calls++; 'd' }
}

@ToString
class Node {
    def value
    Node next
    Special special
}

class Special extends Node { }

@ToString
class Written {
    String toString() { 'by hand' }
}

@ToString
enum Level {
    LOW(1), HIGH(2)
    final int number
    Level(int number) { this.number = number }
}

@Canonical @ToString(includeNames = true, excludes = 'b')
class Both { int a; int b }

@ToString @Immutable
class Fixed { int a }

println new Point()
println new Point(x: 2, ready: true, nothing: new Written())
println new Fields()
println new Child()
println new Ordered()
println([new Sparse(), new Sparse(a: 1, b: null)])
println Sparse.calls

def node = new Node(value: 1)
node.next = node
println node
node.next = new Special(value: 2)
node.special = node.next
println "$node ${[a: node]}"
println new Written()
println "${Level.HIGH} ${Level.values()}"
println "${new Both(1, 2)} ${new Both(1, 2) == new Both(1, 3)} ${new Fixed(7)}"

// `@Canonical` also shows properties that only have a getter.
@Canonical
class Circle {
    Circle inner
    int radius = 1
    int getArea() { 3 * radius * radius }
}

def circle = new Circle(null, 2)
println circle
circle.inner = circle
println circle
println new Circle(null, 1) == new Circle()

node.value = node
try {
    node.toString()
} catch (StackOverflowError e) {
    println 'overflow'
}
