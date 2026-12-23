import java.util.concurrent.atomic.AtomicReference

// Both sides see what the other one changes.
def list = [3, 1, 2]
def holder = new AtomicReference(list)
Collections.addAll(list, 5, 'x')
println list
list.remove(4)
list << 4
println holder.get().is(list)
println holder.toString()
Collections.sort(list)
println list
Collections.swap(list, 0, 4)
println list
list[0] = 9
println Objects.toString(list)
Collections.fill(list, 0)
println list

def part = [1, 2, 3]
try {
    for (item in part) Collections.addAll(part, item)
} catch (ConcurrentModificationException e) {
    println e
}
println part

// Maps keep the order of Java, also after it changed them.
def map = new HashMap([:])
def mapHolder = new AtomicReference(map)
40.times { map["key$it".toString()] = it }
println mapHolder.toString()
map.remove('key7')
map.key100 = 100
println map
println mapHolder.toString()
def set = new HashSet()
Collections.addAll(set, 'one', 'two', 'three', 'four', 100, 17, 33)
println set
set << 'five'
println Objects.toString(set)
println Objects.toString(new TreeMap([b: 1, a: [2, [c: null]]]))
println Collections.max([a: 1, c: 3, b: 2].keySet().toList())

// Nested and equal, but not the same.
def inner = []
def outer = new AtomicReference([inner, [inner], (Object) inner])
inner << 1
println outer.toString()
println outer.get()[0].is(inner)
def self = []
self << self
println new AtomicReference(self).get()[0].is(self)

// Lists that only Java makes.
def fixed = Arrays.asList(1, 2, 3)
fixed[0] = 7
println fixed
println fixed.class
println Objects.hash(fixed)
