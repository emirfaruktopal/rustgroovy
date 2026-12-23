// A variable with a primitive type that a closure uses is an object in Groovy,
// so it can be null. Its declaration decides that; parameters stay primitive.

def show(Closure code) {
    try {
        println code()
    } catch (RuntimeException e) {
        println "${e.class.simpleName}: ${e.message}"
    }
}

def map = [text: 'x', none: '', number: 300]

show { double d = map.missing; def c = { d }; [d, c()] }
show { boolean b = map.missing; def c = { b }; [b, c(), !b, b == null] }
show { int i = map.missing; def c = { i }; [i, c(), "$i"] }
show { char ch = map.missing; def c = { ch }; [ch, c()] }
show { long n = 2; def c = { n = map.missing }; c(); n }
show { float f = 1.5; def c = { f }; f = null; c() }
show { byte n; def c = { n }; def before = c(); n = map.missing; [before, c()] }

// Without a closure they are primitive.
show { double d = map.missing; d }
show { boolean b = map.missing; b }
show { int i = map.missing; i }

// A constant null is converted to the primitive type.
show { double d = null; def c = { d }; c() }
show { boolean b = null; def c = { b }; c() }
show { int i = null; def c = { i }; c() }

// Other values are converted as before, and without a value they are zero.
show { int i = map.text; def c = { i }; [i, i.class] }
show { boolean b = map.number; def c = { b }; [b, b.class] }
show { int i; double d; boolean b; def c = { [i, d, b] }; c() }
show { int i = 1; def c = { i++; i += 1.5; i }; [c(), i.class] }
show { int i = map.none; def c = { i }; i }

show { double d = map.missing; def c = { d }; d + 1 }
show { int i = map.missing; def c = { i }; int other = i; other }
show { double d = map.missing; def c = { d }; double other = d; other }
show { boolean b = map.missing; def c = { b }; boolean other = b; other }

show { def f = { double d -> def c = { d }; d = map.missing; c() }; f(1) }
show { def all = []; for (double d in [1, null]) { def c = { d }; all << c() }; all }
show { def (double d, x) = [map.missing, 1]; def c = { d }; c() }

Boolean flag = 'x'
println flag
flag = ''
println flag
