import java.util.concurrent.Callable
import java.util.function.Function
import java.util.function.Predicate
import java.util.function.Supplier

interface Operation {
    int apply(int a, int b)
}

interface Named {
    String getName()
    default String greet() { "Hello, $name" }
}

interface Several {
    def first()
    def second(x)
}

Operation add = { a, b -> a + b }
println add.apply(1, 2)
println add(3, 4)
Operation half = { a, b -> a / b }
println half.apply(7, 2)
println add instanceof Operation
println add instanceof Closure

Runnable run = { println 'running'; 7 }
run.run()
println run()
println run instanceof Closure
Callable call = { 7 }
println call.call()

Named named = { 'Ada' }
println named.name
println named.greet()
def several = { x -> "got $x" } as Several
println several.first()
println several.second(2)

Comparator<String> byLength = { a, b -> a.size() <=> b.size() }
def words = ['ccc', 'a', 'bb']
println byLength.compare('a', 'bb')
println words.toSorted(byLength)
println words.max(byLength)
Predicate<Integer> even = { it % 2 == 0 }
println even.test(4)
Function<String, Integer> size = String.&size
println size.apply('four')
Supplier<List> make = { [] }
println make.get() << 1

def twice(Operation o, int n) { o.apply(o.apply(n, n), n) }
println twice({ a, b -> a * b }, 3)

def kind(Closure c) { 'closure' }
def kind(Runnable r) { 'runnable' }
println kind { }
def count(Supplier s) { 'supplier' }
def count(Function f) { 'function' }
println count { -> 1 }

class Button {
    private List<Runnable> listeners = []
    Runnable last

    void onClick(Runnable listener) { listeners << listener; last = listener }
    void click() { listeners*.run() }
}
def button = new Button()
button.onClick { println 'clicked' }
button.click()

Operation failing = { a, b -> throw new IllegalStateException("$a$b") }
try {
    failing.apply(1, 2)
} catch (IllegalStateException e) {
    println e.message
}
try {
    Several wrong = { 1 }
} catch (org.codehaus.groovy.runtime.typehandling.GroovyCastException e) {
    println e.message.replaceAll('[$]_run\\w+(@\\w+)?', '')
}
