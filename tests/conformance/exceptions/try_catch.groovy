// Catching, finally blocks and exceptions of the library.
def log = []
try {
    try {
        throw new IllegalStateException('inner')
    } finally {
        log << 'inner finally'
    }
} catch (RuntimeException e) {
    log << "${e.class.simpleName}: ${e.message}"
} finally {
    log << 'outer finally'
}
println log

try { 1 / 0 } catch (ArithmeticException e) { println e.message }
try { [1].get(5) } catch (IndexOutOfBoundsException e) { println e.class.name }
try { null.foo() } catch (NullPointerException e) { println e.message }
try { undefinedVariable } catch (MissingPropertyException e) { println e.message }
try { throw null } catch (NullPointerException e) { println e.message }
try {
    throw new IllegalArgumentException('either')
} catch (IllegalStateException | IllegalArgumentException e) {
    println "multi ${e.message}"
}

def early() {
    try { return 'try' } finally { println 'finally runs' }
}
println early()
def override = { -> try { return 1 } finally { return 2 } }
println override()

int k = 0
while (true) {
    try {
        k++
        if (k > 2) break
    } finally {
        print k
    }
}
println()

def recurse() { recurse() }
try { recurse() } catch (StackOverflowError e) { println "overflow ${e.message}" }
