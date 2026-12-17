def twice = { it * 2 }
def inc = { it + 1 }
println((twice >> inc)(5))
println((twice << inc)(5))

def join = { a, b, c -> "$a-$b-$c" }
println join.curry(1)(2, 3)
println join.rcurry(1)(2, 3)
println join.ncurry(1, 1)(2, 3)
println join.curry(1, 2)(3)

def calls = 0
def slow = { calls++; it * it }.memoize()
println([slow(3), slow(3), slow(4), calls])

def sum
sum = { n, total = 0G -> n == 0 ? total : sum.trampoline(n - 1, total + n) }.trampoline()
println sum(20000)

def length = 'text'.&length
println length()
println(['a', 'bcd'].collect { it.size() })
def twiceOf(x) { x * 2 }
def method = this.&twiceOf
println method(21)
println([1, 2, 3].collect(this.&twiceOf))
println(['1', '22'].collect(Integer.&parseInt).sum())
println(['b', 'a'].collect(String::toUpperCase))
