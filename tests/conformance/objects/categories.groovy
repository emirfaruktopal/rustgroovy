// While the closure of use() runs, the static methods of category classes
// act as methods of the values that their first parameter takes.
class Texts {
    static String shout(String self) { self + '!' }
    static String shout(String self, int times) { self + '!' * times }
    static def size(String self) { 99 }
    static def getLoud(String self) { self + '!!' }
}
class Numbers {
    static def twice(Integer self) { self * 2 }
    static def deep(Integer self) { self.twice() + 1 }
    static def kind(Object self) { 'object' }
    static def kind(Number self) { 'number' }
    static def kind(Integer self) { 'integer' }
}
class Questions {
    static String shout(String self) { self + '?' }
}
class Box {
    def size = 1
    def show() { 'own show' }
    def inner() { show() }
}
class Small extends Box {}
class Boxes {
    static def show(Box self) { 'category show' }
    static def bigger(Box self, by = 10) { self.size + by }
    static def getSize(Box self) { 'category size' }
    static void setLabel(Box self, label) { println "label $label" }
    static def make(Class self) { "make ${self.simpleName}" }
}
class Runner {
    def go() { use(Numbers) { [1, 2].collect { it.deep() } } }
    static def fromStatic() { use(Numbers) { 3.twice() } }
}

def check = { String label, Closure code ->
    try {
        println "$label: ${code()}"
    } catch (MissingMethodException | MissingPropertyException | IllegalArgumentException e) {
        println "$label: ${e.class.simpleName}"
    }
}

def result = use(Texts) {
    println(['hi'.shout(), 'hi'.shout(3), 'abc'.size(), 'x'.loud, "${'in'.shout()}"])
    use(Questions) { println 'nested'.shout() }
    println 'back'.shout()
    'result of the closure'
}
println result
check('after use', { 'hi'.shout() })
use(Texts, Questions) { println 'last wins'.shout() }
use([Questions, Texts]) { println 'list'.shout() }

use(Numbers) {
    println([1.kind(), 1L.kind(), 'a'.kind(), 4.deep()])
}
use(Boxes) {
    def box = new Box()
    println([box.show(), box.inner(), new Small().show(), box.bigger(), box.bigger(1)])
    println box.size
    box.label = 'set'
    println Box.make()
}

def later = { -> 'called later'.shout() }
use(Texts) { println later() }
check('outside again', { later() })
try {
    use(Texts) { throw new IllegalStateException('thrown') }
} catch (IllegalStateException e) {
    println e.message
}
check('after a throw', { 'x'.shout() })
def escaped = null
use(Texts) { escaped = { -> 'escaped'.shout() } }
check('escaped closure', { escaped() })

println new Runner().go()
println Runner.fromStatic()
check('not a class', { use(5) { 1 } })
check('no closure', { use(Texts) })
