// If no method takes a single list, its items are the arguments, also for
// methods that metaClass added. Groovy converts them there.
def attempt(Closure code) {
    try {
        println code()
    } catch (MissingMethodException e) {
        println "${e.class.simpleName}: ${e.message.readLines().first()}"
    }
}

class Item {
    def own(int a) { "own $a" }
    def both(Integer a, Object b) { "own both $a $b" }
    def closer(int a, int b) { "own closer $a $b" }
    def replaced(int a) { "own replaced $a" }
    def inside() { [f([1, 2]), this.f([3, 4]), [5].collect { f([it, it]) }] }
}
Item.metaClass.f = { int x, int y -> "f $x $y" }
def item = new Item()

println '-- arguments'
def z = 2
attempt { item.f([1, 2]) }
attempt { item.f(1..2) }
attempt { item.f([1, 2, 3].subList(0, 2)) }
attempt { item.f([1, 2].asImmutable()) }
attempt { item.f([1]) }
attempt { item.f([1, 2, 3]) }
attempt { item.f([]) }
attempt { item.f(['a', 'b']) }
attempt { item.f([1, null]) }
attempt { item.f([[1, 2]]) }
attempt { item.f([1, 2], 3) }
attempt { item.f([a: 1, b: 2]) }
attempt { item.f(null) }
int[] ints = [1, 2]
attempt { item.f(ints) }

println '-- parameters'
Item.metaClass.none = { -> 'none' }
Item.metaClass.any = { x -> "any $x" }
Item.metaClass.implicit = { "implicit $it" }
Item.metaClass.list = { List x -> "list $x" }
Item.metaClass.text = { int x, String y -> "text $x $y" }
Item.metaClass.rest = { int x, String... y -> "rest $x ${y.toList()}" }
Item.metaClass.preset = { int x, int y = 5 -> "preset $x $y" }
Item.metaClass.wide = { long x, double y -> "wide $x ${x.class.simpleName} $y ${y.class.simpleName}" }
attempt { item.none([]) }
attempt { item.none([1]) }
attempt { item.any([1, 2]) }
attempt { item.implicit([1, 2]) }
attempt { item.list([1, 2]) }
attempt { item.text([1, 'a']) }
attempt { item.text([1, "a$z"]) }
attempt { item.text(['a', 1]) }
attempt { item.rest([1]) }
attempt { item.rest([1, 'a', 'b']) }
attempt { item.preset([1]) }
attempt { item.preset([1, 2]) }
attempt { item.wide([1, 2]) }

println '-- several methods'
Item.metaClass.own = { int x, int y -> "added own $x $y" }
Item.metaClass.both = { int x, int y -> "added both $x $y" }
Item.metaClass.closer = { x, y -> "added closer $x $y" }
Item.metaClass.replaced = { int x -> "added replaced $x" }
Item.metaClass.many = { int x, int y -> "ints $x $y" }
Item.metaClass.many = { String x, String y -> "strings $x $y" }
Item.metaClass.taken = { int x, int y -> "taken ints $x $y" }
Item.metaClass.taken = { Object x -> "taken object $x" }
attempt { item.own([1]) }
attempt { item.own([1, 2]) }
attempt { item.both([1, 2]) }
attempt { item.both([1, 'a']) }
attempt { item.closer([1, 2]) }
attempt { item.closer(['a', 'b']) }
attempt { item.replaced([1]) }
attempt { item.many([1, 2]) }
attempt { item.many(['a', 'b']) }
attempt { item.taken([1, 2]) }

println '-- ways to call'
def name = 'f'
attempt { item."$name"([1, 2]) }
attempt { item?.f([1, 2]) }
attempt { [item]*.f([1, 2]) }
attempt { item.with { f([1, 2]) } }
attempt { item.inside() }
def reference = item.&f
attempt { reference([1, 2]) }
Item.metaClass.product = { int n, int result -> n < 2 ? result : delegate.product([n - 1, result * n]) }
attempt { item.product([5, 1]) }

println '-- objects, static methods and methodMissing'
def single = new Item()
single.metaClass.g = { int x, int y -> "g $x $y" }
attempt { single.g([1, 2]) }
attempt { single.f([1, 2]) }
attempt { item.g([1, 2]) }
Item.metaClass.static.st = { int x, int y -> "st $x $y" }
attempt { item.st([1, 2]) }
attempt { Item.st([1, 2]) }
class Missing { def methodMissing(String name, args) { "missing $name $args" } }
Missing.metaClass.f = { int x, int y -> "f $x $y" }
attempt { new Missing().f([1, 2]) }
attempt { new Missing().f([1]) }
enum Level { LOW }
Level.metaClass.f = { int x, int y -> "$delegate $x $y" }
attempt { Level.LOW.f([1, 2]) }

println '-- library classes'
String.metaClass.f = { int x, int y -> "$delegate $x $y" }
Integer.metaClass.f = { int x, int y -> "$delegate $x $y" }
ArrayList.metaClass.f = { int x, int y -> "$delegate $x $y" }
attempt { 'a'.f([1, 2]) }
attempt { "a$z".f([1, 2]) }
attempt { 'a'.f([1]) }
attempt { 3.f([1, 2]) }
attempt { [3].f([1, 2]) }
