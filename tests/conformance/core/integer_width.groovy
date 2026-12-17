// Integers wrap at their own width; literals pick the smallest type that fits.
println Integer.MAX_VALUE + 1
println Integer.MAX_VALUE + 1L
println Long.MAX_VALUE + 1
println 3000000000.getClass().name
println 30000000000000000000.getClass().name
println 1 << 32
println 1L << 32
byte b = 200
println b
