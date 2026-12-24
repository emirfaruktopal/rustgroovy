def attempt(Closure action) {
    try {
        println action()
    } catch (e) {
        println "${e.class.name}: ${e.message}"
    }
}

class Base {
    def a = 1
    private hidden = 2
    static shared = 3
    def getOnly() { 4 }
    def own() { this.@hidden }
}

class Sub extends Base {
    def b = 5
    def propertyMissing(String name) { "missing $name" }
}

enum Color { RED }

attempt { new Base().@a }
attempt { new Base().@x }
attempt { new Base().@x = 1 }
attempt { new Base().@only }
attempt { new Base().@shared }
attempt { Base.@shared }
attempt { Base.@x }
attempt { Base.@a }
attempt { Base.@x = 1 }
attempt { new Sub().@b }
attempt { new Sub().@a }
attempt { new Sub().@hidden = 1 }
attempt { new Sub().@x }
attempt { new Sub().own() }
attempt { Color.RED.@x }

try {
    new Base().@x
} catch (MissingPropertyException e) {
    println 'property'
} catch (MissingFieldException e) {
    println 'field'
}
try {
    new Base().@x
} catch (GroovyRuntimeException e) {
    println e.message
}
