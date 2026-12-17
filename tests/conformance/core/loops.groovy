for (int i = 0; i < 3; i++) print i
println()
for (int i = 0, j = 10; i < j; i += 3, j--) println "$i $j"
for (x in 1..4) print x
println()
for (x in 1..<4) print x
println()
for (x in 4..1) print x
println()
for (x in 1<..4) print x
println()
for (x in 'a'..'e') print x
println()
for (x in 0.5..3) print "$x "
println()
for (c in 'hey') print "$c."
println()
for (x in 5) println x
for (x in null) println 'never'
def n = 3
while (n > 0) println n--
do {
    n++
} while (n < 5)
println n
int total = 0
for (byte x in 1..3) total += x
println total
