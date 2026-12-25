// A part of the keys of a sorted map is a `TreeSet` that both sides can change.
def part = new TreeMap(d: 4, b: 2, a: 1).keySet().findAll { true }
println new ArrayDeque(part)
println Collections.max(part)
Collections.addAll(part, 'c', 'a0')
println part
part << 'bb'
part.remove('a')
println new ArrayDeque(part)
println new LinkedList([part]).first.is(part)
Collections.addAll(part, 'c')
println part.size()

// Java made this one.
def made = new TreeSet([3, 1, 2])
println made.higher(1)
println made.headSet(3)
println new TreeSet(part).descendingSet()

println([part instanceof TreeSet, part instanceof SortedSet, part instanceof HashSet, made instanceof TreeSet])
println([part.class == TreeSet, part.class == made.class, part.class == HashSet, part in TreeSet])
println([part == new TreeSet(part), new TreeSet(part) == part, part == made])
println part.class.name
TreeSet same = part
println same.is(part)

try {
    for (item in part) Collections.addAll(part, 'z')
} catch (ConcurrentModificationException e) {
    println part
}
def none = new TreeMap().keySet().findAll { true }
Collections.addAll(none, 2, 1)
println none
