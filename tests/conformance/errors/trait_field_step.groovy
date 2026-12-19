// Groovy's compiler rejects ++ and -- on the fields of a trait.
trait Counter {
    int count = 0
    def next() { count++ }
}
class Tally implements Counter {}
println new Tally().next()
