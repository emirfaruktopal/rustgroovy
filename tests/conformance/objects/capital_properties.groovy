// A name with a capital letter finds the property without it, but only to read it.
class Base {
    int size = 3
    String Title = 'title'
    static int total = 4
    private int hidden = 5
    public int open = 6
    boolean isReady() { true }
    def own() { this.Hidden + Size }
}

class Sub extends Base {
    def extra = 'extra'
    def propertyMissing(String name) { "missing $name" }
}

class Writes {
    int a = 1
    def seen
    def propertyMissing(String name, value) { seen = "$name=$value" }
}

def attempt = { action ->
    try {
        println action()
    } catch (MissingPropertyException | MissingMethodException e) {
        println "${e.class.simpleName}: ${e.message}"
    }
}

def base = new Base()
println([base.Size, base.Title, base.title, base.Total, base.Open, base.Ready, Base.Total, Base.Name])
println([base.own(), base['Size'], base."${'Size'}", base?.Size, [base]*.Size, [base].Size])
println([new Sub().Size, new Sub().Extra, new Sub().Other])
attempt { base.Class }
attempt { base.Other }

attempt { base.Size = 7 }
attempt { base.Size += 1 }
attempt { new Base(Size: 7) }
base.Title = 'new'
println "$base.size $base.title"
def writes = new Writes()
writes.A = 2
println "$writes.a $writes.seen"

def file = new File('directory/name.txt')
println([file.Name, file.Directory, file.ParentFile.Path, 'ab'.Bytes, [1].Empty, ['ab'].Bytes, (1..3).To])
println([new RuntimeException('text').Message, java.time.LocalDate.of(2024, 1, 2).Year, String.SimpleName])
println([[Empty: 5].Empty, [:].Empty, [Size: 5].Size, [size: 5].Size])
attempt { 5.Class }
attempt { file.Namee }

// Only objects of Groovy classes have `getProperty`.
class Failure extends Exception {
    int code = 8
    Failure(String message) { super(message) }
}

println([base.getProperty('size'), base.getProperty("${'open'}"), base.getProperty('Size')])
println([new Failure('text').getProperty('code'), new Failure('text').getProperty('message')])
println({ -> 1 }.getProperty('maximumNumberOfParameters'))
attempt { 5.getProperty('class') }
attempt { 'a'.getProperty('bytes') }
attempt { [1].getProperty('empty') }
attempt { [a: 1].getProperty('a') }
attempt { file.getProperty('name') }
attempt { new RuntimeException('text').getProperty('message') }
