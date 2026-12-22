// The same place in the code calls different methods, and faults leave calls.
def show(x) { print "${x.class.simpleName} "; x }

class Shape {
    String name = 'shape'
    int area(int n) { n }
    def describe(int n) { "$name ${area(n)}" }
    def fail(int n) { if (n == 0) throw new IllegalStateException(name); fail(n - 1) }
    def guarded() {
        try { new Square().fail(2) } catch (IllegalStateException e) { "$name caught ${e.message}" }
    }
    def later() { return { n -> area(n) } }
    private hidden() { 'private of Shape' }
    def reveal() { hidden() }
}
class Square extends Shape {
    Square() { super(); name = 'square' }
    int area(int n) { super.area(n) * n }
}
class Cube extends Square {
    int side
    Cube(int side) { this(side, 'cube') }
    Cube(int side, String name) { super(); this.side = side; this.name = name }
    int area(int n) { side * super.area(n) }
    private hidden() { 'private of Cube' }
}

def shapes = [new Shape(), new Square(), new Cube(2), new Cube(3, 'big')]
2.times { shapes.each { println it.describe(3) } }
for (shape in shapes) println "${shape.guarded()}, ${shape.reveal()}, ${shape.later()(4)}"
println shapes*.area(5)
println shapes.first().area('6' as int)

// Receiver, then arguments; nothing after a null receiver with `?.`.
def nothing = null
println nothing?.area(show(1))
try { nothing.area(show(2)) } catch (NullPointerException e) { println 'null' }
println show(new Square()).area(show(3)).plus(show(4)) instanceof Integer

// Arguments that change the variable of the receiver.
def shape = shapes[0]
println shape.area((shape = shapes[1]) ? 7 : 8)

// What is added later counts from then on.
class Animal { def sound() { 'none' } }
class Loud { static sound(Animal self) { 'LOUD' } }
def sounds = []
for (int i = 0; i < 4; i++) {
    def call = { new Animal().sound() }
    sounds << (i == 1 ? use(Loud) { call() } : call())
    if (i == 2) Animal.metaClass.sound = { -> 'added' }
}
println sounds

// Closures: shared variables, recursion, faults and other kinds of closures.
int count = 0
def add = { a, b -> count += a; a + b }
def factorial
factorial = { n -> n < 2 ? 1G : n * factorial(n - 1) }
def calls = [add, add.curry(1, 2).&call, { Object... rest -> rest.size() }, { a, b = 5 -> a * b }]
println add(1, 2) + add(3, 4) + count
println factorial(20)
println calls[2](1, 2, 3) + ' ' + calls[3](2) + ' ' + calls[3](2, 3)
println({ it }() + ' ' + { it }(1) + ' ' + { int n -> n + 1 }(2))
for (args in [[1, 2], [3, 4L], [5, 'b']]) println add.call(args[0], args[1])
try { add(1) } catch (MissingMethodException e) { println 'missing' }
try { ({ n -> n ? this.nope(n) : 0 })(1) } catch (MissingMethodException e) { println 'missing too' }

// A method that calls itself without end.
class Loop { int depth; def go() { depth++; go() } }
def loop = new Loop()
try { loop.go() } catch (StackOverflowError e) { println "overflow ${loop.depth > 50}" }
println new Shape().describe(1)

// Temporary texts whose objects run code while an operator uses them.
class Label { String toString() { def parts = []; 3.times { parts << "p$it" }; '7' * parts.size() } }
println([1 + "a${new Label()}", 'b777' - "${new Label()}", "${new Label()}" - "${new Label()}"])
println([(int) "${new Label()}".toInteger(), "${new Label()}" as int, "${new Label()}" ?: 3])
println(["${new Label()}" ==~ "${new Label()}", ("${new Label()}" =~ "${new Label()}").find()])
try { println([5 - "${new Label()}"]) } catch (MissingMethodException e) { println 'no minus' }
