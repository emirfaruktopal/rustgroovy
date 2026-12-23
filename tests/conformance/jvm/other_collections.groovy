import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList

// Collections of other classes stay in the JVM, and Groovy adds its methods.
def queue = new LinkedList([3, 1, 2])
println queue
println "${queue} ${queue.size()} ${queue.class.name}"
println queue.collect { it * 2 }
println queue.toSorted() + queue.first() + queue[-1] + queue[1]
println queue.groupBy { it % 2 }
println queue.inject(0) { a, b -> a + b }
println queue[0..1]
println queue[7]
queue << 5
queue[0] = 9
queue.addFirst(0)
println queue
println queue == [0, 9, 1, 2, 5]
println([0, 9, 1, 2, 5] == queue)
println 9 in queue
println queue as Set
println queue*.toString()*.size()
def (first, second) = queue
println first + second

def seen = []
try {
    for (item in queue) {
        seen << item
        queue.removeLast()
    }
} catch (ConcurrentModificationException e) {
    println seen
}

def fixed = List.of('b', 'a')
println fixed.findAll { it > 'a' }
println fixed + 'c'
println fixed.join('-') + (fixed ? ' full' : ' empty')
println List.of() ? 'full' : 'empty'
try {
    fixed << 'c'
} catch (UnsupportedOperationException e) {
    println 'fixed'
}

def map = new ConcurrentHashMap([a: 1, b: 2])
map.c = 3
map['d'] = 4
map << [e: 5]
println map
println map.a + map['b'] + map.get('c')
println map.missing
println map.collect { key, value -> "$key$value" }
println map.find { it.value == 2 }.key
println map.any { key, value -> value > 4 }
println map*.value.sum()
println map == [a: 1, b: 2, c: 3, d: 4, e: 5]
println 'a' in map
for (entry in map) {
    if (entry.key == 'a') entry.value = 10
}
println map.values().toList()
println map.keySet().contains('z')
println new TreeMap(map)
println groovy.json.JsonOutput.toJson([map, fixed])

println Collections.unmodifiableCollection([1, 2]).collect { it + 1 }
println new CopyOnWriteArrayList([2, 1]).sum()
println new TreeSet(['b', 'a']).first()
println new ArrayDeque([1, 2]).pop()

// An iterator and an iterable of Java.
println fixed.iterator().collect { it.toUpperCase() }
println ServiceLoader.load(Runnable).collect { it }

// A class inside of an imported class, and a class where Java takes a type.
println Character.UnicodeScript.of(65)
println Map.Entry.simpleName
