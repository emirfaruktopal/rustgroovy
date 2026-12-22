// `return`, `break`, `continue` and exceptions leave nested blocks.
class Resource implements Closeable {
    String name
    boolean fails
    void close() {
        println "close $name"
        if (fails) throw new IllegalStateException("closing $name")
    }
}

// The value of a `return` is computed before `finally` runs.
def value() {
    int x = 1
    try {
        return x
    } finally {
        x = 5
        println "x is $x"
    }
}
println value()

def replaced() {
    try {
        throw new RuntimeException('lost')
    } finally {
        return 'from finally'
    }
}
println replaced()

def nested(int way) {
    for (i in 1..3) {
        try {
            try {
                if (way == 0) return "return $i"
                if (way == 1) break
                if (way == 2) continue
                if (way == 3) throw new IllegalArgumentException("thrown $i")
            } finally {
                println "inner $way $i"
                if (way == 4) continue
                if (way == 5) return 'inner return'
            }
            println "after inner $way"
        } catch (IllegalArgumentException e) {
            println e.message
            if (i == 2) throw new IllegalStateException('from catch')
        } finally {
            println "outer $way $i"
        }
    }
    'end'
}
for (way in 0..6) {
    try {
        println nested(way)
    } catch (IllegalStateException e) {
        println e.message
    }
}

// A fault that a loop in `finally` handles does not replace the pending one.
try {
    try {
        throw new RuntimeException('first')
    } finally {
        for (word in ['a', 'b', 'c']) {
            try {
                if (word == 'b') continue
                throw new RuntimeException(word)
            } catch (RuntimeException e) {
                println "in finally: $e.message"
            }
        }
    }
} catch (RuntimeException e) {
    println e.message
}

outer:
for (a in 'xyz') {
    for (b in [1, 2, 3]) {
        switch (b) {
            case 2:
                try {
                    if (a == 'x') continue outer
                    if (a == 'y') break outer
                } finally {
                    println "leaving $a$b"
                }
            default:
                println "$a$b"
        }
    }
}

def consume(boolean fails, boolean closing) {
    for (i in 1..2) {
        try (def r = new Resource(name: "r$i", fails: closing)) {
            if (fails) throw new RuntimeException("body $i")
            if (i == 1) continue
            return r.name
        } catch (RuntimeException e) {
            println e.message
        }
    }
    'none'
}
println consume(false, false)
println consume(true, false)
println consume(true, true)
println consume(false, true)

// Each round has its own variable, and changing it does not disturb the loop.
def closures = []
for (n in 1..3) {
    closures << { n * 10 }
    n = 100
}
println closures*.call()
for (n in 1..<4) {
    print n
    n += 5
}
println()

// Faults inside of called methods leave their loops and blocks as well.
def deep(int n) {
    for (i in [n]) {
        try {
            if (n == 0) throw new RuntimeException('bottom')
            deep(n - 1)
        } finally {
            print i
        }
    }
}
for (round in 1..2) {
    try {
        deep(5)
    } catch (RuntimeException e) {
        println " $e.message"
    }
}

def (p, int q) = [1, 2, 3]
(p, q) = [q, p]
println "$p $q"
def (r, s) = 'k v'.split(' ')
println({ -> r + s }())
try {
    throw null
} catch (NullPointerException e) {
    println e.class.name
}
