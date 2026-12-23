import java.util.concurrent.atomic.AtomicReference
import java.util.function.IntBinaryOperator
import java.util.function.IntPredicate
import java.util.function.ToIntFunction
import java.util.stream.Collectors
import java.util.stream.IntStream
import java.util.stream.Stream

// Java calls closures through many interfaces.
println Stream.of(3, 1, 2).map { it * 2 }.collect(Collectors.toList())
println Stream.of(3, 1, 2).sorted { a, b -> b <=> a }.collect(Collectors.toList())
println Stream.of('a', 'bb', 'cc').collect(Collectors.groupingBy { it.size() })
println IntStream.range(0, 5).map { it * it }.sum()
println Optional.of(3).map { it + 1 }.filter { it > 9 }.orElseGet { 'none' }
Stream.of(1, 2).forEach { println "each $it" }
def cell = new AtomicReference(3)
println cell.updateAndGet { it * 2 }
println cell.accumulateAndGet(4) { x, y -> x - y }

// The result becomes what the method returns.
println IntStream.of(1).map { 7.9 }.sum()
println IntStream.of(1).map { 'a' }.sum()
println Stream.of(0, 1, '', 'x').filter { it }.count()
try {
    IntStream.of(1).map { null }.sum()
} catch (e) {
    println e.message
}

// Objects of Java interfaces.
IntBinaryOperator times = { a, b -> a * b }
println times.applyAsInt(3, 4)
def size = { it.size() } as ToIntFunction
println size.applyAsInt('four')
IntPredicate big = { it > 2 }
println big.negate().test(3)
println big.and { it < 9 }.test(5)

// The same closure comes back, and it shares its variables.
def closure = { 'called' }
def holder = new AtomicReference(closure)
println holder.get().is(closure)
println holder.get()()
def sum = 0
def list = [1]
Optional.of(5).ifPresent {
    sum += it
    list << sum
    Collections.reverse(list)
    Optional.of(6).ifPresent { inner -> list << inner }
}
println sum
println list

// Exceptions pass through Java code.
class Own extends RuntimeException {
    Own(String message) { super(message) }
}
def failure = new IllegalStateException('failed')
try {
    Optional.of(1).ifPresent { throw failure }
} catch (e) {
    println e.is(failure)
}
try {
    Optional.of(1).map { throw new Own('mine') }
} catch (Own e) {
    println e.message
}
try {
    Optional.empty().orElseThrow { new Exception('none') }
} catch (e) {
    println e
}
