// The items of a list can be the arguments, but then nothing is converted.
def typed = { long x, String y -> "$x $y" }
println typed([1, 'a'])
println typed(1, "g${2}")
typed([1, "g${2}"])
