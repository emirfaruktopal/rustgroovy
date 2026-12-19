import groovy.transform.Immutable

// A rule DSL with traits, @Immutable values and a closure delegate.
@Immutable
class Order {
    String customer
    int amount
    boolean member
}

trait Named {
    String name
    String describe() { "rule $name" }
}

trait Discount {
    abstract int percent(Order order)
    int price(Order order) { order.amount * (100 - percent(order)) / 100 }
}

class MemberRule implements Named, Discount {
    int percent(Order order) { order.member ? 10 : 0 }
}

class BulkRule implements Named, Discount {
    int percent(Order order) { order.amount >= 100 ? 20 : 0 }
}

class Rules {
    List rules = []
    def rule(String name, Discount made) {
        made.name = name
        rules << made
    }
    def best(Order order) { rules.min { it.price(order) } }
}

def engine = new Rules()
engine.with {
    rule 'members', new MemberRule()
    rule 'bulk', new BulkRule()
}
[new Order('ann', 50, true), new Order('bob', 200, false), new Order(customer: 'cy', amount: 10)].each { order ->
    def chosen = engine.best(order)
    println "$order -> ${chosen.describe()} ${chosen.price(order)}"
}
println new Order('ann', 50, true) == new Order(customer: 'ann', amount: 50, member: true)
try {
    new Order('ann', 50, true).amount = 1
} catch (ReadOnlyPropertyException e) {
    println e.message
}
