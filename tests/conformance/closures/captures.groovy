// Closures share the variables that they capture.
def count = 0
def up = { count++ }
def show = { count }
3.times(up)
println "$count ${show()}"
count = 10
println show()

def counter(int start) {
    def next = { start++ }
    def peek = { -> start }
    [next, peek]
}
def (a, peekA) = counter(5)
def (b, peekB) = counter(50)
a(); a(); b()
println([peekA(), peekB()])

def add = { x -> { y -> { z -> x * 100 + y * 10 + z } } }
println add(1)(2)(3)

// A closure can call itself through its variable only if that exists before.
def factorial
factorial = { n -> n < 2 ? 1G : n * factorial(n - 1) }
println factorial(25)

println([1, 2].collect { x -> [10, 20].collect { y -> x + y + count } })
def i = 7
[1, 2].each { i += it }
println i
