// Which methods of categories read properties, and of which values.
def attempt(Closure code) {
    try {
        println code()
    } catch (MissingPropertyException | IllegalArgumentException | NullPointerException e) {
        println "${e.class.simpleName}: ${e.message.readLines().first()}"
    }
}

class Pair {
    def own = 'own'
    boolean isMine() { true }
}

class Checks {
    static boolean isOk(String s) { true }
    static Boolean isBoxed(String s) { true }
    static isUntyped(String s) { 'untyped' }
    static getTwo(String s) { 'get two' }
    static boolean isTwo(String s) { true }
    static boolean isArg(String s, int n) { true }
    static boolean isEmpty(String s) { true }
    static boolean isBig(Integer n) { n > 3 }
    static boolean isURL(String s) { true }
    static boolean isOwn(Pair p) { true }
    static boolean isMine(Pair p) { false }
}

attempt { 'a'.ok }
use(Checks) {
    attempt { ['a'.ok, 'a'?.ok, 'a'."${'ok'}", 'a'.with { ok }] }
    attempt { ['a', 'b']*.ok }
    attempt { ['a', 'b'].ok }
    attempt { 'a'.boxed }
    attempt { 'a'.untyped }
    attempt { 'a'.two }
    attempt { 'a'.arg }
    attempt { 'a'.empty }
    attempt { [5.big, 2.big] }
    attempt { 'a'.URL }
    attempt { [new Pair().own, new Pair().mine] }
    attempt { 5.ok }
    attempt { null.ok }
}

println '-- several categories'
class Is { static boolean isOk(String s) { true } }
class IsNot { static boolean isOk(String s) { false } }
class Get { static getOk(String s) { 'get' } }
class GetNumber { static getOk(Integer n) { 'number' } }

use(Is, Get) { attempt { 'a'.ok } }
use(Get, Is) { attempt { 'a'.ok } }
use(Is, IsNot) { attempt { 'a'.ok } }
use(IsNot, Is) { attempt { 'a'.ok } }
use(Is) { use(Get) { attempt { 'a'.ok } } }
use(Is, GetNumber) { attempt { 'a'.ok } }
use(GetNumber, Is) { attempt { 5.ok } }
use(Get) {
    use(GetNumber) { }
    attempt { 'a'.ok }
    use(Is) { }
    attempt { 'a'.ok }
}
use(Get) { attempt { 'a'.ok } }

println '-- GStrings'
class Texts {
    static getKind(String s) { "$s ${s.getClass().simpleName}" }
    static boolean isOk(String s) { true }
    static getPick(GString s) { 'GString' }
    static getPick(String s) { 'String' }
    static getAny(Object o) { o.getClass().simpleName }
    static getBytes(String s) { 'category' }
    static getEmpty(String s) { 'category' }
}

def x = 5
int runs = 0
def lazy = "n${-> ++runs}"
use(Texts) {
    attempt { "a$x".kind }
    attempt { "a$x"?.kind }
    attempt { "a$x".ok }
    attempt { ["a$x".pick, 'a5'.pick] }
    attempt { "a$x".any }
    attempt { ["a$x".bytes.length, 'a5'.bytes] }
    attempt { "a$x".empty }
    attempt { [lazy.kind, runs] }
    attempt { ["a$x", 'b'].collect { it.kind } }
    attempt { "a$x".nothing }
    attempt { ["a$x"]*.kind }
    attempt { "a$x".with { kind } }
    attempt { "a$x"."${'kind'}" }
}
attempt { "a$x".kind }
