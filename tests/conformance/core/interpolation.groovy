def name = 'World'
def n = 3
println "Hello, $name!"
println "${n} + 1 = ${n + 1}"
println "$name.class"
println "${name.length()} ${"nested $n"}"
def lazy = "n is $n"
n = 4
println lazy
println lazy.class
println "a${null}b"
println "\$5 \u0041 \t|"
println """first $n
second"""
println lazy.length()
println lazy + '!'
println((lazy + '!').class)
println "x${1}" == 'x1'
println "x${1}".equals('x1')
String fixed = "v$n"
println fixed.class
