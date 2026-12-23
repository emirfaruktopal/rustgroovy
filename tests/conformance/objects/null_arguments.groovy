class Numbers {
    def f(BigDecimal x) { 'BigDecimal' }
    def f(Float x) { 'Float' }
    def g(BigDecimal x, int n = 1) { 'BigDecimal' }
    def g(Double x) { 'Double' }
    Integer h(BigInteger x) { 1 }
    String h(Integer x) { 'Integer' }
    static s(Integer x) { 'Integer' }
    static s(BigInteger x) { 'BigInteger' }
    def two(Float x, Integer y) { 1 }
    def two(BigDecimal x, Integer y) { 2 }
}
class More extends Numbers {
    def g(Float x) { 'Float' }
    def h(Long x) { 'Long' }
}
class Built {
    def by
    Built(BigDecimal x) { by = 'BigDecimal' }
    Built(Double x) { by = 'Double' }
}
def script(BigDecimal x) { 'BigDecimal' }
def script(Double x) { 'Double' }

def numbers = new Numbers()
println numbers.f(null)
println numbers.g(null)
println numbers.h(null)
println numbers.two(null, 1)
println numbers.two(null, null)
println numbers.f((BigDecimal) null)
println Numbers.s(null)
println new More().g(null)
println new More().h(null)
println new Built(null).by
println script(null)
println script((Double) null)

def attempt(Closure code) {
    try { println code() } catch (NullPointerException e) { println e.message }
}
attempt { String.valueOf((Integer) null) }
attempt { String.valueOf((Long) null) }
attempt { String.valueOf((Double) null) }
attempt { String.valueOf(null as Character) }
attempt { String.valueOf((char[]) null) }
attempt { String.valueOf((BigDecimal) null) }
attempt { String.valueOf((String) null) }
attempt { String.valueOf((Integer) 7) }
Integer missing = null
println String.valueOf(missing)
