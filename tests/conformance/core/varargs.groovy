def names(String... names) { "${names.length} ${names.join('|')}" }
def tagged(String tag, Object... rest) { "$tag $rest" }
int total(int... numbers) { numbers.sum() ?: 0 }
def choose(Object one) { "one $one" }
def choose(Object... many) { "many ${many.length}" }

println names()
println names('a')
println names('a', "b${1}")
println names('x,y'.split(','))
println tagged('t')
println tagged('t', 1, [2], null)
println total()
println total(1, 2, 3)
println choose(1)
println choose(1, 2)
println choose()

class Log {
    List lines = []

    Log(String... lines) { this.lines.addAll(lines) }
    static of(Object... items) { new Log(*items*.toString()) }
}
println new Log('a', 'b').lines
println Log.of(1, 2.5, null).lines

def last = { String first, Object... others -> others ? others[-1] : first }
println last('x')
println last('x', 1, 2)

// A single list takes the place of the arguments.
def pair(String a, String b) { "$a+$b" }
println pair(['p', 'q'])
try {
    println total('1')
} catch (MissingMethodException e) {
    println e.message.readLines()[0]
}
