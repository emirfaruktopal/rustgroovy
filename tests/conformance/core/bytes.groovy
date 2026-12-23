// The bytes of strings, and strings made from other values.
println 'aüş😀'.bytes
println 'aüş😀'.getBytes('UTF-8') == 'aüş😀'.bytes
println 'aüş😀'.getBytes('ISO-8859-1')
println 'aüş😀'.getBytes('US-ASCII')
println "n${1}".bytes.class
println 'abc'.bytes.collect { it + 1 }
println ''.bytes.length

def bytes = 'aüş😀'.bytes
println new String(bytes)
println new String(bytes, 'UTF-8') == 'aüş😀'
println new String('héllo'.getBytes('ISO-8859-1'), 'ISO-8859-1')
println new String('hello'.bytes, 1, 3)
println new String() + new String("g${1}") + new String(new StringBuilder('sb'))
println new String('x').is('x')

// Without arguments on the command line, the array is empty.
println args
println args.class
println args.length
