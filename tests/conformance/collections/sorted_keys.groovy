def sorted = new TreeMap(b: 2, d: 4, a: 1, c: 3)
def keys = sorted.keySet()
def later = keys.findAll { it > 'a' }

def show(value) { println "${value.getClass().name} $value" }

show keys
show later
[keys.take(2), keys.drop(2), keys.tail(), keys.init(), keys.takeRight(1), keys - 'b', keys - ['b', 'c'],
 keys.takeWhile { it < 'c' }, keys.dropWhile { it < 'c' }, keys.intersect(['a', 'x']), keys.grep('a'),
 keys + 'aa', keys + ['x', 'ab'], keys | ['0'], keys & ['c'], keys.toUnique(), keys.flatten()].each { show it }
println keys.split { it > 'b' }

// A part keeps its order when something is added.
later << 'bb' << 'a'
println([later.add('b'), later.add('e'), later])
later.addAll(['z', 'aa'])
later.remove('c')
println later
println([later.first(), later.last(), later.contains('z'), later.size(), later[1]])
println later == (later.toList() as Set)
for (change in [{ later.add(null) }, { later.clear(); later.add(null) }]) {
    try {
        change()
    } catch (NullPointerException e) {
        println e.message
    }
}

println keys.sort().is(keys)
show keys.toSorted()
show keys.sort { a, b -> b <=> a }

class Version implements Comparable<Version> {
    int number
    int compareTo(Version other) { number <=> other.number }
    String toString() { "v$number" }
}

def versions = new TreeMap([(new Version(number: 3)): 'c', (new Version(number: 1)): 'a']).keySet()
println versions + new Version(number: 2) + new Version(number: 3)

for (map in [new HashMap(a: 1, b: 2), [a: 1, b: 2], new TreeMap(a: 1, b: 2)]) {
    [map.keySet(), map.values(), map.entrySet(), map.entrySet().first(), map.find { it.value == 2 },
     map.max { it.value }, map.iterator().next(), map.keySet().findAll { true },
     map.entrySet().findAll { true }].each { show it }
    println map.collect { it.getClass().simpleName }
    def entry = map.entrySet().first()
    entry.value = 5
    println([entry.key, entry.value, map])
}
show([b: 1, a: 2].sort().entrySet().first())
try {
    new HashMap(a: 1).entrySet().first().size()
} catch (MissingMethodException e) {
    println e.message.readLines().first()
}
