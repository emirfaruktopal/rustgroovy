// A method that metaClass added replaces one with the same parameters, and
// competes with all others. The one that is closest to the arguments wins.
def attempt(Closure code) {
    try {
        println code()
    } catch (MissingMethodException e) {
        println "${e.class.simpleName}: ${e.message.readLines().first()}"
    }
}

class Item {
    def narrow(int a) { "own $a" }
    def wide(Object a) { "own $a" }
    def same(int a) { "own $a" }
    def text(String a) { "own $a" }
    def boxed(Integer a) { "own $a" }
    def two(int a, int b) { "own $a $b" }
    def several(int a) { "own int $a" }
    def several(String a) { "own string $a" }
    def preset(int a, int b = 5) { "own $a $b" }
    def rest(int... a) { "own ${a.toList()}" }
    def none() { 'own none' }
    def block(Closure c) { "own ${c()}" }
    def map(Map m) { "own $m" }
    private hidden(int a) { "own $a" }
    static fixed(int a) { "own $a" }
    static open(Object a) { "own $a" }
    def inside() { [narrow(1), this.narrow(1), wide(1), hidden(1), fixed(1), [1].collect { narrow(it) }] }
}
Item.metaClass.narrow = { Object x -> "added $x" }
Item.metaClass.wide = { int x -> "added $x" }
Item.metaClass.same = { int x -> "added $x" }
Item.metaClass.text = { x -> "added $x" }
Item.metaClass.boxed = { int x -> "added $x" }
Item.metaClass.two = { x, y -> "added $x $y" }
Item.metaClass.several = { x -> "added $x" }
Item.metaClass.preset = { x -> "added $x" }
Item.metaClass.rest = { x -> "added $x" }
Item.metaClass.none = { x -> "added $x" }
Item.metaClass.block = { Object x -> "added" }
Item.metaClass.map = { Object x -> "added $x" }
Item.metaClass.hidden = { x -> "added $x" }
Item.metaClass.fixed = { x -> "added $x" }
Item.metaClass.static.open = { int x -> "added $x" }
def item = new Item()
def z = 1

println '-- the closest one'
attempt { item.narrow(1) }
attempt { item.narrow(1L) }
attempt { item.narrow((byte) 1) }
attempt { item.narrow('a') }
attempt { item.wide(1) }
attempt { item.wide('a') }
attempt { item.same(1) }
attempt { item.text('a') }
attempt { item.text("a$z") }
attempt { item.text(1) }
attempt { item.boxed(1) }
attempt { item.two(1, 2) }
attempt { item.two('a', 2) }
attempt { item.several(1) }
attempt { item.several('a') }
attempt { item.several(1.5) }
attempt { item.preset(1) }
attempt { item.preset('a') }
attempt { item.preset(1, 2) }
attempt { item.rest() }
attempt { item.rest(1) }
attempt { item.rest(1, 2) }
attempt { item.none() }
attempt { item.none(1) }
attempt { item.block { 1 } }
attempt { item.map(a: 1) }

println '-- null'
class Nulls {
    def a(String x) { 'own' }
    def b(Integer x) { 'own' }
    def c(Object x) { 'own' }
    def d(int x) { 'own' }
}
Nulls.metaClass.a = { Integer x -> 'added' }
Nulls.metaClass.b = { String x -> 'added' }
Nulls.metaClass.c = { String x -> 'added' }
Nulls.metaClass.d = { Object x -> 'added' }
attempt { ['a', 'b', 'c', 'd'].collect { new Nulls()."$it"(null) } }

println '-- ways to call'
attempt { item.inside() }
attempt { item.with { narrow(1) } }
def reference = item.&narrow
attempt { reference(1) }
attempt { [item]*.narrow(1) }
attempt { item.hidden(1) }

println '-- static methods'
attempt { Item.fixed(1) }
attempt { item.fixed(1) }
attempt { Item.open(1) }
attempt { Item.open('a') }

println '-- superclasses and single objects'
class Base { def f(int a) { "base $a" } }
class Derived extends Base { }
class Closer extends Base { def f(String a) { "closer $a" } }
Derived.metaClass.f = { Object x -> "added $x" }
Closer.metaClass.f = { Object x -> "added $x" }
attempt { [new Derived().f(1), new Derived().f('a')] }
attempt { [new Closer().f(1), new Closer().f('a'), new Closer().f(1.5)] }
def base = new Base()
base.metaClass.f = { Object x -> "added $x" }
attempt { [base.f(1), base.f('a'), new Base().f(1)] }

println '-- methods of Groovy and Java'
String.metaClass.substring = { Object x -> "added $x" }
String.metaClass.take = { Object x -> "added $x" }
String.metaClass.center = { int x -> "added $x" }
String.metaClass.toUpperCase = { -> 'added' }
ArrayList.metaClass.collect = { Object x -> 'added' }
ArrayList.metaClass.join = { x -> "added $x" }
ArrayList.metaClass.first = { -> 'added' }
Item.metaClass.with = { Object x -> 'added' }
Item.metaClass.println = { Object x -> "added $x" }
attempt { ['abc'.substring(1), 'abc'.substring('a'), 'abc'.substring(1, 2)] }
attempt { ["ab$z".take(1), 'abc'.take('a')] }
attempt { ['a'.center(3), 'a'.toUpperCase()] }
attempt { [1, 2].collect { it * 2 } }
attempt { [1, 2].join('-') }
attempt { [[1, 2].join(3), [1, 2].first()] }
attempt { [item.with { 5 }, item.with(5)] }
attempt { item.println('a') }

println '-- setters'
class Card {
    def setNarrow(int a) { println "own $a" }
    def setWide(Object a) { println "own $a" }
}
Card.metaClass.setNarrow = { Object x -> println "added $x" }
Card.metaClass.setWide = { int x -> println "added $x" }
def card = new Card()
card.narrow = 1
card.wide = 1
card.setNarrow(1)
card.setWide('a')
