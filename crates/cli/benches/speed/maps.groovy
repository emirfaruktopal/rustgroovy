def counts = [:]
for (int i = 0; i < 200000; i++) {
    def key = "k${i % 1000}".toString()
    counts[key] = (counts[key] ?: 0) + 1
}
println counts.size()
