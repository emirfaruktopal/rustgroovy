// Cases match with `isCase`: classes match instances, and execution falls through.
def describe(value) {
    switch (value) {
        case null: return 'null'
        case 1: return 'one'
        case 2.0: return 'two'
        case 'text': return 'text'
        case Integer: return 'int'
        case Number: return 'number'
        case String: return 'string'
        default: return 'other'
    }
}
println describe(null)
println describe(1)
println describe(1L)
println describe(2)
println describe(3)
println describe(3.5)
println describe('text')
println describe('more')
println describe("${'te'}xt")
println describe(true)

switch (2) {
    case 1: println 'one'
    case 2: println 'two'
    case 3: println 'three'
        break
    case 4: println 'four'
}
switch ('x') {
    case 'y': println 'y'
    default: println 'default'
}
