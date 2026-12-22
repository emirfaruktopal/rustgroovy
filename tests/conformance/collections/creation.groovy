def text = new StringBuilder()
text << 'a' << 1
println text
println new StringBuilder('abc').reverse()
println new StringBuffer("x${1}").append('y')
def list = [1, 2]
def copy = new ArrayList<Integer>(list)
copy << 3
println "$list $copy ${new ArrayList(10)}"
def map = new LinkedHashMap<String, Integer>([b: 1])
map.a = 2
println map
println new LinkedHashSet([3, 1, 3])
println new HashMap([zeta: 1, alpha: 2, mid: 3])
def names = new HashSet()
names << 'zeta' << 'alpha' << 'mid'
println names

def sorted = new TreeMap([b: 1, d: 2])
sorted.c = 3
sorted.put('a', 4)
sorted.b = 5
sorted.remove('d')
println sorted
println([y: 1, x: 2].sort().collectEntries { k, v -> [v, k] })
println([b: 1, a: 2].sort() + [aa: 3])
for (i in 9..1) sorted["k$i".toString()] = i
println sorted.keySet().join(' ')

def fixed = [a: 1].asImmutable()
println fixed + [b: 2]
[{ fixed.b = 2 }, { fixed.remove('a') }, { fixed << [c: 1] }, { fixed.clear() }, { fixed.keySet().remove('a') },
 { fixed.each { it.value = 2 } }].each { change ->
    try {
        change()
        println 'changed'
    } catch (UnsupportedOperationException e) {
        println "refused $fixed"
    }
}
println 'hello'.collectReplacements { char c -> c == 'l' ? 'L' : null }
