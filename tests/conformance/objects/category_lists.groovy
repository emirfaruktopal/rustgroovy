// The items of a single list can be the arguments of a method of a category.
class Point {
    def own(int a, int b) { "own $a $b" }
    def any(Object a) { "own any $a" }
    def near(int a, int b) { "own near" }
    def one(int a) { "own one" }
    def inner() { pair([1, 2]) }
    def viaThis() { this.pair([1, 2]) }
    def viaClosure() { { -> pair([1, 2]) }() }
    def methodMissing(String name, args) { "missing $name $args" }
}
class Plain { }
class Lists {
    static pair(Point self, int x, int y) { "pair $x $y" }
    static single(Point self, int x) { "single $x" }
    static nothing(Point self) { 'nothing' }
    static listed(Point self, List x) { "listed $x" }
    static listed(Point self, int x, int y) { "two $x $y" }
    static any(Point self, int x, int y) { 'category any' }
    static near(Point self, long x, long y) { 'category near' }
    static one(Point self, int x, int y) { 'category one' }
    static maybe(Point self, int x, int y = 7) { "maybe $x $y" }
    static objects(Point self, x, y) { "objects $x $y" }
    static mixed(Point self, String x, long y) { "mixed $x $y" }
    static many(Point self, int... x) { "many ${x.length}" }
    static pair(Plain self, int x, int y) { "plain $x $y" }
    static text(String self, int x, int y) { "text $self $x $y" }
    static whole(Integer self, int x, int y) { self + x + y }
    static items(List self, int x, int y) { "items $self $x $y" }
    static entries(Map self, int x, int y) { "entries $self $x $y" }
    static all(Object self, int x, int y) { "all $x $y" }
    static take(String self, int x, int y) { "take $x $y" }
    static contains(List self, int x, int y) { 'category contains' }
}

def check = { String label, Closure code ->
    try {
        println "$label: ${code()}"
    } catch (MissingMethodException e) {
        println "$label: missing"
    } catch (IllegalArgumentException e) {
        println "$label: ${e.message}"
    }
}

def point = new Point()
def plain = new Plain()
use(Lists) {
    check('pair') { point.pair([1, 2]) }
    check('variable') { def list = [3, 4]; point.pair(list) + list }
    check('range') { point.pair(1..2) }
    check('safe') { point?.pair([1, 2]) }
    check('computed name') { def name = 'pair'; point."$name"([1, 2]) }
    check('spread') { [point, plain]*.pair([1, 2]) }
    check('reference') { def pair = point.&pair; pair([1, 2]) }
    check('with') { point.with { pair([1, 2]) } }
    check('inside') { [point.inner(), point.viaThis(), point.viaClosure()] }
    check('single') { point.single([1]) }
    check('nothing') { point.nothing([]) }
    check('takes the list') { point.listed([1, 2]) }
    check('default value') { [point.maybe([1]), point.maybe([1, 2])] }
    check('null item') { point.objects([null, 2]) }
    check('nested') { point.objects([[1, 2], 3]) }
    check('mixed') { point.mixed(['x', 1]) }

    check('own') { point.own([1, 2]) }
    check('own takes the list') { point.any([1, 2]) }
    check('own fits better') { point.near([1, 2]) }
    check('own does not fit') { point.one([1, 2]) }
    check('methodMissing') { point.pair([1, 2, 3]) }

    check('text') { ['q'.text([1, 2]), "q${1}".text([1, 2])] }
    check('whole') { 5.whole([1, 2]) }
    check('items') { [9].items([1, 2]) }
    check('entries') { [a: 1].entries([1, 2]) }
    check('all') { ['a'.all([1, 2]), 5.all([1, 2]), plain.all([1, 2])] }
    check('script') { [all([1, 2]), this.all([1, 2])] }
    check('library name') { 'abc'.take([1, 2]) }
    check('library takes the list') { [1].contains([1, 2]) }

    check('too many') { plain.pair([1, 2, 3]) }
    check('too few') { plain.pair([1]) }
    check('two lists') { plain.pair([1, 2], [3]) }
    check('decimal') { plain.pair([1.5, 2]) }
    check('null for int') { plain.pair([null, 2]) }
    check('array') { plain.pair([1, 2] as int[]) }
    check('not converted') { point.mixed(["x${1}", 1]) }
    check('not collected') { point.many([1, 2]) }
    check('class') { Plain.all([1, 2]) }
}
check('outside') { plain.pair([1, 2]) }

class Added { }
class Both {
    static f(Added self, int x, int y) { 'category f' }
    static g(Added self, long x, long y) { 'category g' }
    static h(Added self, int x, int y) { 'category h' }
}
Added.metaClass.f = { long x, long y -> 'added f' }
Added.metaClass.g = { int x, int y -> 'added g' }
Added.metaClass.h = { int x -> 'added h' }
use(Both) {
    def added = new Added()
    println([added.f([1, 2]), added.g([1, 2]), added.h([1, 2]), added.h([1])])
}
