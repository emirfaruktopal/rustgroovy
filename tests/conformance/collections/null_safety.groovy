def nothing = null
println nothing?.size()
println nothing?.a?.b
println([1, null, 3]*.toString())
println([[a: 1], null]*.a)
nothing.each { println 'never' }
println nothing.collect { it }
for (x in nothing) println 'never'
println([a: null].a?.b ?: 'default')
def list = [1, 2]
println "${list?[0]} ${nothing?[0]}"
nothing?.foo = 1
println nothing == null && !nothing
