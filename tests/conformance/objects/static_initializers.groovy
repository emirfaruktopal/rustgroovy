// Static initializers run when a static field or method is used or an object is made, but not
// when only the class is, for example for its name.
class Named { static { println '  Named' }; static x = 1; def own = 2; def inst() { 3 } }
class Field { static { println '  Field' }; static x = 1 }
class Written { static { println '  Written' }; static x = 1; static y = 5 }
class Called { static { println '  Called' }; static f(int i) { i } }
class Getter { static { println '  Getter' }; static getP() { 'p' }; static void setP(value) { println "  set $value" } }
class Setter { static { println '  Setter' }; static void setP(value) { println "  set $value" } }
class Kept { static { println '  Kept' }; static code = { 'closure' } }
class Referred { static { println '  Referred' }; static f() { 'f' } }
class Made { static { println '  Made' } }
class Outside { static { println '  Outside' }; static class Nested { static y = 2 } }
class Helper { static { println '  Helper' }; static twice(String text) { text * 2 } }
class Above { static { println '  Above' }; static x = 1; static f() { 'f' }; static getP() { 'p' } }
class Below extends Above { static { println '  Below' }; static y = 2 }
class Above2 { static { println '  Above2' }; static x = 1 }
class Below2 extends Above2 { static { println '  Below2' } }
interface Constants { def FIVE = { println '  Constants'; 5 }() }
class Using implements Constants { static { println '  Using' } }
trait Shared { static f() { 'shared' } }
class Sharing implements Shared { static { println '  Sharing' } }
enum Level { LOW, HIGH; static { println '  Level' } }
enum Parsed { LOW, HIGH; static { println '  Parsed' } }
enum Added { LOW; static { println '  Added' } }

def check(String name, Closure code) {
    try {
        println "$name: ${code()}"
    } catch (MissingMethodException | MissingPropertyException e) {
        println "$name: missing"
    }
}
def nameOf(type) { type.name }

check('name') { [Named.name, Named.simpleName, Named.Name, Named.getSimpleName(), Named?.name, nameOf(Named)] }
check('text') { [Named.toString(), "$Named", Named.class, [Named]*.name] }
check('compared') { [Named == Field, 1 instanceof Named, 1 in Named, Named.isInstance(1), (Named) null] }
check('missing') { Named.nothing }
check('missing =') { Named.nothing = 1 }
check('missing()') { Named.nothing() }
check('own') { Named.own }
check('own =') { Named.own = 1 }
check('inst()') { Named.inst() }
check('x') { Named.x }

check('field') { Field.x }
check('written') { Written.x = [3]; [Written.x, Written.y] }
check('wrong arguments') { Called.f('a', 'b') }
check('called') { Called.f({ println '  argument'; 1 }()) }
check('getter') { Getter.p }
check('setter') { Setter.p = 2 }
check('closure') { Kept.code() }
def referred = Referred.&f
println 'before the call'
check('referred') { referred() }
check('made') { new Made() != null }
check('nested') { Outside.Nested.y }
check('category') { use(Helper) { 1 } }
check('category method') { use(Helper) { 'ab'.twice() } }

check('superclass f') { Below.f() }
check('superclass p') { Below.p }
check('superclass x') { Below.x }
check('subclass') { Below.y }
check('superclass x =') { Below2.x = 4 }
check('new subclass') { new Below2() != null }
check('constant') { Using.FIVE }
check('trait') { Sharing.f() }

check('enum') { Level.simpleName }
check('values') { Level.values()*.name() }
check('parsed') { Parsed.valueOf('LOW') }
println Added.name
Added.metaClass.f = { -> 'f' }
check('added after the name') { Added.LOW.f() }
