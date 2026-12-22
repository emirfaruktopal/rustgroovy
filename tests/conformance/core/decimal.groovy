// Decimal literals are exact and keep their scale; suffixes select binary floats.
println 0.1 + 0.2
println 0.1d + 0.2
println 1.10 + 2.20
println 1.25 * 0
println 2.5e7
println 100.0d
println 1.0E-5d
println 1e21d
println 0.1f + 0.1f

// More digits after the point than most formatting functions allow.
def long1 = 1.5 ** 70000
println long1.toString().size() + ' ' + long1.scale()
println long1.toString()[-5..-1] + ' ' + "$long1".size()
def tiny = 1e-70000
println tiny
println tiny.toPlainString().size() + ' ' + (-tiny).toPlainString()[0..4]
println new BigDecimal('0.' + '3' * 70000).toString().size()
