// `Class.&name` takes the object as its first argument, unless a static method
// of the class takes all arguments.
def attempt = { action ->
    try {
        println action()
    } catch (MissingMethodException | IllegalArgumentException e) {
        println "${e.class.simpleName} ${e.message.readLines().first()}"
    }
}

class Shape {
    def width = 2

    def area() { width * width }
    def scaled(factor, more = 0) { width * factor + more }
    def named(String prefix, Object... rest) { "$prefix$width ${rest.length}" }
    def kind(Object other) { 'Shape.kind(Object)' }
    def kind(String other) { 'Shape.kind(String)' }
    def pair(a, b) { "$a $b" }
    private secret() { 'Shape.secret' }
    def secrets(shapes) { shapes.collect(Shape.&secret) }
    static compared(Shape a, Shape b) { a.width <=> b.width }
    static only(int x) { "only $x" }
    static mixed(Shape shape) { "static mixed $shape" }
    def mixed() { 'mixed()' }
    def mixed(a, b) { "mixed($a, $b)" }
    static fallsBack(Shape shape) { shape.unknown() }
    def fallsBack() { 'fallsBack()' }
    static hides(x) { new Shape().unknown() }
    def fails() { unknown(1) }
    static wide(Object x) { 'static wide(Object)' }
    def wide(Shape x) { 'wide(Shape)' }
    def wide() { 'wide()' }
    String toString() { "Shape$width" }
}

class Square extends Shape {
    def area() { "square ${super.area()}" }
    def kind(Integer other) { 'Square.kind(Integer)' }
    def kind(Object other) { 'Square.kind(Object)' }
    def secret() { 'Square.secret' }
    def corners() { 4 }
    String toString() { "Square$width" }
}

interface Named {
    def label()
}

enum Color implements Named {
    RED, GREEN

    def label() { name().toLowerCase() }
}

def small = new Shape(width: 1)
def large = new Shape(width: 3)
def square = new Square(width: 2)
def shapes = [large, small, square]

println '-- collections'
println shapes.collect(Shape.&area)
println shapes.sort(false, Shape.&getWidth)
println shapes.sort(false, Shape.&compared)
println shapes.max(Shape.&getWidth)
println shapes.sum(Shape.&getWidth)
println shapes.groupBy(Shape.&getWidth)
println shapes.collectEntries { [(it.toString()): Shape.&area(it)] }
println Color.values().collect(Color.&label)
println Color.values().collect(Named.&label)
println Color.values().collect(Color.&ordinal)
println shapes.inject('') { text, shape -> text + Shape.&toString(shape) }

println '-- arguments'
attempt { Shape.&scaled(large, 2) }
attempt { Shape.&scaled(large, 2, 1) }
attempt { Shape.&named(large, 'w') }
attempt { Shape.&named(large, 'w', 1, 2) }
attempt { Shape.&pair(large, [1, 2]) }
attempt { Shape.&setWidth(small, 5); small.width }
attempt { Shape.&scaled.curry(large)(4) }
attempt { Shape.&scaled.rcurry(1)(large, 4) }
attempt { (Shape.&area >> { it + 1 })(large) }
attempt { java.util.function.Function area = Shape::area; area.apply(large) }

println '-- subclasses'
attempt { Shape.&area(square) }
attempt { Shape.&kind(square, 1) }
attempt { Shape.&kind(square, 'x') }
attempt { Square.&kind(square, 1) }
attempt { Shape.&secret(square) }
attempt { Square.&secret(square) }
attempt { large.secrets([large, square]) }
attempt { Shape.&corners(square) }
attempt { Square.&area(large) }

println '-- static methods'
attempt { Shape.&mixed(large) }
attempt { Shape.&mixed(large, 1, 2) }
attempt { Shape.&wide(large) }
attempt { Shape.&wide(1) }
attempt { Shape.&only(1) }
attempt { Shape.&only([1]) }
attempt { Shape.&only(large, 1) }
attempt { Shape.&fallsBack(large) }
attempt { Shape.&hides(1) }
attempt { Shape.&getName() }
attempt { Shape.&toString() }

println '-- missing methods'
attempt { Shape.&area() }
attempt { Shape.&area(null) }
attempt { Shape.&area('x') }
attempt { Shape.&area(large, 1) }
attempt { Shape.&area([large]) }
attempt { Shape.&unknown(large) }
attempt { Shape.&fails(large) }

println '-- added methods'
def early = Shape.&doubled
Shape.metaClass.doubled = { -> delegate.width * 2 }
def added = new Shape(width: 7)
attempt { early(added) }
attempt { Shape.&doubled(added) }
class Extras {
    static tripled(Shape shape) { shape.width * 3 }
}
use(Extras) {
    attempt { Shape.&tripled(added) }
}

class Loud {
    int size
    int area() { size * 2 }
    String toString() { println 'toString'; "Loud $size" }
}
println([new Loud(size: 1), new Loud(size: 2)].collect(Loud.&area))

println '-- library classes'
println(['a', 'bc'].collect(String.&toUpperCase))
println(['abc', 'd'].sort(String.&length))
println([[1, 2], [3]].collect(List.&size))
println([[1, 2], [3]].collect(Collection.&size))
println([a: 1, b: 0].sort(Map.Entry.&getValue))
println([a: 1].collect(Map.Entry.&getKey))
println([1, 2.5].collect(Number.&intValue))
println([large, 'x', 1].collect(Object.&toString))
println(['1', '2'].collect(Integer.&parseInt))
println Integer.&toString(5)
println([new IllegalStateException('m')].collect(Exception.&getMessage))

println '-- numbers of parameters'
println([Shape.&area, Shape.&scaled, Shape.&named, Shape.&mixed, Shape.&only, Shape.&getWidth,
    Shape.&doubled, Named.&label, Color.&label, Shape.&unknown]*.maximumNumberOfParameters)
println([Integer.&parseInt, Integer.&toString, String.&valueOf, String.&length, List.&size,
    Map.Entry.&getKey, Math.&max, Math.&abs, Runnable.&run]*.maximumNumberOfParameters)
