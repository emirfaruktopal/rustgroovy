import java.lang.constant.Constable

// Java types above classes that rustgroovy has as well.
def values = [
    list: [1], linked: [a: 1], hashed: new HashMap(a: 1), sorted: new TreeMap(a: 1),
    set: [1] as Set, keys: [a: 1].keySet(), sortedKeys: new TreeMap(a: 1).keySet(),
    values: [a: 1].values(), range: 1..3, letters: 'a'..'c', text: 'x', number: 1,
    fixed: [1].asImmutable(), lazy: [:].withDefault { 1 }, none: null,
]
values.each { name, value ->
    def found = []
    if (value instanceof SortedMap) found << 'SortedMap'
    if (value instanceof NavigableMap) found << 'NavigableMap'
    if (value instanceof SortedSet) found << 'SortedSet'
    if (value instanceof AbstractMap) found << 'AbstractMap'
    if (value instanceof AbstractList) found << 'AbstractList'
    if (value instanceof AbstractSet) found << 'AbstractSet'
    if (value instanceof AbstractCollection) found << 'AbstractCollection'
    if (value instanceof RandomAccess) found << 'RandomAccess'
    if (value instanceof Constable) found << 'Constable'
    println "$name: $found"
}

def sorted = new TreeMap(b: 1, a: 2)
println sorted !instanceof SortedMap
println sorted in SortedMap
println SortedMap.isInstance(sorted)
println TreeMap in SortedMap
println([sorted, [:], 1].grep(SortedMap))
switch (sorted) {
    case SortedSet: println 'set'; break
    case SortedMap: println 'map'; break
    default: println 'other'
}

// Script classes, also those that extend a class of Java.
class Broken extends RuntimeException {}
println new Broken() instanceof AbstractList
println this instanceof SortedMap

// Variables, casts, parameters and results.
SortedMap map = sorted
println map
println((SortedMap) sorted)
println((sorted as SortedMap).is(sorted))
Constable constant = 1
println constant
AbstractList items = 1..3
println items

class Holder {
    SortedMap map
    def other
    Holder() {}
    Holder(AbstractList other) { this.other = other }
}
println new Holder(map: sorted).map
println new Holder([1, 2]).other

SortedMap same(SortedMap map, int times = 1) { map }
println same(sorted)
println([sorted].collect { SortedMap it -> it.size() })
try {
    same([:])
} catch (MissingMethodException e) {
    println e.class.name
}
try {
    Constable wrong = new Object() { String toString() { 'object' } }
} catch (ClassCastException e) {
    println e.class.name
}

// Arrays and categories.
println(([sorted] as TreeMap[]) instanceof SortedMap[])
println(([1] as Integer[]) instanceof Constable[])
println(([1] as int[]) instanceof Constable[])
def maps = new SortedMap[1]
maps[0] = sorted
println maps
class Sorted {
    static last(SortedMap self) { self.keySet().toList().last() }
}
use(Sorted) {
    println sorted.last()
}
println Objects.toString([a: 1].keySet().getClass())
