interface Shape { }
interface Solid extends Shape { }
trait Named { }
class Plain { }
class Cube extends Plain implements Solid, Serializable { }
class Ball implements Solid, Named, Serializable { }
class Problem extends Exception { }
record Point(int x) implements Shape { }
class Outer {
    class Inner { }
    static class Nested { }
}
enum Level implements Shape { LOW { }, HIGH }

def names = { Class c -> [c.name, c.simpleName, c.typeName, c.canonicalName, c.packageName] }
def anonymous = new Plain() { }
[Plain, Outer.Inner, Outer.Nested, Level.LOW.getClass(), Plain[], Plain[][], int[], String,
    int[].componentType, Map.Entry].each { println names(it) }
println([anonymous.getClass().simpleName, anonymous.getClass().canonicalName])

println([Plain, Shape, Level, int[].componentType, String[]].collect { [it.enum, it.interface, it.primitive, it.array] })
println([Level.LOW.getClass().enum, Level.HIGH.getClass().enum])

[Plain, Cube, Ball, Problem, Solid, Level, Level.LOW.getClass(), Outer.Inner, anonymous.getClass()].each {
    println "${it.simpleName}: ${it.superclass} ${it.interfaces}"
}
println Point.interfaces
println Cube.interfaces.getClass()
println Cube.superclass.superclass

// The getters, and names that start with a capital letter.
println([Plain.getCanonicalName(), Plain.getTypeName(), Plain.getPackageName(), Cube.getSuperclass()])
println([Level.isEnum(), Shape.isInterface(), int[].componentType.isPrimitive(), Plain[].isArray(), Cube.getInterfaces()])
println([Plain.CanonicalName, Cube.Superclass, Cube.Interfaces])

// What a class declares or gets comes first.
class Own {
    static canonicalName = 'field'
    static getInterfaces() { 'getter' }
    static boolean isEnum() { true }
}
println([Own.canonicalName, Own.interfaces, Own.enum, Own.typeName])
Plain.metaClass.static.getTypeName = { -> 'added' }
println Plain.typeName

class Field { def canonicalName = 'of the object' }
println([Field.canonicalName, new Field().canonicalName])

def attempt = { Closure action ->
    try {
        println action()
    } catch (MissingPropertyException e) {
        println e.message
    }
}
attempt { Plain.nothing }
attempt { Cube.canonicalName = 'other' }
attempt { new Ball().typeName }
