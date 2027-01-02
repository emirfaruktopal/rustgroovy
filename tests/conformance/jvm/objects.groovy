import java.util.concurrent.atomic.*
import java.util.concurrent.TimeUnit as Unit
import java.util.zip.CRC32

// Objects, constructors and methods with and without a result.
def random = new Random(42)
println random.nextInt(100)
println random.nextInt(5, 10)
println random.nextLong()
println random.nextDouble()
println random.nextBoolean()
random.setSeed(42)
println random.nextInt(100)

def crc = new CRC32()
crc.update(65)
println crc.getValue()
println crc.getValue().class

def words = new StringTokenizer("a b${'c'} ç€😀")
while (words.hasMoreTokens()) println words.nextToken()

// The same object is always the same value.
def reference = new AtomicReference('x')
def same = new AtomicReference(reference)
println same.get().is(reference)
println reference.getAndSet(null)
println reference.get()

// Classes, nested classes and constants of an enum.
println random.class
println random.getClass() == Random
println random instanceof Random
println Random.name + ' ' + Random.simpleName
println Base64.Encoder.isInstance(Base64.getEncoder())
println Base64.Encoder.name + ' ' + Base64.Encoder.simpleName
println Unit.valueOf('SECONDS').toMillis(5)
println Unit.valueOf('DAYS') > Unit.valueOf('HOURS')

// Groovy adds methods to every object, and closures find those of Java.
println new Random(1).with { nextInt(9) + nextInt(8) }
println new StringJoiner('-').tap { add('a'); add('b') }
def name = 'nextInt'
println new Random(3)."$name"(50)
println((1..3).collect { new Random(it).nextInt(10) })
def next = new Random(5).&nextInt
println next(100)
println([Optional.of(3)].collect(Optional.&get))
println([new LinkedList([1, 2])].collect(List.&size))
println([new ArrayDeque([1, 2])].collect(Deque.&peekFirst))
println([java.nio.file.Paths.get('/a/b')].collect(java.nio.file.Path.&getFileName))

class Dice {
    Random random
    int sides = 6
    int roll() { random.nextInt(sides) + 1 }
    String toString() { "Dice with $sides sides" }
}
def dice = new Dice(random: new Random(7))
println dice
println((1..5).collect { dice.roll() })

Random.metaClass.half = { -> delegate.nextInt(2) == 0 }
println new Random(1).half()
