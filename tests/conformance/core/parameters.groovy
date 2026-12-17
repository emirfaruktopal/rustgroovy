def f(a, b = a + 1, c = a * b) { "$a $b $c" }
println f(1)
println f(1, 5)
println f(1, 5, 9)

def g(a = 'first', b, c = 'third') { "$a $b $c" }
println g(1)
println g(1, 2)

def typed(int a, String b, double c = a) { "$a $b $c" }
println typed(3, "n${4}")

def optional(x) { x }
println optional()

// Only here a Double becomes a BigDecimal with all its digits.
def exact(BigDecimal x) { x }
println exact(0.1d)
BigDecimal rounded = 0.1d
println rounded
