// The same name is looked up again from other places and with other arguments.
class Base {
    private String secret() { 'base' }
    String reveal() { secret() }
    static String kind() { 'static' }
    String both(int n) { "int $n" }
    String both(String s) { "text $s" }
    String only(String s) { "only $s" }
}
class Child extends Base {
    private String secret() { 'child' }
    String revealChild() { secret() }
    String only(String s) { 'child ' + super.only(s) }
}
class Loud {
    String toString() { 'loud' }
    boolean equals(Object other) { other instanceof Loud }
    int hashCode() { 7 }
}

def attempt(Closure code) {
    try { code() } catch (MissingMethodException e) { 'missing' }
}

2.times {
    def base = new Base(), child = new Child()
    println([base.reveal(), child.reveal(), child.revealChild()])
    println([Base.kind(), base.kind(), Child.kind()])
    println([base.both(1), base.both('a'), child.both(2), child.both("${3}")])
    println([base.only('x'), child.only('y'), base.only(null)])
    println([attempt { base.only(1) }, attempt { base.only() }, attempt { Base.only('z') }])
    println([new Loud().toString(), new Loud() == new Loud(), new Loud().hashCode()])
}

def one(String s) { "one $s" }
def two(long n) { "two $n ${n.class.simpleName}" }
2.times {
    println([one('a'), one(null), one((String) null), one("${1}")])
    println([two(1), two(2L), attempt { two('x') }, attempt { one(5) }])
}

def child = new Child()
def before = child.both(1)
Child.metaClass.both = { int n -> "added $n" }
println([before, new Child().both(1), new Base().both(1)])

println([Integer.MIN_VALUE % -1, -7 % 3, 7 % -3, 7L % 3, Integer.MAX_VALUE + 1L, 2 * Long.MAX_VALUE])
int top = Integer.MAX_VALUE
println([top++, top, --top])
try { println 1 % 0 } catch (ArithmeticException e) { println e.message }

def counts = [a: 1].withDefault { it.size() }
counts["${'b' * 2}"] += 1
counts.c = counts['c'] + counts['a']
println counts
try { [a: 1].asImmutable()['a'] = 2 } catch (UnsupportedOperationException e) { println 'immutable' }
println([1, 2, 3].collect { [n: it]['n'] })
