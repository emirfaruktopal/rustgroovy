// Reading a property that only has a setter.
class Lamp {
    private hidden = 1
    def both = 2
    void setLevel(int level) { }
    void setURL(address) { }
    void setHidden(value) { }
    void setPair(a, b) { }
    static void setShared(value) { }
    def inside() { level }
}
class Child extends Lamp { }
class Lenient {
    void setLevel(level) { }
    def propertyMissing(String name) { "missing $name" }
}
class Outer {
    def size = 'outer'
    class Inner {
        void setSize(size) { }
        def read() { size }
    }
}

def show(name, code) {
    try {
        println "$name: ${code()}"
    } catch (MissingPropertyException e) {
        println "$name: $e.property, ${e.message.readLines()[0]}"
    }
}

def lamp = new Lamp()
show('object') { lamp.level }
show('inside') { lamp.inside() }
show('subclass') { new Child().level }
show('index') { lamp['level'] }
show('getProperty') { lamp.getProperty('level') }
show('list') { [lamp].level }
show('spread') { [lamp]*.level }
show('with') { lamp.with { level } }
show('update') { lamp.level += 1 }
show('capitals') { lamp.URL }
show('other spelling') { lamp.Level }
show('field') { lamp.hidden }
show('field of superclass') { new Child().hidden }
show('two parameters') { lamp.pair }
show('static') { lamp.shared }
show('class') { Lamp.shared }
show('class, setter of objects') { Lamp.level }
show('class, property of objects') { Lamp.both }
show('propertyMissing') { new Lenient().level }
show('file') { new File('a').lastModified }

def inner = new Outer.Inner(new Outer())
show('inner') { inner.read() }
show('inner from outside') { inner.size }

Lamp.metaClass.setAdded = { value -> }
show('metaClass') { new Lamp().added }

lamp.level = 5
lamp.level
