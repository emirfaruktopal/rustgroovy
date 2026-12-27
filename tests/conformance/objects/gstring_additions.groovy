// A GString passes calls that it does not know on to its String, so it finds
// what metaClass and categories add to String.
def attempt(Closure code) {
    try {
        println code()
    } catch (MissingMethodException | MissingPropertyException e) {
        println "${e.class.simpleName}: ${e.message.readLines().first()}"
    }
}

def x = 5
int runs = 0
def lazy = "n${-> ++runs}"

String.metaClass.shout = { -> delegate.toUpperCase() + '!' }
String.metaClass.shout = { int n -> delegate * n }
String.metaClass.kind = { -> delegate.getClass().simpleName }
String.metaClass.static.make = { -> 'static' }
String.metaClass.getFoo = { -> "foo of $delegate" }
String.metaClass.join = { a -> "joined with $a" }

attempt { "a$x".shout() }
attempt { "a$x".shout(2) }
attempt { "a$x".kind() }
attempt { "a$x".make() }
attempt { "a$x".join(1) }
attempt { "a$x"?.kind() }
attempt { "a$x"."${'kind'}"() }
attempt { "a$x".with { shout() } }
attempt { ["a$x", 'b']*.kind() }
attempt { "a${"b$x".shout()}".shout() }
attempt { (1..3).collect { "k$it".shout(it) } }
attempt { [lazy.shout(), runs] }

println '-- not found'
attempt { "a$x".shout('q') }
attempt { "a$x".nothing() }

println '-- properties are not passed on'
attempt { "a$x".getFoo() }
attempt { 'a5'.foo }
attempt { "a$x".foo }

println '-- own methods go first'
String.metaClass.size = { -> 99 }
String.metaClass.toUpperCase = { -> 'UP' }
attempt { ["a$x".size(), 'a5'.size()] }
attempt { ["a$x".toUpperCase(), 'a5'.toUpperCase()] }

println '-- additions to the classes above go first'
String.metaClass.both = { -> 'String' }
GString.metaClass.both = { -> 'GString' }
attempt { ["a$x".both(), 'a5'.both()] }
Object.metaClass.other = { String s -> 'Object' }
String.metaClass.other = { int n -> 'String' }
attempt { ["a$x".other('s'), "a$x".other(1)] }

println '-- categories'
class Words {
    static cat(String s) { "cat ${s.getClass().simpleName}" }
    static cat(String s, int n) { s * n }
    static trim(String s) { 'cat trim' }
    static shout(String s) { 'cat shout' }
    static pick(GString s) { 'GString' }
    static pick(String s) { 'String' }
}

use(Words) {
    attempt { ["a$x".cat(), "a$x".cat(2)] }
    attempt { [lazy.cat(), runs] }
    attempt { ["a$x ".trim(), 'a5 '.trim()] }
    attempt { ["a$x".shout(), "a$x".shout(2)] }
    attempt { ["a$x".pick(), 'a5'.pick()] }
    attempt { "a$x".with { cat() } }
    attempt { "a$x".cat('q') }
}
attempt { "a$x".cat() }
