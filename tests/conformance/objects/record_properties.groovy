// Records are no `GroovyObject`, so they have no `getProperty`.
record Point(int x, String name) { }
record Named(int x) {
    def getProperty(String name) { "own $name" }
}
record Lenient(int x) {
    def methodMissing(String name, args) { "$name ${args as List}" }
}

def show(code) {
    try {
        println code()
    } catch (MissingMethodException e) {
        println e.message
    }
}

def point = new Point(1, 'a')
show { point.getProperty('x') }
show { point.getProperty('other') }
show { point.getProperty() }
show { point.getProperty(1) }
show { point.setProperty('x', 2) }
show { [point]*.getProperty('x') }
show { point.with { getProperty('x') } }
show { point.with { it.getProperty('x') } }
show { point.x + point['x'] }
show { point instanceof GroovyObject }

def named = new Named(3)
show { "${named.x} ${named.getProperty('x')}" }
show { new Lenient(4).getProperty('x') }
