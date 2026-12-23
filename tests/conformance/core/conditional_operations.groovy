// `?:` converts both results to a common number type. Groovy knows the types of
// operators only in closures, and those of fields only without `this`.

def show(Object... values) {
    println values.collect { "$it ${it.class.simpleName}" }.join(', ')
}

int i = 3
show(true ? i + 1 : 1.5d, true ? -i : 1.5d, true ? i++ : 1.5d)

def inside = {
    int n = 3
    long big = 4
    Integer boxed = 5
    show(true ? n + 1 : 1.5d, false ? 1.5d : n * n, true ? n - 1 : big, n % 2 ?: 1.5d)
    show(true ? -n : 1.5d, true ? ~n : 1.5d, true ? -1 : 1.5d)
    show(true ? boxed + 1 : 1.5d, true ? n / 2 : 1.5d, true ? n ** 2 : 1.5d)
    show(true ? n << 1L : 1.5d, true ? n <=> 1 : 1.5d, true ? (n += 1) : 1.5d)
    show(true ? n++ : (Double) 1.5, true ? n + big : 1.5f, true ? 1 + 2 : 1.5d)
    show(true ? (n + 1) * 2 : 1.5d, true ? (true ? n + 1 : 1) : 1.5d)
}
inside()

// A captured variable is an object, but not a captured parameter.
def captured = { show(true ? i + 1 : 1.5d, true ? i : 1.5d) }
captured()
def outer(int p) {
    show(true ? p + 1 : 1.5d);
    { -> show(true ? p + 1 : 1.5d, true ? -p : 1.5d) }()
}
outer(1)
def (int first, second) = [1, 2]
def several = { show(true ? first + 1 : 1.5d, true ? first : 1.5d) }
several()

class Base {
    int inherited = 1
    private int hidden = 2
}

class Fields extends Base {
    int own = 3
    static int shared = 4

    def direct() {
        [true ? own : 1.5d, true ? this.own : 1.5d, true ? own + 1 : 1.5d,
         true ? -own : 1.5d, true ? inherited : 1.5d]
    }

    def closure() {
        { -> [true ? own + 1 : 1.5d, true ? this.own + 1 : 1.5d, true ? shared + 1 : 1.5d,
              true ? -own : 1.5d, true ? inherited + 1 : 1.5d] }()
    }
}
show(*new Fields().direct())
show(*new Fields().closure())

trait Counted {
    int count = 5

    def direct() { [true ? count : 1.5d, { -> true ? count + 1 : 1.5d }()] }
}

class Counter implements Counted {
    def own() { [true ? count : 1.5d, { -> true ? count + 1 : 1.5d }()] }
}
show(*new Counter().direct())
show(*new Counter().own())
