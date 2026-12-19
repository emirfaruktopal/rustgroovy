// A configuration DSL: unknown method calls become settings.
class Config {
    private Map values = [:]

    def methodMissing(String name, args) {
        if (args.length == 1 && args[0] instanceof Closure) {
            def section = new Config()
            def body = args[0]
            body.delegate = section
            body.resolveStrategy = Closure.DELEGATE_FIRST
            body()
            values[name] = section
        } else {
            values[name] = args.length == 1 ? args[0] : args.toList()
        }
        this
    }

    def propertyMissing(String name) { values[name] }

    String toString() { values.toString() }
}

def config(Closure body) {
    def root = new Config()
    body.delegate = root
    body.resolveStrategy = Closure.DELEGATE_FIRST
    body()
    root
}

def app = config {
    name 'shop'
    port 8080
    hosts 'a.example', 'b.example'
    database {
        url 'jdbc:test'
        pool 5
    }
}
println app
println app.name
println app.database.pool
println app.missing
