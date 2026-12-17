// Both results of `?:` get a common type, but only for types known beforehand.
int i = 1
long l = 2
Long boxed = 3
def unknown = 4
for (first in 0..1) {
    println((first ? 1 : 2L).class)
    println((first ? i : 2.5f).class)
    println((first ? i : boxed).class)
    println((first ? unknown : 2.5d).class)
    println((first ? i + 1 : l).class)
    println((first ? -i : l).class)
    println((first ? 1 : 2.5).class)
}
println((i ?: 1.5d).class)
println((0 ?: 'empty'))
println(('' ?: 'empty'))
println((0.0 ?: -0.0d ?: 7))
