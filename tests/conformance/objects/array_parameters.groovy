class Matrix {
    private int[][] cells
    static final String[] NAMES = ['a', 'b']
    static int[] counts = new int[2]
    String[] tags = ['x']
    int[] even

    Matrix(int size) { cells = new int[size][size] }
    int getAt(int row, int column) { cells[row][column] }
    Matrix fill(int... values) {
        values.eachWithIndex { value, i -> cells[i.intdiv(cells.length)][i % cells.length] = value }
        this
    }
    int[] row(int index) { cells[index] }
    String[] texts() { [1, 'b'] }
    Matrix multiply(Matrix other) {
        def result = new Matrix(cells.length)
        for (int i = 0; i < cells.length; i++)
            for (int j = 0; j < cells.length; j++)
                for (int k = 0; k < cells.length; k++)
                    result.cells[i][j] += cells[i][k] * other.cells[k][j]
        result
    }
    String toString() { cells.collect { it.join(' ') }.join('/') }
}

def m = new Matrix(2).fill(1, 2, 3, 4)
println m * m
println m.row(1)
println m[1, 0]
println m.texts() + ' ' + m.texts().class
m.tags = ['p', 5]
m.tags[0] = 7
println m.tags
m.even = [2, 4]
m.even[1]++
println m.even
Matrix.counts[1] += 4
println "$Matrix.counts ${Matrix.NAMES.length}"

def kind(int[] x) { "int[] ${x.length}" }
def kind(String[] x) { "String[] ${x.length}" }
def kind(Object x) { 'Object' }
println kind([1, 2] as int[])
println kind(['a'] as String[])
println kind([1, 2])
println kind(1, 2, 3)
println kind('a', 'b')
println kind('a')

def all(Object[] x) { x.length }
println all(1, 'a', null)
println all([1, 2] as String[])
println all([1, 2] as int[])
def rest(String name, int... x) { "$name $x" }
println rest('none')
println rest('two', 1, 2)
println rest('array', [3, 4] as int[])
println rest('spread', *([5, 6] as int[]))

def closure = { int[] x, String s = 'd' -> x.sum() + s }
println closure([1, 2] as int[])
println closure([1, 2] as int[], 'z')
def length = { String[] x -> x.length }
println length('a', 'b')

interface Shape { double[] sides() }
class Square implements Shape { double[] sides() { [1, 2] } }
println new Square().sides()
trait Counted { int[] data = [1, 2]; int total() { data.sum() } }
class Box implements Counted { }
def box = new Box()
box.data = [5, 6]
println box.total()
enum Op {
    ADD([1, 2] as int[]), SUB([3] as int[])
    final int[] codes
    Op(int[] codes) { this.codes = codes }
}
Op[] ops = Op.values()
println ops.length + ' ' + ops[0].codes + ops[1].codes
int[] squares(int n) { int[] r = new int[n]; for (i in 0..<n) r[i] = i * i; return r }
println squares(4)
String[] none() { null }
println none()
println 'k=v'.split('=').class
