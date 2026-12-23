// The class of a cast decides which method a call means, not the value.
class Shape {
    def made

    Shape() {}
    Shape(byte x) { made = 'byte' }
    Shape(Comparable x) { made = 'Comparable' }
    Shape(IOException x) { made = 'IOException' }
    Shape(Exception x) { made = 'Exception' }
    Shape(int a, byte b) { this((byte) b) }

    def pick(byte x) { 'byte' }
    def pick(Comparable x) { 'Comparable' }
    def pick(String x) { 'String' }
    def pick(IOException x) { 'IOException' }
    def pick(Exception x) { 'Exception' }

    def only(Comparable x) { 'only' }
    static fixed(Comparable x) { 'fixed' }
    static either(byte x) { 'byte' }
    static either(Object x) { 'Object' }

    def implicit() { fixed((byte) 1) }
    def inside(x) { [pick((byte) x), this.pick(x as byte), { -> pick((byte) x) }(), pick(x)] }
}

class Round extends Shape {
    Round(byte x) { super((byte) x) }
    def pick(byte x) { 'Round ' + super.pick((byte) x) }
}

def pick(byte x) { 'byte' }
def pick(Comparable x) { 'Comparable' }
def pick(Exception x) { 'Exception' }
def pick(IOException x) { 'IOException' }

def report(Closure code) {
    try {
        println code()
    } catch (GroovyRuntimeException e) {
        println e.class.simpleName
    }
}

def shape = new Shape()
def error = new FileNotFoundException('gone')
byte small = 1

report { [pick((byte) 1), pick(1 as byte), pick(small), pick((Exception) error), pick(error)] }
report { [shape.pick((byte) 1), shape.pick(small), shape?.pick((byte) 1)] }
report { [shape.pick((String) null), shape.pick((IOException) null)] }
report { [shape.pick((Exception) error), shape.pick(error)] }
report { shape."${'pick'}"((byte) 1) }
report { [shape, shape]*.pick((byte) 1) }
report { shape.inside(1) }
report { new Round((byte) 1).with { [made, pick((byte) 1)] } }
report { [new Shape((byte) 1), new Shape((Exception) error), new Shape(1, (byte) 2)]*.made }

// Only objects try again with the value if nothing fits the cast.
report { shape.only((byte) 1) }
report { Shape.fixed((byte) 1) }
report { Shape.fixed(small) }
report { shape.fixed((byte) 1) }
report { shape.implicit() }
report { [Shape.either((byte) 1), Shape.either((char) 65), Shape.either((String) null)] }
def closure = { Comparable x -> 'closure' }
report { closure(small) }
report { closure((byte) 1) }
