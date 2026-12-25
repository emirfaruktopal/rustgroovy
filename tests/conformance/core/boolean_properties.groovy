import groovy.json.JsonOutput
import groovy.transform.Canonical

// Groovy adds getX() and isX() for `boolean x`, unless the class has a getter for it.
class Wrapper { boolean x = true; Boolean isX() { false } }
class Untyped { def isX() { 'method' }; boolean x = true }
class Empty { boolean x = true; void isX() { println 'called' } }
class Same { boolean x = true; boolean isX() { false } }
class Getter { boolean x = true; def getX() { 'getter' } }
class Fixed { final boolean x = true; Boolean isX() { false } }

// isX() that returns `boolean` is preferred to getX().
class Flag { Boolean x = true; boolean isX() { false } }
class Text { String x = 'text'; boolean isX() { false } }
class Both { boolean isX() { false }; def getX() { 'getter' } }
class NoFlag { Boolean x = true; Boolean isX() { false } }
class Above { boolean isX() { false } }
class Below extends Above { Boolean x = true }
class Later extends NoFlagAbove { boolean isX() { false } }
class NoFlagAbove { Boolean x = true }

def call(Closure code) {
    try {
        code()
    } catch (MissingMethodException e) {
        "missing"
    }
}

def objects = [
    new Wrapper(), new Untyped(), new Empty(), new Same(), new Getter(), new Fixed(),
    new Flag(), new Text(), new Both(), new NoFlag(), new Below(), new Later(),
]
for (o in objects) {
    println "${o.getClass().simpleName}: ${o.x} ${call { o.getX() }} ${call { o.isX() }} ${o.with { x }} ${JsonOutput.toJson(o)}"
}
println objects*.x

// Only `super` reaches the method that the property hides.
class Sub extends Wrapper {
    def values() { [super.isX(), super.getX(), super.x, isX(), x] }
}
println new Sub().values()
class Defaults { boolean x = true; Boolean isX(int a = 1) { false } }
class SubDefaults extends Defaults {
    def values() { [super.isX(), super.isX(2), isX(), isX(2)] }
}
println new SubDefaults().values()

class Inside {
    Boolean x = true
    boolean isX() { false }
    def values() { [x, this.x, isX(), getX(), { -> x }()] }
}
println new Inside().values()

class Hidden { def x = 5; void getX() { println 'called' } }
println new Hidden().x

class Static { static boolean x = true; static Boolean isX() { false } }
println([Static.x, Static.isX(), Static.getX()])
class StaticFlag { static Boolean x = true; static boolean isX() { false } }
println([StaticFlag.x, StaticFlag.isX(), StaticFlag.getX()])
class StaticGetter { boolean x = true; static boolean isX() { false } }
println([new StaticGetter().x, call { new StaticGetter().getX() }])
class OptionalFlag { boolean x = true; boolean isX(int a = 1) { false } }
println([new OptionalFlag().x, call { new OptionalFlag().getX() }])

def flag = new Flag()
flag.x = false
println([flag.x, flag.getX()])
flag.x |= true
println([flag.x, flag.getX()])

@Canonical class Point { boolean x; Boolean isX() { false } }
println([new Point(true), new Point(true) == new Point(false)])
