// `switch` as a value, and arrows in `switch` statements.
def size(n) {
    switch (n) {
        case 0 -> 'none'
        case 1, 2 -> 'few'
        case 3..9 -> { def text = 'some'; yield text + n }
        case Integer -> 'many'
        default -> throw new IllegalArgumentException("no number: $n")
    }
}
println([0, 1, 2, 5, 40].collect { size(it) })
try { size('x') } catch (IllegalArgumentException e) { println e.message }

def value = switch (3) { case 1 -> 'a'; case 2, 3 -> 'b'; default -> 'c' }
println value
println switch ('x') { case ~/[a-z]/ -> 'letter'; default -> 'other' }
println 1 + switch (2) { case 2 -> 10; default -> 20 }
println([switch (1) { case 1 -> 'in a list'; default -> '' }, "${switch (1) { case 1 -> 'in a string'; default -> '' }}"])

// With colons the code goes on until a `yield`.
def log = []
println([1, 2, 3].collect { n ->
    def size = switch (n) {
        case 1: log << 'one'
        case 2: log << 'two'; yield 'small'
        default: yield 'large'
    }
    size
})
println log

try {
    println switch (7) { case 1 -> 'one' }
} catch (IllegalStateException e) {
    println e.message
}

// Blocks, exceptions and loops inside of it
def inner = switch ('go') {
    case 'go' -> {
        def sum = 0
        for (i in 1..10) { if (i > 4) break; sum += i }
        try { yield sum } finally { println 'finally' }
    }
    default -> 0
}
println inner
def nested = switch (1) { case 1 -> switch (2) { case 2 -> 'nested'; default -> 'x' }; default -> 'y' }
println nested
def twice = switch (1) { case 1 -> { x -> x * 2 }; default -> null }
println twice(21)

// As statements, no case has to fit.
for (i in 1..4) {
    switch (i) {
        case 1 -> println('first')
        case 2 -> { continue }
        case 3 -> { println 'third'; break }
    }
    println "after $i"
}
def yield = 5
println yield
