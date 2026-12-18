// A script can have methodMissing and propertyMissing too.

def methodMissing(String name, args) { "script method $name ${args.toList()}" }

def propertyMissing(String name) { "script property $name" }

println foo(1)
println bar
println this.baz
def c = { qux(2) }
println c()
x = 5
println x
println([1, 2].collect { twice(it) })
println([1].collect { it + 1 })
println "a".with { size() }
