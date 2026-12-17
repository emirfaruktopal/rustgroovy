outer:
for (i in 1..4) {
    for (j in 1..4) {
        if (j == 3) continue outer
        if (i == 3) break outer
        println "$i $j"
    }
}
for (i in 1..5) {
    switch (i) {
        case 2: continue
        case 4: break
        default: print i
    }
    print ','
}
println()
def n = 0
while (true) {
    if (++n > 5) break
    if (n % 2) continue
    println n
}
