def kinds = [
    implicit: { it },
    none    : { -> 'none' },
    one     : { x -> "one $x" },
    two     : { x, y -> "two $x $y" },
    typed   : { int x, String y -> "typed $x $y" },
    defaults: { x, y = x + 1, z = 'z' -> "defaults $x $y $z" },
]
kinds.each { name, closure -> println "$name ${closure.maximumNumberOfParameters}" }
println kinds.implicit()
println kinds.implicit(1)
println kinds.implicit([1, 2])
println kinds.none()
println kinds.one(null)
println kinds.one()
println kinds.two(1, 2)
// The items of a single list become the arguments.
println kinds.two([1, 2])
println kinds.one([1, 2])
println kinds.typed(1, 'a')
println kinds.typed(1, "g${2}")
println kinds.defaults(1)
println kinds.defaults(1, 5)
println kinds.defaults.call(1, 5, 9)
println([a: 1, b: 2].collect { k, v -> k + v })
println([a: 1, b: 2].collect { it.key + it.value })
println([[1, 2], [3, 4]].collect { a, b -> a * b })
def returns = { if (it > 1) return 'big'; 'small' }
println "${returns(1)} ${returns(2)}"
println({ }() == null)
