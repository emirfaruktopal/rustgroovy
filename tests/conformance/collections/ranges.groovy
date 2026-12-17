println((1..4).toString() + (1..<4).toList() + (4..1).toList() + (1<..4).toList() + (1<..<4).toList())
println(('a'..'e').step(2))
println((1..10).step(3) + (10..1).step(4))
println((1.5..4).toList())
println([(1..4).size(), (1..4).sum(), (1..4).contains(2), 2.5 in 1..4, (1..4).from, (4..1).to, (4..1).reverse])
println((0..<0).toList() + (3..<3).size())
println((1..4).class.name + ' ' + (1..4).collect { it * it })
(3..1).each { print it }
println()
println 'groovy'[1..3] + 'groovy'[-1..-3] + 'groovy'[0..<2]
// Parts of a range that counts down are taken from the wrong end.
println((4..1)[0..1])
println((4..1).take(2))
println((1..4) == [1, 2, 3, 4])
switch (7) {
    case 1..5: println 'low'; break
    case 6..9: println 'high'
}
def low = 2, high = 4
println((low..high).collect { it }.join(','))
println((low - 1..high + 1).size())
println(([1, 2, 3, 4, 5] as Set).findAll { it in 2..4 })
