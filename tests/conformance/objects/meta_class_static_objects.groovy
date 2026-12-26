// Adding to a metaclass runs the static initializers first. Objects that they make see what
// was added, such as the constants of an enum. Older objects do not.
enum Fresh { ONE, TWO; int n = 1; static { println 'constants' } }
enum Used { ONE }
enum Asked { ONE }
enum Valued { ONE }
enum WithBody { ONE { def g() { 1 } }, TWO }
enum Inside { ONE; def own() { f() } }
enum Itself { ONE; static { Itself.metaClass.g = { -> 'g' } } }
class Single { static instance = new Single() }
class UsedSingle { static instance = new UsedSingle() }
class Several { static list = [new Several(), new Several()]; static other = new Other() }
class Other { static instance = new Other() }
class Before { static made = new Before() }
class Calls {
    static made = new Calls()
    def result
    Calls() { result = attempt() }
    def attempt() { try { f() } catch (MissingMethodException e) { 'missing' } }
}
class Base { static made = new Base() }
class Below extends Base { static own = new Below(); static above = new Base() }

def check(String name, Closure code) {
    try {
        println "$name: ${code()}"
    } catch (MissingMethodException | MissingPropertyException e) {
        println "$name: missing"
    }
}

println 'start'
Fresh.metaClass.getAbc = { -> 'abc' }
println 'added'
Fresh.metaClass.next2 = { -> delegate.n + 1 }
check('enum') { [Fresh.ONE.abc, Fresh.TWO.Abc, Fresh.values()*.next2(), Fresh.ONE.next().abc] }

Used.ONE
Used.metaClass.f = { -> 'f' }
check('used enum') { Used.ONE.f() }
def meta = Asked.metaClass
Asked.ONE
meta.f = { -> 'f' }
check('metaclass read before use') { Asked.ONE.f() }

Valued.metaClass.val = 5
check('value') { Valued.ONE.val }
Valued.ONE.val = 6
check('own value') { Valued.ONE.val }
WithBody.metaClass.f = { -> 'f' }
check('with a body') { WithBody.values()*.f() }
Inside.metaClass.f = { -> 'f' }
check('own method') { Inside.ONE.own() }
Itself.metaClass.f = { -> 'f' }
check('added by itself') { [Itself.ONE.f(), Itself.ONE.g()] }

Single.metaClass.f = { -> 'f' }
check('static object') { Single.instance.f() }
UsedSingle.instance
UsedSingle.metaClass.f = { -> 'f' }
check('used static object') { UsedSingle.instance.f() }
check('new object') { new UsedSingle().f() }

Several.metaClass.f = { -> 'f' }
Other.metaClass.f = { -> 'other' }
check('several') { Several.list*.f() }
check('of another class') { Several.other.f() }
check('used by another class') { Other.instance.f() }

def before = new Before()
Before.metaClass.f = { -> 'f' }
check('older') { before.f() }
check('made with the older one') { Before.made.f() }

Calls.metaClass.f = { -> 'f' }
check('in a constructor') { Calls.made.result }
check('after the constructor') { Calls.made.f() }

Below.metaClass.f = { -> 'below' }
check('subclass') { Below.own.f() }
Base.metaClass.f = { -> 'base' }
check('superclass') { [Base.made, Below.above].collect { object -> try { object.f() } catch (MissingMethodException e) { 'missing' } } }
