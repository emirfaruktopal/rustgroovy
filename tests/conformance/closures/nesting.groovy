// Where `owner`, `this` and `delegate` point to, and how classes are named.
println({ -> this.is(owner) }())
println({ -> { -> this.is(owner) }() }())
println({ -> { -> owner.owner.is(this) }() }())
println({ -> delegate.is(owner) }())
// Numbers follow the source, also along a chain of calls.
def name = { it.toString().replaceAll(/@.*/, '') }
println name({ })
println name({ -> { -> } }())
[1].collect { println name({ -> }); it }.each { println name({ -> }) }
def inside() { return { -> } }
println name(inside())
println name({ -> })
