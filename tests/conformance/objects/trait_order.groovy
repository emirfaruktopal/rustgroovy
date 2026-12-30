// The fields and initializers of a class come before the fields of its traits.
// The last trait comes first, and the final fields of each are ordered by name.
class Log {
    static entries = []

    static add(entry) {
        entries << entry
        entry
    }
}

def show = { title, object ->
    println "$title: ${Log.entries}"
    println "  ${object.who()}"
    Log.entries.clear()
}

trait Named {
    static size = Log.add('static size')
    static final MIN = Log.add('static MIN')
    static count = Log.add('static count')
    static final MAX = Log.add('static MAX')
    def title = Log.add('title')
    final zone = Log.add('zone')
    def code = Log.add('code')
    final area = Log.add('area')

    def who() { 'named' }
}

trait Aged {
    static years = Log.add('static years')
    static final LIMIT = Log.add('static LIMIT')
    def age = Log.add('age')

    def who() { 'aged' }
}

class Person implements Named, Aged {
    static first = Log.add('static first')
    static { Log.add("block $MAX $size") }
    static last = Log.add('static last')
    def own = Log.add('own');

    { Log.add("initializer $title $area") }

    Person() { Log.add("constructor $title $area") }
}

class Reversed implements Aged, Named { }

enum Level implements Aged {
    LOW

    static other = Log.add('static other')
    static { Log.add('block') }
}

show('class', new Person())
show('reversed', new Reversed())
show('enum', Level.LOW)

println '-- inherited traits'
trait Older extends Aged {
    def older = Log.add('older')
}

trait Both extends Named implements Aged {
    def both = Log.add('both')
}

class First implements Older, Aged { }

class Second implements Aged, Older { }

class Third implements Both { }

class Child extends Person implements Older { }

show('first', new First())
show('second', new Second())
show('third', new Third())
show('child', new Child())

println '-- values'
trait Settings {
    static level = 1
    static names = ['trait']
    static final BASE = 5
    static final ABOVE = [BASE]
    static final TOTAL = BASE
    def limit = 10
    def doubled = limit * 2
}

class Custom implements Settings {
    static seen = level
    static { level = 7; names = ['class'] }
    static { seen = [seen, level, BASE] }
    def before = limit;

    { limit = 99 }
}

println([Custom.seen, Custom.level, Custom.names])
println([Custom.BASE, Custom.ABOVE, Custom.TOTAL])
def custom = new Custom()
println([custom.before, custom.limit, custom.doubled])
println new Custom(limit: 3).with { [limit, doubled] }
