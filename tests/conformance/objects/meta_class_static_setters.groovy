// setX() that metaClass.static adds sets Name.x. What was added last is used.
class Empty {}
class Hiding extends Empty { static x = 'hiding' }
class OwnSetter extends Empty { static setX(value) { println "own setter: $value" } }
class Field { static x = 'field'; static int number = 1 }
class Method { static setX(value) { println "method: $value" } }
interface Marked {}
enum Color { RED }

def check(String name, Closure code) {
    try {
        println "$name: ${code()}"
    } catch (MissingPropertyException | ClassCastException e) {
        println "$name: ${e.class.simpleName}"
    }
}

check('before') { Empty.x = 1 }
Empty.metaClass.static.setX = { value -> println "set $value on $delegate.simpleName" }
check('set') { Empty.x = 1 }
check('null') { Empty.x = null }
check('variable') { def type = Empty; type.x = 2; type."${'x'}" = 3 }
check('call') { Empty.setX(4) }
check('object') { new Empty().x = 5 }
check('read') { Empty.x }
check('subclass') { Hiding.x = 6; OwnSetter.x = 7; Hiding.x }

// The setter replaces the field and the method of the class.
Field.metaClass.static.setX = { value -> println "set $value" }
Field.metaClass.static.setNumber = { value -> println "set $value" }
check('field') { Field.x = 'new'; Field.x }
check('typed field') { Field.number = 'new'; Field.number }
check('object with field') { new Field().x = 'object'; Field.x }
check('change') { Field.number += 4; Field.number++; Field.number }
Method.metaClass.static.setX = { value -> println "set $value" }
check('method') { Method.x = 1 }

// The value is converted to the parameter of the setter that was added last.
Empty.metaClass.static.setX = { int value -> println "int $value" }
check('int') { Empty.x = 3L; Empty.x = 2.5; Empty.x = 'a' }
check('int null') { Empty.x = null }
Empty.metaClass.static.setX = { String value -> println "text $value" }
check('text') { Empty.x = 3; Empty.x = "${1 + 1}"; Empty.x = null }
Empty.metaClass.static.setX = { List value -> println "list $value" }
check('list') { Empty.x = [1, 2]; Empty.x = 3 }

// Only closures that take one value are setters.
Empty.metaClass.static.setNone = { -> println 'none' }
check('none') { Empty.none = 1 }
Empty.metaClass.static.setTwo = { a, b -> println 'two' }
check('two') { Empty.two = 1 }
Empty.metaClass.static.setOptional = { int a, b = 2 -> println "$a $b" }
check('optional') { Empty.optional = 1L }
Empty.metaClass.static.setMany = { Object... all -> println "many $all" }
check('many') { Empty.many = 1 }
Empty.metaClass.static.setImplicit = { println "it $it" }
check('implicit') { Empty.implicit = 1 }

def held = 1
Empty.metaClass.static.getHeld = { -> held }
Empty.metaClass.static.setHeld = { value -> held = value }
Empty.held += 4
Empty.held++
println([Empty.held, held])

Empty.metaClass.setOnObject = { value -> println "object $value" }
check('of the object') { new Empty().onObject = 1; Empty.onObject = 2 }
Empty.metaClass.static.setURL = { value -> println "capital $value" }
Empty.metaClass.static.setOther = { value -> println "other $value" }
check('capital letters') { Empty.URL = 1; Empty.other = 2; Empty.Other = 3 }
Marked.metaClass.static.setX = { value -> println "interface $value" }
Color.metaClass.static.setX = { value -> println "enum $value" }
String.metaClass.static.setExtra = { value -> println "library $value" }
Marked.x = 1
Color.x = 2
String.extra = 3

// Code of the class sets its own fields without a setter, but closures do not.
class Inside {
    static x = 0
    static values() { Inside.x = 1; [0].each { Inside.x = 2 }; [0].each { x = 3 }; x }
}
Inside.metaClass.static.setX = { value -> println "set $value" }
println Inside.values()
