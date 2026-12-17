// A cast and `as` differ for one-character strings.
println '5' as int
println((int) '5')
int narrowed = 3.7
println narrowed
println('a' + 1)
println(1 + 'a')
println(('a' as char) + 1)
