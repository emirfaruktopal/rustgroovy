// The code of a class uses its own private methods before those of a subclass
// with the same name, if they accept the arguments. Names in closures, `*.` and
// calls that Groovy makes itself find those of the subclass.
class Base {
    private one(int x) { 'base one' }
    private wide(Object x) { 'base wide' }
    private narrow(int x) { 'base narrow' }
    private several(int x) { 'base int' }
    private several(String x) { 'base String' }
    private optional(int x, int y = 2) { "base optional $x $y" }
    private rest(Object... x) { "base rest ${x.length}" }
    private alone(int x) { 'base alone' }
    private getName() { 'base name' }
    private boolean isReady() { true }
    private static fixed(int x) { 'base fixed' }
    private plus(int x) { 'base plus' }
    private getAt(int x) { 'base getAt' }
    private void putAt(int x, value) { println 'base putAt' }
    private negative() { 'base negative' }

    def plain() { [one(1), this.one(1), alone(1), one([1])] }
    def wider() { [wide(1), wide('a')] }
    def narrower() { [narrow(1), narrow('a')] }
    def overloaded() { [several(1), several('a'), several(1L)] }
    def defaults() { [optional(1), optional(1, 3), rest(), rest(1), rest(1, 2)] }
    def closures() { [[1].collect { one(it) }, [1].collect { this.one(it) }, [1].collect { alone(it) }] }
    def with() { this.with { [one(1), it.one(1)] } }
    def spread() { [[this]*.one(1), [this]*.name, [this].name] }
    def computed() { def name = 'one'; ["$name"(1), this."$name"(1)] }
    def pointer() { def code = this.&one; [code(1), [1].collect(code)] }
    def later() { [{ -> one(1) }, { -> this.one(1) }] }
    def properties() { [name, this.name, "$name", ready, [1].collect { name }, [1].collect { this.name }] }
    def named() { def name = 'name'; [this."$name", this.getName()] }
    def operators() { this[1] = 2; [this + 1, this[1], -this] }
    def fixedOnes() { [fixed(1), this.fixed(1), [1].collect { fixed(it) }] }
    static fromStatic() { fixed(1) }
    def other(Base other) { [other.one(1), other?.one(1), other.name] }
}
class Sub extends Base {
    def one(int x) { 'sub one' }
    def wide(int x) { 'sub wide' }
    def narrow(String x) { 'sub narrow' }
    def several(int x) { 'sub int' }
    def several(String x) { 'sub String' }
    def several(long x) { 'sub long' }
    def optional(int x) { 'sub optional' }
    def rest(int x) { 'sub rest' }
    def rest() { 'sub rest' }
    def getName() { 'sub name' }
    boolean isReady() { false }
    static fixed(int x) { 'sub fixed' }
    def plus(int x) { 'sub plus' }
    def getAt(int x) { 'sub getAt' }
    void putAt(int x, value) { println 'sub putAt' }
    def negative() { 'sub negative' }
    def own() { [one(1), several('a'), rest(), name, ready, this + 1, this[1]] }
}
class Low extends Sub {
    def one(int x) { 'low one' }
    private hidden(int x) { 'low hidden' }
    def lowest() { [one(1), hidden(1)] }
}
class Fielded extends Base {
    def name = 'field'
}
class Stranger {
    def call(Base other) { [other.one(1), other.name] }
}
class Extra {
    static one(Object self, int x) { 'category one' }
    static wide(Object self, int x) { 'category wide' }
    static narrow(Object self, Object x) { 'category narrow' }
}

def show = { String label, Closure code ->
    try {
        println "$label: ${code()}"
    } catch (MissingMethodException e) {
        println "$label: missing"
    }
}
for (object in [new Base(), new Sub(), new Low()]) {
    println object.class.name
    for (name in ['plain', 'wider', 'narrower', 'overloaded', 'defaults', 'closures', 'with', 'spread',
                  'computed', 'pointer', 'properties', 'named', 'operators', 'fixedOnes', 'fromStatic']) {
        show(name) { object."$name"() }
    }
    show('later') { object.later()*.call() }
    show('other') { new Base().other(object) }
}
show('field') { [new Fielded().properties(), new Fielded().named(), new Fielded().plain()] }
show('own') { new Sub().own() }
show('lowest') { new Low().lowest() }
show('stranger') { new Stranger().call(new Sub()) }
show('from outside') { [new Sub().one(1), new Sub().several('a'), new Sub().name] }
use(Extra) {
    show('category') { [new Sub().plain(), new Sub().wider(), new Sub().narrower(), new Sub().properties()] }
}

def added = new Sub()
added.metaClass.one = { int x -> 'added one' }
added.metaClass.getName = { -> 'added name' }
show('added') { [added.plain(), added.closures(), added.properties(), added.one(1)] }
def other = new Sub()
other.metaClass.unrelated = { -> }
show('unrelated') { [other.properties(), new Sub().properties(), other.plain()] }
