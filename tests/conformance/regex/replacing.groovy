println 'a1b2'.replaceAll(/\d/, '#')
println 'a1b2'.replaceAll(/([a-z])(\d)/, '$2$1')
println 'a1b2'.replaceAll(/\d/) { (it as int) + 1 }
println 'a1b2'.replaceAll(/([a-z])(\d)/) { all, letter, digit -> letter.toUpperCase() + digit * 2 }
println 'a1b2'.replaceFirst(/\d/, '')
println 'a.b.c'.replace('.', '/')
println 'some snake_case name'.replaceAll(/_(\w)/) { it[1].toUpperCase() }
println 'aaa'.replaceAll(/a*/, 'x')
println 'abab'.replaceAll(/(a)(?=b)/, '<$1>')
println 'foobar' - ~/o+/
println 'x1y2' - ~/\d/
println 'aabbcc'.replaceAll(/(\w)\1/, '$1')
println '$5'.replaceAll(/\$(\d)/, '\\$ $1')
println 'a,b;c'.tokenize(',;') + 'abc'.replaceAll('', '-')
