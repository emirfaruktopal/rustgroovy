// The message of a failed assertion shows the values of the parts of its
// condition below them.

enum Color { RED, GREEN }

class Point {
    int x, y
    static int created = 0

    String toString() { "($x, $y)" }

    def check() {
        assert x + y == created
    }
}

class Note {
    String toString() { 'first line\nsecond line' }
}

def show(Closure code) {
    try {
        code()
        println 'held'
    } catch (AssertionError e) {
        println e.message
    }
    println '--'
}

def a = 3, b = 22, c = 333
def name = 'it\'s\t"x"\\'
def list = [1, [2, 'two'], [k: 'v']]
def map = [a: [b: null]]
def p = new Point(x: 1, y: 2)

show { assert (a + 2) * 2 == 7 }
show { assert a + b + c == 0 }
show { assert name.size() == 3 }
show { assert name == "$a" }
show { assert "a${b + 1}" == 'b' }
show { assert list[1][1].toUpperCase() == 'TWO!' }
show { assert list.contains(3) }
show { assert map.a.b }
show { assert map?.a?.b?.size() == 1 }
show { assert a > b && b > 0 }
show { assert a < b && b < 0 }
show { assert a == 1 || b == 2 || !c }
show { assert -a == a }
show { assert a in [1, 2] }
show { assert a instanceof String }
show { assert a.class == String }
show { assert (a = 5) == 6 }
show { assert a == 5 }
show { assert p.x == p.y }
show { assert p == null }
show { p.check() }
show { assert new Note() == null }
show { assert Color.RED == Color.GREEN }
show { assert Math.max(a, b) == c }
show { assert [a, b]*.toString() == [] }
show { assert (1..a) == [1] }
show { assert list.collect { it } == null }
show { assert { -> a * 2 }() == 0 }
show { assert a as String == '6' }
show { assert 1.5 + a == 0 }
show { assert 'é' + a == 0 }
show { assert false }
show { assert null }
show { assert a == 1 : null }
show {
    assert a ==
        b /* comment */ &&
      c
}
show { assert [1].every { assert it == 2; true } }
show { assert a == 6 || b }
