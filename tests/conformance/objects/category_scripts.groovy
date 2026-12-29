// Methods of the script compete with those of categories. The one that fits the
// arguments best wins, and the one of the script if both have the same parameters.
class Texts {
    static closer(Object self, String x) { 'category closer' }
    static wider(Object self, Object x) { 'category wider' }
    static same(Object self, int x) { 'category same' }
    static sameScript(Script self, int x) { 'category same' }
    static none(Object self) { 'category none' }
    static forScript(Script self, String x) { 'category for scripts' }
    static number(Object self, Number x) { 'category number' }
    static pair(Object self, int x, int y) { "category pair $x $y" }
    static list(Object self, List x) { 'category list' }
    static many(Object self, int... x) { "category many ${x.length}" }
    static variable(Object self, int x) { 'category variable' }
    static self(Object self, String x) { self instanceof Script }
    static println(Script self, String x) { 'category println' }
    static print(Object self, String x) { 'category print' }
}
class Others {
    static closer(Object self, String x) { 'other closer' }
    static wider(Object self, Integer x) { 'other wider' }
}
class Box {
    def closer(Object x) { 'box closer' }
    def inside() { closer('a') }
}

def closer(Object x) { 'script closer' }
def wider(String x) { 'script wider' }
def same(int x) { 'script same' }
def sameScript(int x) { 'script same' }
def none() { 'script none' }
def forScript(Object x) { 'script for scripts' }
def number(int x) { 'script number' }
def pair(List x) { 'script pair' }
def list(int x, int y) { 'script list' }
def many(int x) { 'script many' }
def self(Object x) { 'script self' }
def optional(int x, int y = 2) { "script optional $x $y" }
def through() { [closer('a'), this.closer('a'), [1].collect { closer('a') }] }
def printing() { [println('a'), print('a')] }
def count(int n) { n == 0 ? closer('a') : count(n - 1) }
variable = { int x -> 'script variable' }

def results = []
def check = { String label, Closure code ->
    try {
        results << "$label: ${code()}"
    } catch (MissingMethodException e) {
        results << "$label: missing"
    }
}

use(Texts) {
    check('closer') { [closer('a'), closer("${1}"), closer(1), closer(null)] }
    check('wider') { [wider('a'), wider(1)] }
    check('same') { [same(1), sameScript(1), none(), this.same(1)] }
    check('for scripts') { [forScript('a'), forScript(1)] }
    check('number') { [number(1), number(1.5)] }
    check('lists') { [pair(1, 2), pair([1, 2]), list(1, 2), list([1, 2])] }
    check('many') { [many(1), many(1, 2)] }
    check('variable') { [variable(1), this.variable(1)] }
    check('self') { [self('a'), self(1)] }
    check('optional') { [optional(1), optional(1, 3)] }
    check('through methods') { through() }
    check('this') { [this.closer('a'), this.closer(1)] }
    check('computed name') { def name = 'closer'; ["$name"('a'), this."$name"('a')] }
    check('reference') { ['a', 1].collect(this.&closer) }
    check('nested') { [1].collect { [2].collect { closer('a') } } }
    check('delegate') { [new Box().with { closer('a') }, 'text'.with { closer('a') }] }
    check('object') { [new Box().closer('a'), new Box().inside(), new Box().closer(1)] }
    check('recursion') { count(50) }
    check('missing') { same('a') }
    check('printing') { [println('a'), print('a')] }
    check('printing in methods') { printing() }
    check('printing nothing') { println() }
    use(Others) {
        check('two categories') { [closer('a'), wider(1), wider('a'), wider(1.5)] }
    }
    check('one again') { closer('a') }
}
use(Others, Texts) {
    check('other order') { closer('a') }
}
check('after') { [closer('a'), variable(1)] }

results.each { println it }
