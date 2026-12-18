// Inner and nested classes reach the members of the class around them.
class Outer {
    private int x = 3
    int y = 4
    private secret() { 'secret' }
    static class Nested { def f() { 'nested' } }
    class Inner {
        def sum() { x + y }
        def call() { secret() }
        def change() { x = 5 }
    }
    def inner() { new Inner() }
    def x() { x }
}
println new Outer.Nested().f()
def o = new Outer()
def i = o.inner()
println i.sum()
println i.call()
i.change()
println o.x()
i.missing
