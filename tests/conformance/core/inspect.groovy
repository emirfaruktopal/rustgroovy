// `inspect` shows strings in quotes, also inside of collections.
class Point {
    int x
    String toString() { "it's $x" }
}

class Shy {
    def inspect() { 'inspected' }
    String toString() { 'text' }
}

enum Color { RED }

println 'a\'b"c\\d\n\t\r\f$'.inspect()
def name = "a'\"b"
println "${name}c".inspect()
println new StringBuilder('a\'"b').inspect()
println([1, 'a', null, true, 1.50, 2L, 2.5d, 'c' as char, 3G].inspect())
println([a: 'b', (1): [c: [null, 'd']], "k${1}": "v${2}", (null): [:], ([1, 'a']): []].inspect())
println([].inspect() + [:].inspect() + null.inspect() + 5.inspect() + 1.5.inspect())
println((1..3).inspect() + ('a'..'c').inspect() + (1..<3).inspect())
println([1..3, 'a'..'c', ['b'] as Set, ['c', 1] as String[], [1, 2] as int[], 'ab' as char[]].inspect())
println([new Point(x: 1), new Shy(), Color.RED, String, ~/a'\d/, new File("a'b")].inspect())
println new Point(x: 2).inspect() + new Shy().inspect() + Color.RED.inspect()
println([a: 'b'].keySet().inspect() + [a: 'b'].values().inspect() + [a: 'b'].entrySet().inspect())
println([1, 'a', 'b'].subList(1, 3).inspect() + ['a', 1]*.inspect())

def list = [1]
list << list
def map = [a: 'b']
map.self = map
println list.inspect() + map.inspect()
println "${['a']} ${['a'].inspect()}"
println([1].inspect(2))
