// A getter that metaClass adds is also read as Abc, and makes a property that cannot be set.
class Plain {}
class Property { def abc = 'own' }
class Final { final abc = 'own'; def getOwn() { 1 } }
class OneSetter { void setAbc(int i) { println "one $i" } }
class Setters { void setAbc(int i) { println "int $i" }; void setAbc(String s) { println "text $s" } }
class Missing { def propertyMissing(String name) { "missing $name" }; def propertyMissing(String name, value) { println "set $name" } }
class Capital { def Abc = 'own' }
class Valued {}
class Settable {}
class Static { static x = 1; static getQ() { 1 } }
class Inside { def read() { Abc }; def write() { [1].each { abc = 2 } } }
class Outer { class Inner { def read() { Abc }; def write() { abc = 1 } } }
class Holder { def set(object) { object.with { abc = 1 } } }

def check(String name, Closure code) {
    try {
        println "$name: ${code()}"
    } catch (ReadOnlyPropertyException e) {
        println "$name: $e.message"
    } catch (MissingPropertyException e) {
        println "$name: ${e.message.readLines()[0]}"
    }
}

def types = [
    (Plain): { new Plain() }, (Property): { new Property() }, (Final): { new Final() },
    (OneSetter): { new OneSetter() }, (Setters): { new Setters() },
    (Missing): { new Missing() }, (Capital): { new Capital() },
]
types.each { type, make ->
    type.metaClass.getAbc = { -> 'added' }
    check("$type.simpleName abc") { make().abc }
    check("$type.simpleName Abc") { make().Abc }
    check("$type.simpleName abc =") { make().abc = 5 }
}
check('no other spelling') { new Plain().ABC }
check('Abc =') { new Plain().Abc = 1 }
check('named argument') { new Plain(abc: 1) }
check('+=') { new Plain().abc += 1 }
check('spread') { [new Plain()]*.Abc }

Valued.metaClass.val = 7
Valued.metaClass.getURL = { -> 'url' }
Valued.metaClass.isOn = { -> true }
def valued = new Valued()
println([valued.Val, valued.On, valued.URL])
valued.val = 8
println([valued.val, valued.Val])
check('uRL') { valued.uRL }
check('Val =') { valued.Val = 9 }
check('on =') { valued.on = false }

Settable.metaClass.setAbc = { value -> println "added $value" }
check('setter abc =') { new Settable().abc = 1 }
check('setter Abc =') { new Settable().Abc = 1 }

Static.metaClass.static.getX = { -> 'added' }
Static.metaClass.static.getZ = { -> 'z' }
Static.metaClass.static.getQ = { -> 'q' }
check('static x =') { Static.x = 2 }
check('static z =') { Static.z = 2 }
check('static Z =') { Static.Z = 2 }
check('static q =') { Static.q = 2 }

def one = new Holder()
one.metaClass.getAbc = { -> 'one' }
check('one object') { one.Abc }
check('one object =') { one.abc = 1 }

Inside.metaClass.getAbc = { -> 'inside' }
Outer.metaClass.getAbc = { -> 'outer' }
println new Inside().read()
check('inside =') { new Inside().write() }
def inner = new Outer.Inner(new Outer())
println inner.read()
check('inner =') { inner.write() }

// A closure tries the next object if the first one cannot be set.
check('with') { new Holder().set(new Plain()) }
new Plain().with { abc = 'variable' }
new Final().with { own = 'other variable' }
println([abc, own])

String.metaClass.getFoo = { -> 'foo' }
String.metaClass.getBytes = { -> 'bytes' }
Integer.metaClass.static.getFoo = { -> 'static foo' }
HashMap.metaClass.getAbc = { -> 'map' }
println(['a'.Foo, 'a'.Bytes])
check('foo =') { 'a'.foo = 1 }
check('bytes =') { 'a'.bytes = 1 }
check('Integer.foo =') { Integer.foo = 1 }
def map = new HashMap([Abc: 1])
println map.Abc
check('map =') { map.abc = 1 }
map.Abc = 2
println map
