// An object that gets a metaclass of its own copies what was added to its
// class until then, also if the object is older than those additions.
def attempt(Closure code) {
    try {
        println code()
    } catch (MissingMethodException | MissingPropertyException e) {
        println "${e.class.simpleName}: ${e.message.readLines().first()}"
    }
}

class Item {
    def label = 'field'
    def own() { 'own' }
    def own(int n) { "own $n" }
}

println '-- older objects'
def first = new Item()
def second = new Item()
Item.metaClass.f = { -> 'class f' }
attempt { first.f() }
first.metaClass.g = { -> 'object g' }
attempt { [first.f(), first.g()] }
attempt { second.f() }
attempt { second.g() }
Item.metaClass.h = { -> 'class h' }
attempt { first.h() }
attempt { new Item().h() }
second.metaClass.g = { -> 'second g' }
attempt { [second.f(), second.g(), second.h()] }
first.metaClass.other = { -> 'other' }
attempt { first.h() }

println '-- new objects'
def item = new Item()
item.metaClass.g = { -> 'object g' }
attempt { [item.f(), item.g(), item.h()] }
Item.metaClass.late = { -> 'late' }
attempt { item.late() }
Item.metaClass.f = { -> 'changed f' }
attempt { [item.f(), first.f(), new Item().f()] }

println '-- before any change of the class'
class Early { }
def early = new Early()
early.metaClass.g = { -> 'object g' }
Early.metaClass.f = { -> 'class f' }
attempt { early.f() }
early.metaClass.h = { -> 'object h' }
attempt { early.f() }
attempt { [early.g(), early.h()] }

println '-- overloads and own methods'
class Shape { def own() { 'own' }; def own(int n) { "own $n" } }
Shape.metaClass.f = { -> 'f' }
Shape.metaClass.f = { int n -> "f $n" }
Shape.metaClass.own = { -> 'class own' }
def shape = new Shape()
shape.metaClass.f = { String s -> "object f $s" }
attempt { [shape.f(), shape.f(1), shape.f('x')] }
shape.metaClass.f = { -> 'object f' }
attempt { [shape.f(), shape.f(1), new Shape().f()] }
attempt { [shape.own(), shape.own(1)] }

println '-- properties'
class Card { def y = 'field' }
def card = new Card()
def plain = new Card()
Card.metaClass.p = 'class p'
Card.metaClass.getQ = { -> 'class q' }
Card.metaClass.getY = { -> 'class y' }
Card.metaClass.setR = { v -> println "set r $v" }
card.metaClass.g = { -> 'g' }
attempt { [card.p, card.q, card.y] }
attempt { card.r = 1 }
card.p = 'mine'
Card.metaClass.p = 'changed p'
attempt { [card.p, new Card().p] }
attempt { plain.y }
attempt { plain.q }

println '-- static additions'
class Tool { def own = 'field' }
Tool.metaClass.static.f = { -> 'static f' }
Tool.metaClass.static.getSp = { -> 'static sp' }
Tool.metaClass.static.isBo = { -> true }
Tool.metaClass.static.getOwn = { -> 'static own' }
Tool.metaClass.static.setSw = { v -> println "set sw $v" }
attempt { new Tool().sp }
attempt { new Tool().own }
def tool = new Tool()
tool.metaClass.g = { -> 'g' }
attempt { [tool.f(), tool.sp, tool.own] }
attempt { tool.sw = 1 }
attempt { tool.bo }

println '-- superclasses'
class Base { }
class Derived extends Base { }
def derived = new Derived()
Base.metaClass.f = { -> 'base f' }
Derived.metaClass.d = { -> 'derived d' }
attempt { derived.d() }
derived.metaClass.g = { -> 'g' }
attempt { [derived.f(), derived.d(), derived.g()] }
Base.metaClass.later = { -> 'base later' }
Derived.metaClass.later = { -> 'derived later' }
attempt { [derived.later(), new Derived().later()] }
