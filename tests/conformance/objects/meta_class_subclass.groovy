// The code of a class uses the declared methods and setters of an object of a
// subclass before those that metaClass added to it. Names in closures, `*.` and
// other classes find the added ones.
class Shape {
    def log = []

    def name() { 'shape' }
    def wide(Object x) { 'declared wide' }
    def narrow(int x) { 'declared narrow' }
    def optional(int x, int y = 2) { "declared $x $y" }
    def pair(int x, int y) { "declared pair $x $y" }
    def replaced() { 'shape replaced' }
    static fixed(int x) { "declared fixed $x" }
    def getCode() { 'declared code' }
    void setSize(x) { log.add("declared size $x") }

    def label() { "<${name()}> ${this.name()} ${"name"()}" }
    def closures() { [1].collect { [name(), this.name()] } }
    def spread() { [this]*.name() }
    def of(Shape other) { [other.name(), other?.name(), other.with { name() }] }
    def fitting() { [wide(1), narrow(1), narrow('a'), optional(1), optional(1, 3), pair([4, 5])] }
    def others() { [replaced(), fixed(1), onlyAdded(1), onlySubclass()] }
    def codes() { [code, getCode()] }
    def library() { [is(this), with { 5 }] }
    def method() { this.&name }
    def write() {
        size = 1
        this.size = 2
        [3].each { size = it }
        [4].each { this.size = it }
        this."${'size'}" = 5
        log
    }
}

class Circle extends Shape {
    def replaced() { 'circle replaced' }
    def onlySubclass() { 'circle only' }
    def own() { [name(), wide(1), replaced()] }
}

class Small extends Circle { }

class Other {
    def of(Shape shape) { shape.name() }
}

def change = { meta ->
    meta.name = { -> 'added' }
    meta.wide = { int x -> 'added wide' }
    meta.narrow = { Object x -> 'added narrow' }
    meta.optional = { int x -> 'added optional' }
    meta.pair = { int x, int y -> 'added pair' }
    meta.replaced = { -> 'added replaced' }
    meta.fixed = { int x -> 'added fixed' }
    meta.getCode = { -> 'added code' }
    meta.setSize = { x -> delegate.log.add("added size $x") }
    meta.onlyAdded = { int x -> 'only added' }
    meta.onlySubclass = { -> 'added only' }
    meta.is = { Object x -> 'added is' }
}

def show = { shape ->
    println shape.label()
    println shape.closures()
    println shape.spread()
    println shape.of(shape)
    println shape.fitting()
    println shape.others()
    println shape.codes()
    println shape.library()
    println shape.own()
    println shape.write()
    println([shape.name(), shape.wide(1), shape.replaced(), shape.code, new Other().of(shape)])
}

println '-- class'
change(Small.metaClass)
show(new Small())

println '-- object'
def circle = new Circle()
change(circle.metaClass)
show(circle)
println new Circle().label()

println '-- category'
class Names {
    static name(Shape self) { 'category' }
    static narrow(Shape self, Object x) { 'category narrow' }
}
use(Names) {
    println circle.label()
    println circle.fitting()
}

interface Named {
    default title() { "title ${name()}" }
    default name() { 'interface' }
}

class Book implements Named { }

Book.metaClass.name = { -> 'added book' }
println new Book().title()
