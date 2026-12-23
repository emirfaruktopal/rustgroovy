// `as` and `instanceof` bind more tightly than comparisons and `in`, but less
// tightly than arithmetic, shifts and ranges.

def show(value) { println "$value ${value.getClass().simpleName}" }

def five = 5
show(3 > 2 as String)
show(1 < 2 as String)
show(five <= '7' as int)
show('7' as int > five)
show('5' as int < 9 as String)
show('b' > 'a' as char)
show(98 > 'a' as char)
show(1 in '1' as List)
show(five !in [5] as List)
show(true in five instanceof Integer)
show(five < 9 in [true])
show(1 <=> 2 as String)
show(true == 1 instanceof Integer)
show([1] as Set == [1] as Set)
show(1 < '2' as int ? 'y' : 'n')

show('5' as int as String)
show(five as String instanceof String)
show(five !instanceof String == true)
show(1 + 2 as String)
show(1 << 2 as String)
show(-five as String)
show(!five as String)
show(1..3 as Set)
show(1..2 instanceof List)

try {
    show(1 < 2 as boolean)
} catch (IllegalArgumentException e) {
    println e.message
}
try {
    show(1 < 2 instanceof Boolean)
} catch (IllegalArgumentException e) {
    println e.message
}

show('7' as Integer < five)
show(five as Integer < five + 1 && five instanceof Integer)

// `(name) + -x` and `(name) - -x` read the `-` before `**`.
def map = [two: 2]
def same(x) { x }
show((five) + -2 ** 2)
show((five) - -five ** 2)
show((five) + -2.abs() ** 2)
show(1 + (five) + -2 ** 2)
show((map.two) + -2 ** 2)
show(five + -2 ** 2)
show((five + 0) + -2 ** 2)
show(same(five) + -2 ** 2)
show((five) * -2 ** 2)
show((map.two) + 1)
show((map.two) - 1)
show((java.lang.Integer) five)
