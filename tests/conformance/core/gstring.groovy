// Plain placeholders are evaluated at once, closures on each use.
def x = 1
def eager = "x=${x}"
def lazy = "x=${-> x}"
x = 2
println eager
println lazy
println "$x.class.name \$x ${x + 1}"
