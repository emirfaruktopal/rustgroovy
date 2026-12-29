// Private methods give way to those of a category with the same parameters, and
// closures in maps to all that accept the arguments. Static methods that a class
// declares do not if they are called on it, nor do private ones in the code of a trait.
class Extra {
    static same(Object self, int x) { 'category same' }
    static wide(Object self, int x) { 'category wide' }
    static closer(Object self, Object x) { 'category closer' }
    static none(Object self) { 'category none' }
    static optional(Object self, int x) { 'category optional' }
    static fixed(Object self, int x) { 'category fixed' }
    static text(Object self, int x) { 'category text' }
    static visible(Object self, int x) { 'category visible' }
    static getHidden(Object self) { 'category hidden' }
    static inTrait(Object self, int x) { 'category trait' }
    static ofScript(Object self, int x) { 'category script' }
    static pair(Object self, int x, int y) { "category pair $x $y" }
    static onList(List self, int x) { 'category list' }
}
class Box {
    private same(int x) { 'box same' }
    private wide(Object x) { 'box wide' }
    private closer(int x) { 'box closer' }
    private none() { 'box none' }
    private optional(int x, int y = 2) { "box optional $x $y" }
    private getHidden() { 'box hidden' }
    def visible(int x) { 'box visible' }
    private static fixed(int x) { 'box fixed' }
    static text(String x) { 'box text' }
    def inside() { [same(1), this.same(1), wide(1), closer(1), none(), visible(1)] }
    def nested() { [1].collect { [same(it), closer(it), fixed(it)] } }
    def optionals() { [optional(1), optional(1, 3)] }
    def reading() { [hidden, getHidden()] }
    def computed() { def name = 'same'; ["$name"(1), this."$name"(1)] }
    def fixedOnes() { [fixed(1), this.fixed(1), text(1)] }
    static fromStatic() { [fixed(1), text(1), [1].collect { fixed(it) }] }
}
class Special extends Box {
    def below() { same(1) }
}
trait Marked {
    private inTrait(int x) { 'trait' }
    def marked() { [inTrait(1), this.inTrait(1), [1].collect { inTrait(it) }] }
}
class Implementing implements Marked {}

private ofScript(int x) { 'own script' }
def through() { [ofScript(1), this.ofScript(1)] }

def show = { String label, Closure code ->
    try {
        println "$label: ${code()}"
    } catch (MissingMethodException e) {
        println "$label: missing"
    }
}
def count = { Object[] args -> "closure ${args.length}" }
def map = [same: count, pair: count, none: count, onList: count, other: count]

use(Extra) {
    show('private') { new Box().inside() }
    show('nested') { new Box().nested() }
    show('optional') { new Box().optionals() }
    show('getter') { new Box().reading() }
    show('computed name') { new Box().computed() }
    show('static') { new Box().fixedOnes() }
    show('from static') { Box.fromStatic() }
    show('on the class') { [Box.fixed(1), Box.text(1), Box.text('a')] }
    show('subclass') { [new Special().below(), new Special().inside()] }
    show('trait') { [new Implementing().marked(), new Implementing().inTrait(1)] }
    show('script') { [ofScript(1), through()] }
    show('map') { [map.same(1), map.none(), map.pair(1, 2)] }
    show('map with other arguments') { [map.same('a'), map.none(1), map.pair(1)] }
    show('map and lists') { [map.same([1]), map.pair([1, 2]), map.onList(1)] }
    show('map without a method') { [map.other(1), map.same.call(1)] }
    show('map in with') { map.with { [same(1), same('a'), other(1)] } }
    show('maps') { [map, map]*.same(1) }
}
show('after') { [new Box().inside(), through(), map.same(1)] }

LinkedHashMap.metaClass.same = { int x -> 'added same' }
LinkedHashMap.metaClass.pair = { int x, int y -> 'added pair' }
map = [same: count, pair: count]
show('added') { [map.same(1), map.same('a'), map.pair(1, 2), map.pair([1, 2]), map.pair(1)] }
