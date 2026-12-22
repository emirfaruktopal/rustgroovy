// Nothing but the comparison itself uses these maps, lists and entries while the
// methods of the script run.
class Key {
    int number

    boolean equals(other) { "equals $number".size() > 0 && other instanceof Key && number == other.number }

    int hashCode() { "hash $number".size() }

    String toString() { "Key$number" }
}

def map() { [(new Key(number: 1)): new Key(number: 5), (new Key(number: 2)): new Key(number: 6)] }

println map() == map()
println map().hashCode() == map().hashCode()
println map().entrySet() == map().entrySet()
println map().entrySet().equals(map().entrySet())
println map().entrySet().hashCode() == map().entrySet().hashCode()
println map().entrySet().toList() == map().entrySet().toList()
println map().entrySet().contains(map().entrySet().last())
println map().entrySet().count(map().entrySet().first())
println map().entrySet().first() in map().entrySet()
println map().entrySet().groupBy { it.value }.size()
println map().values().toList() == map().values().toList()
println([map().entrySet()].contains(map().entrySet()))

switch (map()) {
    case map():
        println 'found'
        break
    default:
        println 'not found'
}
