// Groovy calls methodMissing, propertyMissing, get, set and invokeMethod when
// an object lacks a member, and getProperty and setProperty for every property.

class Recorder {
    def x = 1
    def calls = []

    def real() { 'real' }

    def methodMissing(String name, args) {
        calls << name
        "$name(${args.toList().join(', ')}) of ${args.length}"
    }

    def propertyMissing(String name) { "missing $name" }

    def propertyMissing(String name, value) { calls << "$name=$value" }

    def inside() { [foo(1), bar, this.baz, this.qux(2), x, this.x] }
}

def r = new Recorder()
println r.real()
println r.foo()
println r.foo(1, 'b', null)
println r.foo([1, 2])
println r.foo(key: 1, 2)
println r.x
println r.bar
r.bar = 5
r.x = 7
println r.x
println r.inside()
println r?.nothing()
println([r, r]*.spread(3))
println([r, r]*.prop)
println r.with { [zap(), zip] }
println r.calls
println r.findAll { it }.size()
println "${r.inGString()}"

class Generic {
    def x = 1
    def store = [:]
    def get(String name) { store[name] }
    void set(String name, value) { store[name] = value }
    def propertyMissing(String name) { 'never' }
}

def g = new Generic()
g.a = 'one'
g.x = 2
println([g.a, g.b, g.x, g.store])
println g['a']

class Everything {
    def x = 1
    def getProperty(String name) { "get $name" }
    void setProperty(String name, value) { println "set $name to $value" }
    def invokeMethod(String name, args) { "invoke $name ${args.toList()}" }
    def own() { 'own' }
    def inside() { [x, this.x, this.@x] }
}

def e = new Everything()
println e.x
println e.nothing
e.x = 5
e.y = 6
println e.@x
println e.own()
println e.nothing(1)
println e.inside()
println e.with { [other(2), x] }

class Both {
    def invokeMethod(String name, args) { 'invokeMethod' }
    def methodMissing(String name, args) { 'methodMissing' }
}
println new Both().anything()

class Base {
    def methodMissing(String name, args) { "Base sees $name" }
}
class Derived extends Base {
    def own() { 'own' }
}
println new Derived().nope()
println new Derived().own()

class Finder {
    def items = ['apple', 'avocado', 'banana']

    def methodMissing(String name, args) {
        if (name.startsWith('findBy')) {
            def prefix = name - 'findBy'
            return items.findAll { it.startsWith(prefix.toLowerCase()) }
        }
        throw new IllegalArgumentException("no method $name")
    }
}
def f = new Finder()
println f.findByA()
println f.findByB()
try {
    f.other()
} catch (IllegalArgumentException ex) {
    println ex.message
}

class Quiet {
    def methodMissing(String name, args) {}
    def propertyMissing(String name) { null }
}
println new Quiet().a
println new Quiet().b()

try {
    Recorder.nope()
} catch (MissingMethodException ex) {
    println ex.message.readLines()[0]
}
try {
    println Recorder.nope
} catch (MissingPropertyException ex) {
    println ex.message
}
