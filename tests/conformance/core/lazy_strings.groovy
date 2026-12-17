// `${-> }` is evaluated each time, `${}` only once.
def n = 1
def eager = "n is ${n}"
def lazy = "n is ${-> n}"
n = 2
println eager
println lazy
n = 3
println lazy + '!'
println lazy.toString().length()
def calls = 0
def counted = "${-> ++calls}"
println "$counted $counted ${counted.length()} $calls"
println lazy == 'n is 3'
def map = [(lazy.toString()): 1]
println map['n is 3']
println "${{ 'closure' }()}"
