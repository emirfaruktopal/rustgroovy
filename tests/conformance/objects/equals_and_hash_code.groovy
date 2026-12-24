import groovy.transform.Canonical
import groovy.transform.EqualsAndHashCode
import groovy.transform.Immutable
import groovy.transform.ToString

@EqualsAndHashCode
class Point {
    int x
    def y
    private hidden = 1
    static count = 0
}

def point = new Point(x: 1, y: 'a')
println point == new Point(x: 1, y: 'a')
println point == new Point(x: 1, y: 'b')
println point.equals(null)
println point == 'text'
println point.hashCode()
println([point, new Point(x: 1, y: 'a')].toSet().size())
println([(point): 'found'][new Point(x: 1, y: 'a')])
println new Point(y: 1) == new Point(y: 1L)

@EqualsAndHashCode(includes = ['b', 'a'])
class Some {
    def a = 1, b = 2, c = 3
}

println new Some(c: 1) == new Some(c: 2)
println new Some(b: 1) == new Some(b: 2)
println new Some().hashCode()

@EqualsAndHashCode(excludes = 'c')
class Most {
    def a = 1, b = 2, c = 3
}

println new Most(c: 1) == new Most(c: 2)
println new Most().hashCode()

@EqualsAndHashCode(includeFields = true)
class Fields {
    private secret = 1
    public open = 2
    def shown = 3
    Fields(secret) { this.secret = secret }
}

println new Fields(1).hashCode()
println new Fields(1) == new Fields(1)
println new Fields(1) == new Fields(2)

@EqualsAndHashCode(includeFields = true)
class Hidden {
    private value
    Hidden(value) { this.value = value }
    def getValue() { 7 }
}

println new Hidden(1) == new Hidden(1)
println new Hidden(7) == new Hidden(1)
println new Hidden(1).hashCode()

@EqualsAndHashCode(useGetters = false)
class Direct {
    def value
    def getValue() { 7 }
}

println new Direct(value: 1) == new Direct(value: 2)
println new Direct(value: 1).hashCode()

class Plain extends Point {
}

@EqualsAndHashCode(callSuper = true)
class Deep extends Point {
    int z
}

@EqualsAndHashCode(useCanEqual = false)
class Shallow extends Point {
    int z
}

println new Plain(x: 1) == new Point(x: 1)
println new Point(x: 1) == new Plain(x: 1)
println new Deep(x: 1, z: 2) == new Deep(x: 1, z: 2)
println new Deep(x: 1, z: 2) == new Deep(x: 2, z: 2)
println new Point() == new Deep()
println new Deep(x: 1, z: 2).hashCode()
println new Shallow(x: 1) == new Shallow(x: 2)
println new Shallow().canEqual(new Point())

@EqualsAndHashCode
class Own {
    def a
    int hashCode() { 5 }
}

println new Own(a: 1).hashCode()
println new Own(a: 1) == new Own(a: 2)

@EqualsAndHashCode
class Arrays {
    def items
}

println new Arrays(items: [1, 2] as int[]).hashCode()
println new Arrays(items: [true, false] as boolean[]).hashCode()
println new Arrays(items: ['a'] as String[]) == new Arrays(items: ['a'] as String[])

@Canonical
class Node {
    Node next
    int value
}

def node = { Node next, int value -> new Node(next, value) }
def a = node(null, 1)
a.next = a
def b = node(null, 1)
b.next = b
println a == b
println a == node(a, 1)
println a == node(b, 1)
println a == node(null, 1)
println node(b, 1) == a
println a.hashCode() == b.hashCode()

@Canonical
@EqualsAndHashCode(includes = 'a')
class Both {
    def a, b
}

println new Both(1, 2) == new Both(1, 3)
println new Both(1, 2)

@EqualsAndHashCode(includes = 'a')
@Immutable
class Fixed {
    int a, b
}

println new Fixed(1, 2) == new Fixed(1, 3)

@ToString
@EqualsAndHashCode
class Shown {
    def a
}

println new Shown(a: 1)
println new Shown(a: 1) == new Shown(a: 1)
