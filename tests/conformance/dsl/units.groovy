import groovy.transform.Canonical

// Units on numbers with metaClass and categories.
@Canonical
class Distance {
    BigDecimal metres

    Distance plus(Distance other) { new Distance(metres + other.metres) }
    String toString() { "${metres} m" }
}

Integer.metaClass.getMetres = { -> new Distance(delegate) }
Integer.metaClass.getKm = { -> new Distance(delegate * 1000) }

println 5.metres
println 2.km + 300.metres
println([1.km, 2.km].sum())

class Money {
    static String getEuro(Integer self) { "€$self" }
    static String times(String self, Distance d) { "$self per ${d.metres} m" }
}

use(Money) {
    println 3.euro
    println 3.euro.times(1.km)
}
try {
    3.euro
} catch (MissingPropertyException e) {
    println 'no euro outside use'
}
