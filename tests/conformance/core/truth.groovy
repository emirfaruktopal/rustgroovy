// What counts as true.
for (value in ['', 'a', '0', 0, 0.0, 1, null, [], [0], [:], [a: 1]]) {
    println "$value -> ${value ? true : false}"
}
println 0 ?: 'default'
