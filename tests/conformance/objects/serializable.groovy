// Most classes of the libraries are Serializable, which is the closest type
// for many arguments.
def values = [1, 1.5, 'a', "a${1}", true, [1], [1, 2].subList(0, 1), 1..2, 'a'..'b', [a: 1], [a: 1].keySet(),
              [1] as Set, { 1 }, new Exception('a'), String, new File('a'), new StringBuilder('a'), ~/a/]

def pick(Serializable x) { 'Serializable' }
def pick(Number x) { 'Number' }
def pick(Iterable x) { 'Iterable' }
def pick(Object x) { 'Object' }

values.eachWithIndex { value, index ->
    def kind
    switch (value) {
        case Serializable: kind = 'yes'; break
        default: kind = 'no'
    }
    println "$index ${value instanceof Serializable} $kind ${pick(value)}"
}

class Plain {}
class Saved implements Serializable {}
println pick(new Plain()) + ' ' + pick(new Saved())

Serializable text = 'text'
println text
try {
    Serializable plain = new Plain()
} catch (ClassCastException e) {
    println e.class.simpleName
}

def tie(Serializable x) { 'Serializable' }
def tie(Comparable x) { 'Comparable' }
println tie(1)
println tie(java.time.LocalDate.of(2026, 1, 2))
