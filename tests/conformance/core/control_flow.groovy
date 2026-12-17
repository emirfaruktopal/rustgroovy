def classify(value) {
    switch (value) {
        case String: return 'string'
        case 1..9: return 'digit'
        case [10, 20]: return 'round'
        default: return 'other'
    }
}
println([5, 'a', 20, 11].collect { classify(it) })

def total = 0
outer:
for (i in 1..5) {
    for (int j = 0; j < 5; j++) {
        if (j == i) continue outer
        if (i == 4) break outer
        total += i * j
    }
}
println total

def n = 3
while (n > 0) print n--
println()
