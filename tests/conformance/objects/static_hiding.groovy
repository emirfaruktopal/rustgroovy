class Shape {
    static String getLabel() { 'shape' }
    static String size() { 'none' }
    static void log(String text) { println "shape: $text" }
    static final code() { 1 }
    static join(Object... items) { "shape$items" }

    def direct() { [size(), code(), join(), join(1, 2)] }
    def explicit() { [this.size(), this.code()] }
    def inClosure() { [1].collect { size() } }
    def property() { [label, this.label] }
    static fromStatic() { [size(), getLabel()] }
    def first = size()
    def withDefault(value = size()) { value }

    class Part {
        def show() { size() }
    }
}

class Square extends Shape {
    static int getLabel() { 4 }
    @Override
    static int size() { 16 }
    static int log(String text) { println "square: $text"; text.size() }
    static code() { 'two' }
    static join(Object... items) { "square$items" }

    def own() { [size(), this.size(), label] }
}

class Tile extends Square {
    static List size() { [1, 2] }
}

println([Shape.label, Square.label, Tile.label])
println([Shape.getLabel(), Square.getLabel(), new Square().label])
println([Shape.size(), Square.size(), Tile.size()])
Shape.log('one')
println Square.log('two')
println([Shape.code(), Square.code(), Tile.code()])

// A call without a receiver means the method of the class that contains it.
for (object in [new Shape(), new Square(), new Tile()]) {
    println object.direct()
    println object.explicit()
    println object.inClosure()
    println object.property()
    println([object.first, object.withDefault()])
    println(new Shape.Part(object).show())
}
println([Shape.fromStatic(), Square.fromStatic(), new Tile().fromStatic()])
println([new Square(), new Tile()]*.size())
println new Square().own()

class Instance {
    String getName() { 'instance' }
    protected int area(int side) { side }
    final id() { 'final' }
    def all() { [name, getName(), area(2), id()] }
}

class Hiding extends Instance {
    static int getName() { 7 }
    static String area(int side) { "area $side" }
    static id() { 'static' }
}

println new Instance().all()
println new Hiding().all()
println([Hiding.name, Hiding.area(3), Hiding.id(), new Hiding().name])
