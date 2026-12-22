// The same place in the code reads and writes different kinds of properties.
class Point {
    int x
    def y = 'y'
    private hidden = 'point'
    def peek(other) { other.hidden }
    def grow() { this.x += 2; this.y = x; [this.x, y] }
}
class Traced extends Point {
    private hidden = 'traced'
    int getX() { print 'get '; super.getX() }
    void setX(int value) { print "set $value "; super.setX(value) }
    def getSum() { x + 1 }
}
class Hooks {
    def known = 1
    def propertyMissing(String name) { "no $name" }
    def propertyMissing(String name, value) { println "no $name for $value" }
}
class All {
    def x = 1
    def getProperty(String name) { "all $name" }
    void setProperty(String name, value) { println "all $name = $value" }
}

def objects = [new Point(x: 1), new Traced(x: 2), [x: 3], new Point(x: 4), new All()]
2.times {
    for (o in objects) {
        o.x = 7
        print "${o.x} "
        if (!(o instanceof All)) { o.x += 1; o.x++; print "${--o.x}" }
        println()
    }
}
println objects[0].peek(objects[0]) + ' ' + objects[0].grow() + ' ' + objects[1].grow()
println objects[1].sum
println objects[0..2]*.x
def hooks = new Hooks()
hooks.unknown = hooks.other + hooks.known
println hooks.unknown

// Conversions and their failures leave the property as it was.
def point = new Point()
point.x = 3L
point.x = 'c' as char
try { point.x = 'text' } catch (ClassCastException e) { println 'text' }
try { point.x = null } catch (IllegalArgumentException | ClassCastException e) { println 'null' }
println point.x
try { point.z = 1 } catch (MissingPropertyException e) { println e.message }
try { println point.z } catch (MissingPropertyException e) { println e.message }

// Null, the order of the parts, and parts that change variables.
def nothing = null
println([nothing?.x, nothing?[0], (nothing?.x = 5), (nothing?[1] = 6)])
try { nothing.x } catch (NullPointerException e) { println e.message }
def show = { print "$it "; it }
show([1, 2, 3])[show(1)] = show(9)
show([y: 0]).y = show(8)
def list = [1, 2, 3], other = [10, 20, 30]
int i = 0
list[i++] = i
list[i] += (i = 2)
list[i]++
println "$list $i"
println list[(list = other) ? 1 : 0]
println((list[0] = 5) + (list = [100])[0])
println "$other $list"

// Indexes of all kinds.
def map = [a: 1].withDefault { it.size() }
map.b++
map['cc'] += 1
map[1 + 1] = 'two'
println map
list = [1, 2, 3]
list[-1] = 4
list[5] = 6
println "${list[-2]} ${list[9]} ${list[0..2]} $list"
list[1] = list
println list[1].size()
def word = 'word'
println word[1] + word[-1] + word[1..2]
def frozen = [1, 2].asImmutable()
try { frozen[0] = 3 } catch (UnsupportedOperationException e) { println frozen[0] }
def endless = [[1]]
endless[0][0] = endless
try { endless.name } catch (StackOverflowError e) { println 'endless' }
def grid = [[1, 2], [3, 4]]
grid[1][0] += grid[0][1]
println grid

// What is added later counts from then on.
class Late { def x = 'field' }
class Early { static getX(Late self) { 'category' } }
def seen = []
for (int n = 0; n < 4; n++) {
    def read = { new Late().x }
    seen << (n == 1 ? use(Early) { read() } : read())
    if (n == 2) Late.metaClass.getX = { -> 'added' }
}
println seen
println(null ?: seen[0] ?: 'none')
