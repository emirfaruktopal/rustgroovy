// The order of a `HashMap` depends on how many buckets it has, which depends on how
// it was made.
def numbered(int size) { (0..<size).collectEntries { ["k${it * 7}".toString(), it] } }

def show(value) { println "${value.getClass().simpleName} $value" }

def hash = new HashMap([zeta: 1, b: 2, alpha: 3])
show hash + [c: 1, yy: 2]
show hash + [:]
show hash + new TreeMap([q: 1, zeta: 9])
show([zeta: 1, b: 2] + hash)
hash += [q: 5]
show hash

for (size in [1, 3, 6, 12, 13, 24]) {
    def map = numbered(size)
    show new HashMap(map)
    show new HashMap() << map
    show new HashMap(map) + [x: 1]
    def filled = new HashMap()
    filled.putAll(map)
    show filled
    filled = new HashMap([x: 1])
    filled.putAll(map)
    show filled
    show new HashSet(map.keySet())
    show new HashSet(map.keySet()) + 'x'
    show map.keySet().toList().toSet() + ['x', 'yy']
    show new HashSet(map.keySet()) | ['x']
}

def original = new HashSet([3, 100, 17])
def larger = original + 33
larger << 50
show original
show larger
