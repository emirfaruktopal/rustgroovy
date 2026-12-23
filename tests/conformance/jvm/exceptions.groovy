import java.text.ParseException
import java.text.SimpleDateFormat
import java.util.concurrent.atomic.AtomicReference

// Exceptions of classes that exist here.
try {
    UUID.fromString('x')
} catch (IllegalArgumentException e) {
    println e
    println e.message
    println e.cause
    println e.class
}
try {
    Objects.requireNonNull(null, 'missing')
} catch (IOException | NullPointerException e) {
    println e
} finally {
    println 'finally'
}

// Exceptions of other classes stay in Java.
try {
    new SimpleDateFormat('yyyy').parse('x')
} catch (ParseException e) {
    println e
    println e.errorOffset
    println e instanceof Exception
    println e instanceof RuntimeException
}
try {
    throw new ParseException('own', 3)
} catch (Exception e) {
    println e.message + e.errorOffset
}
try {
    new URI('a b')
} catch (URISyntaxException e) {
    println "$e.reason at $e.index"
}

// Both sides see the same exception.
def error = new IllegalStateException('here', new ParseException('inner', 1))
def holder = new AtomicReference(error)
println holder.get().is(error)
println holder.toString()
println holder.get().cause.errorOffset
def later = new IOException('later')
holder.set(later)
later.initCause(error)
println Objects.toString(later)
println holder.get().cause.is(error)
try {
    throw holder.get()
} catch (IOException e) {
    println e.is(later)
}

def wrap = { ->
    try {
        Integer.valueOf(new StringTokenizer('').nextToken())
    } catch (e) {
        throw new RuntimeException('wrapped', e)
    }
}
try {
    wrap()
} catch (e) {
    println e.message + ' ' + e.cause
}

// Java changed the list before it failed.
def list = [3, 'x', 1]
try {
    Collections.addAll(list, 4)
    Collections.sort(list)
} catch (ClassCastException e) {
    println list
}

new URI('c d')
