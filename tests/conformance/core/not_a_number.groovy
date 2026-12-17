// NaN and -0.0 behave like in Java for primitives, but as objects otherwise.
double nan = Double.NaN
def boxed = nan
println nan == nan
println boxed == boxed
println nan > 1.0d
println boxed > 1.0d
println 0.0d == -0.0d
println 0.0d <=> -0.0d
println nan ? 'true' : 'false'
println 1.0d / 0
println(-1.0d / 0)
println 0.0d / 0
println Math.sqrt(-1)
