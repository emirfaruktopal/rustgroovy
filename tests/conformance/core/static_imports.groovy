import static java.lang.Math.PI
import static java.lang.Math.max
import static java.lang.Math.min as smaller
import static java.lang.Integer.parseInt
import static java.util.Locale.*
import static Tools.*
import static Color.*

class Tools {
    static int count = 1
    static final NAME = 'tools'
    static twice(x) { x * 2 }
    static all(Object... values) { values.length }
    static getAnswer() { 42 }
}

enum Color { RED, GREEN }

println PI
println max(3, 7) + smaller(3, 7)
println(['4', '5'].collect { parseInt(it) }.sum())
println ENGLISH
println "$NAME ${twice(4)} ${all()} ${all(1, 2, 3)} $answer"
println values().toList()
println valueOf('GREEN')
println switch (GREEN) { case RED -> 'r'; case GREEN -> 'g' }

count = 5
println Tools.count

// The code's own members come first, if they take as many arguments.
def max(a) { "own $a" }
println max(1) + ' ' + max(1, 2)
class Own {
    def PI = 3
    def twice(x) { "own $x" }
    def test() { [PI, twice(1), max(8, 9), NAME] }
}
println new Own().test()
def twice = { "local $it" }
println twice(1)

try { max(1, 2, 3) } catch (MissingMethodException e) { println e.message.readLines()[0] }
