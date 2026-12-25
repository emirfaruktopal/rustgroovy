// getX() and isX() that metaClass.static adds read Name.x. What was added last is used.
class Empty {}
class Hiding extends Empty { static x = 'hiding' }
class Field { static x = 'field'; static final LIMIT = 1; static getY() { 'method' } }
interface Marked {}
enum Color { RED }

def check(String name, Closure code) {
    try {
        println "$name: ${code()}"
    } catch (MissingPropertyException e) {
        println "$name: no property"
    }
}

check('before') { Empty.x }
Empty.metaClass.static.getX = { -> 'get' }
check('get') { Empty.x }
check('variable') { def type = Empty; [type.x, type."${'x'}", "$type.x", [Empty, Hiding]*.x] }
check('object') { new Empty().x }
check('subclass') { Hiding.x }
Empty.metaClass.static.isX = { -> 'is' }
check('is') { Empty.x }
Empty.metaClass.getX = { -> 'of the object' }
check('both') { [Empty.x, new Empty().x] }

Empty.metaClass.static.getOne = { a -> 'one' }
check('one parameter') { Empty.one }
Empty.metaClass.static.getOptional = { int a = 1 -> "optional $a" }
check('optional') { Empty.optional }
Empty.metaClass.static.getSelf = { -> delegate.simpleName }
check('delegate') { Empty.self }
Empty.metaClass.static.getName = { -> 'renamed' }
check('name') { Empty.name }
Empty.metaClass.static.getURL = { -> 'capital' }
Empty.metaClass.static.getOther = { -> 'other' }
check('capital letters') { [Empty.URL, Empty.Other] }

Field.metaClass.static.getX = { -> 'added' }
Field.metaClass.static.getY = { -> 'added' }
Field.metaClass.static.getLIMIT = { -> 2 }
check('own members') { [Field.x, Field.y, Field.LIMIT] }
Field.x = 'changed'
check('changed') { Field.x }

Marked.metaClass.static.getX = { -> 'interface' }
check('interface') { Marked.x }
Color.metaClass.static.getX = { -> 'enum' }
check('enum') { [Color.x, Color.RED] }
Color.metaClass.static.getRed = { -> 'constant' }
check('constant') { Color.RED }
String.metaClass.static.getBlank2 = { -> 'library' }
check('library') { [String.blank2, Integer.MAX_VALUE] }

// Code of the class reads its own fields without a getter, but closures do not.
class Inside {
    static x = 1
    static getX() { 'method' }
    static values() { [x, this.x, Inside.x, "${Inside.x}", [0].collect { Inside.x }] }
    static change() { Inside.x += 1; Inside.x++; Inside.x }
    def ofObject() { Inside.x }
}
println([Inside.values(), Inside.change(), new Inside().ofObject(), Inside.x])
Inside.metaClass.static.getX = { -> 'added' }
println([Inside.values(), Inside.change(), new Inside().ofObject(), Inside.x])

// Changing the metaclass initializes the class.
class First { static { println 'first' } }
class Second extends First { static { println 'second' } }
println 'not yet'
Second.metaClass.static.getX = { -> 'value' }
println 'changed'
println Second.x
