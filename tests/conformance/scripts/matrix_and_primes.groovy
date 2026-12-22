// Number crunching: primes, matrices, statistics and a memoized recursion.
def primes(int max) {
    def sieve = new BitSet(max + 1)
    (2..max).findAll { n ->
        if (sieve[n]) return false
        for (long m = (long) n * n; m <= max; m += n) sieve[m as int] = true
        true
    }
}
println primes(50)

def factors = { long n ->
    def result = [:]
    for (long d = 2; d * d <= n; d++) {
        while (n % d == 0) {
            result.merge(d, 1) { a, b -> a + b }
            n = n.intdiv(d)
        }
    }
    if (n > 1) result.merge(n, 1) { a, b -> a + b }
    result
}
[360L, 97L, 1001L, 600851475143L].each { n ->
    println "$n = " + factors(n).collect { p, e -> e > 1 ? "$p^$e" : "$p" }.join(' * ')
}

class Matrix {
    final List<List<Number>> rows

    Matrix(List<List<Number>> rows) { this.rows = rows*.asImmutable() }

    static Matrix identity(int n) { new Matrix((0..<n).collect { i -> (0..<n).collect { j -> i == j ? 1 : 0 } }) }

    Matrix multiply(Matrix other) {
        def columns = other.rows.transpose()
        new Matrix(rows.collect { row -> columns.collect { column -> [row, column].transpose().sum { a, b -> a * b } } })
    }

    Matrix power(int n) {
        n == 0 ? identity(rows.size()) : n % 2 ? this * power(n - 1) : (this * this).power(n.intdiv(2))
    }

    def getAt(int i) { rows[i] }
    boolean equals(Object other) { other instanceof Matrix && rows == other.rows }
    int hashCode() { rows.hashCode() }
    String toString() { rows.collect { row -> row.collect { "$it".padLeft(4) }.join() }.join('\n') }
}

def m = new Matrix([[1, 2], [3, 4]])
println m * m
println m**5
assert m**3 == m * m * m : 'powers must agree'
println new Matrix([[1, 1], [1, 0]]).power(90)[0][1]

def fib
fib = { n -> n < 2 ? n : fib(n - 1) + fib(n - 2) }.memoize()
println fib(80G)

def values = [2.5, 3.5, 1.0, 4.0, 9.0]
def mean = values.sum() / values.size()
def variance = values.sum { (it - mean)**2 } / (values.size() - 1)
def median = values.sort(false)[values.size().intdiv(2)]
println "mean $mean, median $median, deviation ${Math.sqrt(variance as double).round(4)}"

def gcd
gcd = { a, b -> b == 0 ? a : gcd.trampoline(b, a % b) }.trampoline()
println gcd(1071, 462)
println((1..20).inject(1G) { a, b -> a * b })
println((1..5).collect { n -> (1..n).sum() } == [1, 3, 6, 10, 15])

Comparator<List> byLast = { a, b -> a[-1] <=> b[-1] }
println([[1, 9], [2, 3], [3, 5]].sort(byLast))
def hex = [255, 4096, -1].collect { Integer.toHexString(it) }
println hex
println new BigDecimal('1').divide(new BigDecimal('7'), 20, java.math.RoundingMode.HALF_EVEN)
