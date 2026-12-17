def key = 'dynamic'
def map = [a: 1, 'b c': 2, (key): 3, 4: 'four']
println map
println([map.a, map['b c'], map.dynamic, map[4], map.missing, map.get('a'), map.get('new', [])])
map.z = 26
map['y'] = 25
map << [x: 24]
println map
println map.remove('new')
println map.keySet()
println map.values()
println map.collect { k, v -> "$k=$v" }
println map.findAll { it.value instanceof Integer }
println map.find { k, v -> v == 26 }
println map.collectEntries { k, v -> [(v): k] }
println map.any { k, v -> v == 'four' }
println map.groupBy { it.value.getClass().name }
println([b: 1, a: 2].sort())
println([b: 1, a: 2].sort { it.value })
println([b: 1, a: 2].sort { x, y -> y.value <=> x.value })
println([a: 1, b: 2].min { it.value })
println([a: 1] + [b: 2, a: 3])
println([a: 1, b: 2] - [a: 1])
println([a: 1, b: 2] == [b: 2, a: 1])
println([a: 1, b: 2].subMap(['a', 'c']))
println([a: [b: [c: 1]]].a.b.c)
def counts = [:].withDefault { it * 2 }
println "${counts[3]} ${counts.size()} $counts"
def words = 'the cat and the dog and the bird'.split(' ').countBy { it }
println words
def entry = [k: 'v'].entrySet().first()
println "$entry ${entry.key} ${entry.value}"
map.clear()
println "$map ${map.isEmpty()} ${[*: [a: 1], b: 2]}"
println([a: 1].containsKey('a') && 'a' in [a: 1] && ![a: false].a)
