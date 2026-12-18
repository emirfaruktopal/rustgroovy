// Enums with constructors, methods and constant bodies.
enum Color {
    RED('r'), GREEN('g')
    final String code
    Color(String code) { this.code = code }
}
println Color.GREEN.code
println Color.values()
println Color.RED.ordinal()
println Color.RED < Color.GREEN
println Color.valueOf('RED').name()
switch (Color.GREEN) {
    case Color.RED: println 'red'; break
    case Color.GREEN: println 'green'
}
for (c in Color) print c
println()

enum Op {
    PLUS { def apply(a, b) { a + b } },
    TIMES { def apply(a, b) { a * b } }
    abstract apply(a, b)
}
println Op.PLUS.apply(2, 3)
println Op.values()*.apply(3, 4)
println Op.valueOf('NOPE')
