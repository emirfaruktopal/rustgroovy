// Annotations that do not change what these scripts do.
import groovy.transform.CompileDynamic
import groovy.transform.CompileStatic
import groovy.transform.TypeChecked

@Deprecated
@SuppressWarnings(['unchecked', 'rawtypes'])
class Old {
    @Deprecated int x = 1
    @SuppressWarnings('unused') private int unused
    @Deprecated def add(@Deprecated int y) { x + y }
}
println new Old().add(2)

@CompileStatic
class Point {
    int x
    int y
    Point plus(Point other) { new Point(x: x + other.x, y: y + other.y) }
    double length() { Math.sqrt(x * x + y * y) }
    @CompileDynamic def loose(value) { value.size() }
    String toString() { "($x, $y)" }
}
def p = new Point(x: 1, y: 2) + new Point(x: 2, y: 2)
println p
println p.length()
println p.loose('abc')

@TypeChecked
int total(List<Integer> numbers) { int sum = 0; for (int n : numbers) { sum += n }; sum }
println total([1, 2, 3])

@FunctionalInterface
interface Shout { String shout(String text) }
Shout shout = { it.toUpperCase() + '!' }
println shout.shout('hey')

@SuppressWarnings('unused')
def local = 5
println local
