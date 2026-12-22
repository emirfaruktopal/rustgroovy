// A sorted map finds its keys with compareTo only, never with equals or hashCode.
class Version implements Comparable {
    int major
    String name

    int compareTo(other) { major <=> other.major }

    boolean equals(other) { name == other.name }

    int hashCode() { name.hashCode() }

    String toString() { name }
}

def first = new Version(major: 1, name: '1-beta')
def same = new Version(major: 1, name: '1-final')
def next = new Version(major: 2, name: '2')

def releases = [:]
releases[next] = 'c'
releases[first] = 'a'
releases[same] = 'b'
println releases
println releases.sort()
println new TreeMap(releases)
println releases.sort().size()

def prices = new TreeMap()
prices[2.50] = 'x'
prices[1.0] = 'y'
println prices[2.5]
println prices.containsKey(1.00)
println 1.00 in prices
println prices.keySet().contains(2.5)
println prices.getOrDefault(2.5, 'none')
println prices.putIfAbsent(2.5, 'new')
println prices.computeIfAbsent(1.00) { 'new' }
println prices.merge(1.00, 'z') { a, b -> a + b }
println prices.put(2.500, 'w')
println prices
println prices.remove(1.00)
println prices
println([(2.5): 1, (2.50): 2, (1.0): 3].sort())

println([(0.0d): 'zero', (-0.0d): 'minus', (Double.NaN): 'nan', (-1.0d): 'one'].sort())

for (action in [{ prices.get(null) }, { prices.containsKey(null) }, { prices.remove(null) }]) {
    try {
        println action()
    } catch (NullPointerException e) {
        println e
    }
}

def name = 'pear'
def stock = new TreeMap([fig: 1, pear: 2])
println stock["$name"]
println stock.containsKey("$name")
def counts = new TreeMap()
["$name", "${name}s", "$name"].each { counts[it] = (counts.get(it) ?: 0) + 1 }
println counts.size()

println(new TreeMap([(1.0): 1]) == [(1.00): 1])
println([(1.0): 1] == new TreeMap([(1.00): 1]))
println(new TreeMap([(1.0): 1]) == new TreeMap([(1.00): 1]))
println(new TreeMap([a: 1]) == [(1): 1])

def scores = new TreeMap([(1.0): 'a', (2.0): 'b', (3.0): 'c'])
println scores.keySet().removeAll([1.00, 7.0])
println scores

// Sorting tells 0.0 from -0.0, min and max do not.
println([0.0d, -0.0d].sort())
println([0.0d, -0.0d].min() + ' ' + [-0.0d, 0.0d].max())
println([0.0d, -0.0d].min { it } + ' ' + [-0.0d, 0.0d].max { it })
println([0.0d, Double.NaN, 1.0d].max())
println([0.0d, -0.0d, 0.0d].unique { it })
println([0.0d, -0.0d] - [-0.0d])
