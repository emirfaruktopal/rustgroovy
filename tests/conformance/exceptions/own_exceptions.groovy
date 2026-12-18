// Exceptions that the script declares, resources, and an uncaught one.
class AppError extends RuntimeException {
    AppError(String message, Throwable cause) { super(message, cause) }
}
class Quiet extends Exception {
    String getMessage() { 'quiet' }
}
def e = new AppError('outer', new IllegalStateException('inner'))
println e
println e.cause.message
println e.localizedMessage
try { throw new Quiet() } catch (Quiet q) { println "$q.message $q" }

class Resource implements AutoCloseable {
    def name
    void close() { println "close $name" }
}
try (def a = new Resource(name: 'a'); def b = new Resource(name: 'b')) {
    println 'body'
    throw new RuntimeException('failed')
} catch (RuntimeException failure) {
    println "caught ${failure.message}"
} finally {
    println 'finally'
}

throw new AppError('the end', null)
