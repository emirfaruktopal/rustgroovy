// What `metaClass.static` adds can also be called on objects.
def attempt = { Closure action ->
    try {
        println action()
    } catch (MissingMethodException | MissingPropertyException e) {
        println "${e.class.simpleName}: ${e.message.readLines().first()}"
    }
}

class Above {
    String name = 'object'
    def inside() { [added(), this.added(), [1].collect { added() }] }
}
class Below extends Above { }
def older = new Above()
Above.metaClass.static.added = { -> delegate instanceof Class ? 'class' : delegate.name }
Above.metaClass.static.twice = { int x -> x * 2 }
Above.metaClass.static.twice = { String x -> x + x }
Above.metaClass.static.count = { Object[] items -> items.length }
Above.metaClass.static.getFoo = { -> 'foo' }
Above.metaClass.static.setBar = { value -> println "bar is $value" }

println([Above.added(), Below.added(), new Above().added(), new Below(name: 'below').added()])
println([new Above().twice(2), new Above().twice('a'), new Above().count(), new Below().count(1, 2)])
println([new Above().inside(), new Below().inside()])
println([new Above().with { added() }, [new Above()]*.added(), new Above()."${'added'}"()])
attempt { new Above().twice([:]) }
attempt { older.added() }

// Only objects of subclasses use the accessors as properties.
println([new Above().getFoo(), new Below().getFoo(), new Below().foo])
attempt { new Above().foo }
attempt { new Above().bar = 1 }
attempt { new Above().bar }
attempt { new Above().Bar = 1 }
new Above().setBar(3)
new Below().bar = 4

// Of closures with the same parameters, objects use the one added last.
class First { }
First.metaClass.f = { -> 'of objects' }
First.metaClass.static.f = { -> 'static' }
class Second { }
Second.metaClass.static.f = { -> 'static' }
Second.metaClass.f = { -> 'of objects' }
Second.metaClass.f = { int x -> "of objects $x" }
Second.metaClass.static.f = { String x -> "static $x" }
println([new First().f(), First.f(), new Second().f(), Second.f(), new Second().f(1), new Second().f('a')])

// The members of a class come after what is added to it, and before what is
// added above it.
class Own {
    def f() { 'own' }
    static g() { 'own' }
    def go() { [f(), g()] }
}
Own.metaClass.static.f = { -> 'added' }
Own.metaClass.static.g = { -> 'added' }
println([new Own().f(), new Own().g(), new Own().go()])

class Base { }
class Sub extends Base {
    def x = 'own'
    def f() { 'own' }
    def g(int n) { 'own' }
    static h() { 'own' }
}
Base.metaClass.static.f = { -> 'above' }
Base.metaClass.static.g = { -> 'above' }
Base.metaClass.static.h = { -> 'above' }
Base.metaClass.static.getX = { -> 'above' }
Base.metaClass.static.setX = { value -> println "above $value" }
def sub = new Sub()
println([sub.f(), sub.g(), sub.g(1), sub.h(), sub.x, sub.getX()])
sub.x = 'changed'
println sub.x

class Fallback { def methodMissing(String name, args) { "missing $name" } }
Fallback.metaClass.static.f = { -> 'added' }
println([new Fallback().f(), new Fallback().g()])

enum Level { LOW, HIGH { } }
Level.metaClass.static.show = { -> "$delegate" }
println([Level.LOW.show(), Level.HIGH.show()])

interface Shape { }
class Ball implements Shape { }
Shape.metaClass.static.f = { -> 'of the interface' }
println new Ball().f()

String.metaClass.static.make = { -> "made of ${delegate.getClass().simpleName}" }
Number.metaClass.static.getHalf = { -> delegate / 2 }
println(['abc'.make(), 5.getHalf(), 5.half])
attempt { 'abc'.missing = 1 }
