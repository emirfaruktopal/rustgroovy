// Categories can have methods for closures. The code of a closure finds them
// before those of its owner and delegate, but not those for any object.
class Box {
    def take(Object a) { 'own take' }
    def each2() { [1, 2].collect { number(it) } }
    def taking() { [1].collect { take(it) } }
    def asking() { [1].collect { who() } }
    def pass() { def code = { 3 }; code.result() }
    static fromStatic() { [1].collect { number(it) } }
    def methodMissing(String name, args) { "missing $name" }
}
class Closures {
    static result(Closure self) { "result ${self()}" }
    static twice(Closure self) { { -> self() * 2 } }
    static both(Closure self, Closure other) { "${self()} and ${other()}" }
    static number(Closure self, int x) { "number $x" }
    static take(Closure self, int x) { 'category take' }
    static text(Closure self, String x) { "text $x" }
    static wide(Closure self, long x) { "wide $x" }
    static pair(Closure self, int x, int y) { "pair $x $y" }
    static script(Closure self, int x) { 'category script' }
    static variable(Closure self, int x) { 'category variable' }
    static size(Closure self) { 'category size' }
    static println(Closure self, int x) { "category println $x" }
    static getLabel(Closure self) { 'label' }
    static curry(Closure self, int a, int b, int c) { 'category curry' }
    static run(Closure self, int x) { 'category run' }
    static kind(Closure self, int x) { 'closure' }
    static kind(Object self, int x) { 'object' }
    static task(Runnable self) { "task ${self instanceof Closure}" }
    static who(Object self) {
        self instanceof Closure ? 'closure' : self instanceof Script ? 'script' : self.class.simpleName
    }
}

def script(int x) { 'own script' }
variable = { int x -> 'own variable' }

def check = { String label, Closure code ->
    try {
        println "$label: ${code()}"
    } catch (MissingMethodException e) {
        println "$label: missing"
    } catch (MissingPropertyException e) {
        println "$label: no property"
    }
}

def code = { 1 }
def box = new Box()
use(Closures) {
    check('result') { [code.result(), { -> 5 }.result(), code?.result()] }
    check('twice') { code.twice()() }
    check('both') { code.both { 2 } }
    check('spread') { [code, code]*.result() }
    check('computed name') { def name = 'result'; code."$name"() }
    check('composed') { (code >> { it + 1 }).result() }
    check('curried') { ({ x, y -> x + y }).curry(1, 2).result() }
    check('method closure') { 'abc'.&length.result() }
    check('in a class') { box.pass() }
    check('getter') { code.getLabel() }
    check('no property') { code.label }
    check('names of closures') { [code.curry(1, 2, 3), code.run(1), code.call()] }
    check('before the script') { [code.script(1), code.variable(1), code.kind(1)] }
    check('object') { [code.who(), box.who(), this.who()] }
    check('no list') { code.pair([1, 2]) }
    check('other arguments') { code.number('x') }

    check('inside') { [number(1), text('a'), wide(2), pair(1, 2), size(), println(3)] }
    check('inside before the script') { [script(1), variable(1), kind(1), task()] }
    check('inside object') { who() }
    check('inside computed name') { def name = 'who'; "$name"() }
    check('inside nested') { [1].collect { [it].collect { number(it) } } }
    check('inside text') { "${number(1)} ${-> number(2)}" }
    check('inside other arguments') { number('x') }
    check('inside with') { box.with { [take(1), take('a'), who(), number(1), other()] } }
    check('inside list') { [1, 2].with { size() } }
    check('inside a class') { [box.each2(), box.taking(), box.asking(), Box.fromStatic()] }
    for (strategy in [Closure.OWNER_ONLY, Closure.DELEGATE_FIRST, Closure.DELEGATE_ONLY]) {
        def inner = { [number(1), who()] }
        inner.delegate = box
        inner.resolveStrategy = strategy
        println inner()
    }
    def self = { [number(1), who()] }
    self.resolveStrategy = Closure.TO_SELF
    println self()
}
check('outside') { code.result() }
def later = { number(1) }
check('later') { use(Closures) { later() } }
check('after') { later() }
