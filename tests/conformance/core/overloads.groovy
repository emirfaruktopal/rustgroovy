// Overloads are chosen by the classes of the values, not of the variables.
def f(Object x) { 'Object' }
def f(Number x) { 'Number' }
def f(Integer x) { 'Integer' }
def f(String x) { 'String' }
Object o = 1
println f(o)
println f(1L)
println f(1.5)
println f('a')
println f("a${1}")
println f(true)
println f(null)

def g(int a, b) { 'int, Object' }
def g(a, long b) { 'Object, long' }
def g(a, b, c = 3) { "Object, Object, $c" }
println g(1, 'x')
println g('x', 1)
println g('x', 'y')
println g('x', 'y', 'z')

def h(long x) { "long $x" }
def h(double x) { "double $x" }
println h(1)
println h(1.5f)
println h(2.5)
