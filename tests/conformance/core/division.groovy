// Integer division gives a BigDecimal, with a limited scale when inexact.
println 7 / 2
println 4 / 2
println 1 / 3
println 2 / 3
println 1.0d / 0
println 7.intdiv(2)
println(-7 % 3)
println((4 / 2).getClass().name)
