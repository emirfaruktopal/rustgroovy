// Methods and properties that scripts add to classes and objects through
// metaClass, as Groovy's ExpandoMetaClass does.
class Box {
    def size = 1
    def describe() { "box of $size" }
}

def check = { String label, Closure code ->
    try {
        println "$label: ${code()}"
    } catch (MissingMethodException | MissingPropertyException e) {
        println "$label: ${e.class.simpleName}"
    }
}

def early = new Box()
Box.metaClass.loud = { -> "${delegate.describe()}!" }
def box = new Box()
check('created before the change', { early.loud() })
check('method', { box.loud() })

Box.metaClass.grow = { int by -> size + by }
check('field of the receiver', { box.grow(4) })

Box.metaClass.over = { int n -> "int $n" }
Box.metaClass.over = { String s -> "string $s" }
Box.metaClass.over = { int n -> "int again $n" }
Box.metaClass.over = { a, b -> 'two' }
println([box.over(1), box.over('a'), box.over(null), box.over(1, 2)])
check('no overload fits', { box.over(1.5) })

Box.metaClass.withDefault = { a, b = 2 -> a + b }
println([box.withDefault(1), box.withDefault(1, 5)])
Box.metaClass.implicit = { "it is $it" }
println([box.implicit(), box.implicit(3)])

Box.metaClass.getDouble = { -> size * 2 }
println box.double
Box.metaClass.setLabel = { String text -> delegate.size = text.size() }
box.label = 'abcd'
println box.size

Box.metaClass.color = 'red'
def other = new Box()
box.color = 'blue'
println([box.color, other.color])
Box.metaClass.counter = 0
box.counter++
box.counter++
println([box.counter, other.counter])

Box.metaClass.describe = { -> 'replaced' }
println box.describe()

def single = new Box()
single.metaClass.only = { -> 'only this one' }
check('own metaclass', { single.only() })
check('another object', { other.only() })

Box.metaClass.static.make = { int n -> new Box(size: n) }
println Box.make(7).size

class Small extends Box {}
def small = new Small()
Box.metaClass.inherited = { -> 'from Box' }
check('subclass', { small.inherited() })

String.metaClass.shout = { -> delegate + '!' }
Integer.metaClass.twice = { -> delegate * 2 }
Number.metaClass.half = { -> delegate / 2 }
List.metaClass.second = { -> delegate[1] }
Object.metaClass.everywhere = { -> "everywhere in ${delegate.class.simpleName}" }
String.metaClass.static.greeting = { -> 'hello' }
println(['hey'.shout(), 5.twice(), 10L.half(), [1, 2, 3].second(), String.greeting()])
println([1.everywhere(), box.everywhere()])

def closure = { -> loud() }
closure.delegate = box
println closure()
