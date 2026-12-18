// Overriding, super, interfaces, abstract classes and anonymous classes.
interface Shape {
    double area()
    default String describe() { "${getClass().simpleName} with area ${area()}" }
}
abstract class Named implements Shape {
    abstract String name()
    String toString() { name() }
}
class Square extends Named {
    double side
    double area() { side * side }
    String name() { 'square' }
}
class Circle extends Named {
    double r
    double area() { 3 * r * r }
    String name() { 'circle' }
    String describe() { 'round: ' + super.describe() }
}
def shapes = [new Square(side: 2), new Circle(r: 1)]
println shapes
shapes.each { println it.describe() }
println shapes.sum { it.area() }
println shapes.every { it instanceof Shape }

def anonymous = new Shape() { double area() { 1.5 } }
println anonymous.area()
println anonymous.class.name

class Greeter {
    def greet(String s) { 'String' }
    def greet(Integer i) { 'Integer' }
    def greet(Object o) { 'Object' }
}
def g = new Greeter()
println([g.greet('x'), g.greet(1), g.greet(1.5), g.greet(null)])

class A {
    private p = 'A.p'
    def q() { 'A.q' }
    def show() { [p, q()] }
}
class B extends A {
    private p = 'B.p'
    def q() { 'B.q' }
}
println new B().show()

class V implements Comparable<V> {
    int n
    int compareTo(V o) { n <=> o.n }
    String toString() { "V$n" }
}
def vs = [new V(n: 3), new V(n: 1), new V(n: 2)]
println vs.sort()
println vs.max()
println new V(n: 1) == new V(n: 1)
println new V(n: 1).equals(new V(n: 1))
