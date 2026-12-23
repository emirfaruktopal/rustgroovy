class Far implements Comparable<Far> {
    int n
    int compareTo(Far other) { (n - other.n) * 10 }
}
def (a, b) = [new Far(n: 1), new Far(n: 4)]
println a <=> b
println b <=> a
println a <=> a
println a.compareTo(b)
println a < b
println([b, a].sort()*.n)
