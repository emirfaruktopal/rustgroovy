class Shape {
    int width
    int area() { width * width }
    static int doubled(int size) { size * 2 }
}
def shapes = (1..1000).collect { new Shape(width: it % 10) }
def words = shapes.collect { 'x' * it.width }
long total = 0
100.times {
    total += shapes.collect(Shape.&area).sum()
    total += words.collect(String.&length).collect(Shape.&doubled).sum()
    total += [words].collect(List.&size).sum()
}
println total
