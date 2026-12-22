import java.math.RoundingMode

def modes = RoundingMode.values()
println modes
['2.5', '-2.5', '1.1', '-1.6', '5.5', '3.0'].each { text ->
    def number = new BigDecimal(text)
    println "$text: " + modes.collect { mode ->
        try {
            number.setScale(0, mode)
        } catch (ArithmeticException e) {
            e.message
        }
    }
}

def price = 12.345
println price.setScale(2, RoundingMode.HALF_UP)
println price.setScale(2, RoundingMode.HALF_EVEN)
println price.setScale(2, BigDecimal.ROUND_DOWN)
println price.setScale(5)
println price.setScale(-1, RoundingMode.UP)

println 10.0.divide(3, 4, RoundingMode.HALF_UP)
println 10.00.divide(3.0, RoundingMode.CEILING)
println 1.0.divide(8.0)
def fail = { closure ->
    try {
        println closure()
    } catch (e) {
        println "${e.class.name}: ${e.message}"
    }
}
fail { price.setScale(1) }
fail { 1.0.divide(3.0) }
fail { price.setScale(1, 9) }
fail { RoundingMode.valueOf('SIDEWAYS') }
println RoundingMode.HALF_UP.ordinal()
println RoundingMode.valueOf('FLOOR') < RoundingMode.HALF_UP
