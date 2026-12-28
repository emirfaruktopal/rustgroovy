// The methods of all categories in use, of the class, of metaClass and of
// Groovy with the same name compete. The closest to the arguments is called.
class Above {
    def shared(int a) { 'own shared' }
    def wide(Object a) { 'own wide' }
    def text(String a) { 'own text' }
    def number(Object a) { 'own number' }
}
class Item extends Above {
    def same(int a) { 'own same' }
    def far(long a) { 'own far' }
    def none() { 'own none' }
    def other(int a) { 'own other' }
    def getName() { 'own name' }
}
class First {
    static pick(Item self, Object x) { 'first Object' }
    static turn(Item self, int x) { 'first int' }
    static same2(Item self, int x) { 'first same' }
    static kind(Item self, String x) { 'first String' }
    static level(Above self, int x) { 'first Above' }
    static part(Object self, int x) { 'first Object int' }
    static empty(Item self, Integer x) { 'first Integer' }
}
class Second {
    static pick(Item self, int x) { 'second int' }
    static turn(Item self, Object x) { 'second Object' }
    static same2(Item self, int x) { 'second same' }
    static kind(Item self, Integer x) { 'second Integer' }
    static level(Item self, int x) { 'second Item' }
    static part(Item self, Object x) { 'second Item Object' }
    static empty(Item self, Long x) { 'second Long' }
}
class Rivals {
    static same(Item self, int x) { 'category same' }
    static far(Item self, int x) { 'category far' }
    static none(Object self) { 'category none' }
    static other(Item self, String x) { 'category other' }
    static shared(Above self, int x) { 'category shared' }
    static wide(Object self, String x) { 'category wide' }
    static text(Item self, Integer x) { 'category text' }
    static number(Object self, int x) { 'category number' }
    static getName(Object self) { 'category name' }
    static take(String self, Object x) { 'category take' }
    static substring(String self, long x) { 'category substring' }
    static split(String self, Object x) { 'category split' }
    static center(String self, Object x) { 'category center' }
    static join(List self, Object x) { 'category join' }
    static each(List self, Object x) { 'category each' }
    static padLeft(String self, int x) { 'category padLeft' }
}
class Extra {
    static f(Item self, int x) { 'category f' }
    static g(Item self, long x) { 'category g' }
    static h(Object self, int x) { 'category h' }
    static i(Above self, int x) { 'category i' }
    static j(Item self, int x) { 'category j' }
}

def item = new Item()
def both = {
    println([item.pick(1), item.pick('x'), item.turn(1), item.turn('x'), item.same2(1)])
    println([item.kind(1), item.kind('x'), item.level(1), item.part(1), item.empty(null)])
}
use(First, Second, both)
use(Second, First, both)
use(First) { use(Second, both) }
use(Second) { use(First, both) }

use(Rivals) {
    println([item.same(1), item.far(1), item.far(1L), item.none()])
    println([item.other(1), item.other('x'), item.shared(1), item.wide(1), item.wide('x')])
    println([item.text(null), item.number(1), item.number('x'), item.name, item.getName()])
    println(['abc'.take(2), 'abc'.take('x'), 'abc'.substring(1), 'abc'.substring(1L)])
    println(['a b'.split(' '), 'a'.center(3), 'a'.center('x'), 'a'.padLeft(3)])
    println([[1, 2].join('-'), [1, 2].join(1), [1].each { }, [1].each(5)])
}

Item.metaClass.f = { Object x -> 'added f' }
Item.metaClass.g = { int x -> 'added g' }
Item.metaClass.h = { int x -> 'added h' }
Above.metaClass.i = { int x -> 'added i' }
Item.metaClass.j = { int x -> 'added j' }
item = new Item()
use(Extra) {
    println([item.f(1), item.f('x'), item.g(1), item.h(1), item.i(1), item.j(1)])
}
println([item.f(1), item.i(1), item.j(1)])
