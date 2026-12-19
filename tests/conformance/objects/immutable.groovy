import groovy.transform.*

def attempt(String label, Closure action) {
    try {
        println "$label: ${action()}"
    } catch (e) {
        println "$label: ${e.class.name}: ${e.message}"
    }
}

enum Colour { RED, GREEN }

@Immutable
class Tag {
    String text
}

@Immutable
class Item {
    static int instances = 0
    String name
    int count
    boolean done
    BigDecimal price
    Colour colour
    Tag tag
}

def item = new Item('pen', 2, true, 1.5, Colour.RED, new Tag('new'))
println item
println new Item(name: 'cup', colour: Colour.GREEN)
println new Item()
println new Item(null)
println item == new Item('pen', 2, true, 1.5, Colour.RED, new Tag('new'))
println item == new Item('pen', 3, true, 1.5, Colour.RED, new Tag('new'))
println item.hashCode() == new Item('pen', 2, true, 1.5, Colour.RED, new Tag('new')).hashCode()
println new Tag('a').hashCode()
println Item.instances
attempt('set') { item.name = 'other' }
attempt('set count') { item.count = 4 }
attempt('setter') { item.setName('other') }
attempt('unknown name') { new Item(nme: 'x') }
attempt('some arguments') { new Item('pen') }
attempt('converted') { new Tag(text: 5).text.getClass().name }
println item.name + ' ' + item.count + ' ' + item.done + ' ' + item.tag.text
