interface Named {}
interface Other {}
interface Special extends Named {}
trait Marked {}
class Base implements Named {}
class Lower extends Base {}
class Both extends Base implements Other {}
class Deep implements Special {}
class Tagged implements Marked {}
enum Color implements Named {
    RED, BLUE { int code() { 2 } }
    int code() { 1 }
}
class Broken extends RuntimeException {}
record Point(int x) {}

def values = [
    base: new Base(), lower: new Lower(), both: new Both(), deep: new Deep(), tagged: new Tagged(),
    red: Color.RED, blue: Color.BLUE, broken: new Broken(), anonymous: new Object() {},
    point: new Point(1), string: "${1}", closure: { 1 }, script: this,
    json: new groovy.json.JsonBuilder(), text: 'x', number: 1, list: [], map: [:], range: 1..2,
    library: new RuntimeException(), none: null,
]
values.each { name, value ->
    println "$name ${value instanceof GroovyObject} ${GroovyObject.isInstance(value)} ${value in GroovyObject}"
}
println Base in GroovyObject
println Named in GroovyObject
println Marked in GroovyObject

def object(GroovyObject o) { 'GroovyObject' }
def object(Object o) { 'Object' }
values.each { name, value -> println "$name ${object(value)}" }

// Each class up to the one that names an interface is a step, like in Groovy.
def compared(GroovyObject o) { 'GroovyObject' }
def compared(Comparable o) { 'Comparable' }
println([values.red, values.blue, values.string, 1].collect { compared(it) })
def other(Named o) { 'Named' }
def other(Other o) { 'Other' }
println other(values.both)
def special(GroovyObject o) { 'GroovyObject' }
def special(Named o) { 'Named' }
println special(values.deep)
def script(GroovyObject o) { 'GroovyObject' }
def script(Script o) { 'Script' }
println script(this)
def only(Script o) { 'Script' }
def only(Object o) { 'Object' }
println only(this)
def runs(GroovyObject o) { 'GroovyObject' }
def runs(Runnable o) { 'Runnable' }
println runs { 1 }
def text(GroovyObject o) { 'GroovyObject' }
def text(String o) { 'String' }
println text("${1}") + text('x')

GroovyObject object = "${1}"
println object
println((GroovyObject) values.base == values.base)
println((this as GroovyObject).is(this))
try {
    GroovyObject wrong = 'x'
} catch (ClassCastException e) {
    println e.message
}
