// A sub list is a view: it and its list change each other.
def list = [5, 3, 1, 4, 2]
def part = list.subList(1, 4)
println "$part ${part.class.name} ${part.size()} ${part[0]} ${part[-1]} ${part[0..1]}"

part[1] = 9
println "$part $list"
list[2] = 1
println "$part $list"
part << 7
part.add(0, 8)
println "$part $list"
part.sort()
println "$part $list"
part.removeAll { it > 7 }
println "$part $list"
part[0..1] = [6, 6, 6]
println "$part $list"
part[6] = 0
println "$part $list"

def inner = part.subList(1, 3)
inner.clear()
println "$inner $part $list"
inner << 'x'
println "$inner $part $list"

def numbers = (1..10).toList()
numbers.subList(2, 5).clear()
println numbers
numbers.addAll(numbers.subList(0, 2))
println numbers
println numbers.subList(0, 3).collect { it * 2 }
println numbers.subList(0, 3) + [0]
println numbers.subList(0, 2) == [1, 2]
println([(numbers.subList(0, 2)): 'found'][[1, 2]])
println numbers.subList(3, 3).empty

def attempt = { action ->
    try {
        println action()
    } catch (Exception e) {
        println "${e.class.name}: ${e.message}"
    }
}
attempt { list.subList(2, 1) }
attempt { list.subList(-1, 1) }
attempt { list.subList(0, 99) }
attempt { numbers.subList(0, 2).get(2) }
attempt { numbers.subList(0, 2).add(3, 0) }
attempt { [1, 2, 3].asImmutable().subList(0, 2) << 4 }

// Any other change of the list makes the view unusable.
def outdated = numbers.subList(0, 2)
numbers << 11
attempt { outdated.size() }
attempt { outdated[0] }
attempt { "$outdated" }
attempt { outdated ? 'yes' : 'no' }
attempt { outdated << 1 }
attempt { for (item in outdated) println item }
def current = numbers.subList(0, 3)
def seen = []
attempt { current.each { seen << it; numbers << it } }
println seen
