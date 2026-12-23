import java.math.MathContext

// Which method a call means, and what happens to the arguments.
println Objects.hash(1, 'a', null, 2.5)
println Objects.hash()
println Objects.toString(null)
println Objects.toString(null, 'default')
println Objects.requireNonNullElse(null, "a${1}".toString())
println Optional.of(3).orElse(4)
println Optional.empty().isPresent()
println OptionalInt.of(3).getAsInt()
println OptionalLong.of(3).getAsLong().class
println OptionalDouble.of(2).getAsDouble()
println Optional.of(12345678901234567890).get() + 1
println Optional.of(1.10).get()
println Optional.of('a' as char).get().class
println Optional.of(1.5f).get().class
println Optional.of(true).get()
println Optional.of(String).get()

// Equality, order, truth and text come from the object.
def id = UUID.fromString('123e4567-e89b-12d3-a456-426614174000')
def same = UUID.fromString("123e4567-e89b-12d3-a456-42661417400${0}")
def other = new UUID(1L, 2L)
println id == same
println id.is(same)
println id <=> other
println other < id
println id.hashCode() == same.hashCode()
println([id, other].sort())
println([(id): 'found'][same])
println([id, same, other].unique().size())
println id ? 'true' : 'false'
println "<$id>"
String text = id
println text.length()
switch (same) {
    case other: println 'other'; break
    case id: println 'id'; break
}
println new MathContext(5)
println new MathContext(5).getPrecision()
