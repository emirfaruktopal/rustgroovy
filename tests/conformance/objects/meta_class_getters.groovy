// isX() that metaClass adds reads x, as getX() does. What was added last is used.
class Flag { Boolean x = true }
class Empty {}
class Own { boolean isX() { false } }
class Named { def x() { x }; def ofThis() { this.x } }
class Below extends Empty {}

def check(String name, Closure code) {
    try {
        println "$name: ${code()}"
    } catch (MissingPropertyException e) {
        println "$name: no property"
    }
}

def flag = new Flag()
flag.metaClass.isX = { -> 'added' }
println([flag.x, flag.isX(), flag.getX(), flag['x'], flag."${'x'}", flag.with { x }, [flag]*.x])
flag.x = false
println([flag.x, flag.getX()])
println new Flag().x

Own.metaClass.isX = { 'it is allowed' }
println new Own().x
Named.metaClass.isX = { -> 'named' }
println([new Named().x(), new Named().ofThis()])

def before = new Empty()
Empty.metaClass.isX = { -> 'is' }
check('before') { before.x }
check('is') { new Empty().x }
check('subclass') { new Below().x }
Empty.metaClass.getX = { -> 'get' }
check('get after is') { new Empty().x }
Empty.metaClass.isX = { -> 'is again' }
check('is after get') { new Empty().x }
Empty.metaClass.x = 'value'
check('value after is') { new Empty().x }
Empty.metaClass.getX = { -> 'get again' }
check('get after value') { new Empty().x }

def single = new Empty()
single.metaClass.isX = { -> 'single' }
check('object') { single.x }

// Only closures without required parameters are getters.
Empty.metaClass.isOne = { a -> 'one' }
check('one parameter') { new Empty().one }
Empty.metaClass.getOther = { a -> 'other' }
check('one parameter of get') { new Empty().other }
Empty.metaClass.isMany = { Object... a -> 'many' }
check('many') { new Empty().many }
Empty.metaClass.isOptional = { int a = 1 -> "optional $a" }
check('optional') { new Empty().optional }
Empty.metaClass.isTwice = { -> 'none' }
Empty.metaClass.isTwice = { int a -> 'number' }
check('two methods') { new Empty().twice }
Empty.metaClass.isURL = { -> 'capital' }
check('capital letters') { new Empty().URL }

String.metaClass.isShort = { -> delegate.size() < 3 }
println(['ab', 'abc']*.short)
Object.metaClass.isAnything = { -> delegate.toString() }
println([1.anything, 'a'.anything])
