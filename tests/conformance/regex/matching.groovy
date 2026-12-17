println 'groovy' ==~ /gr.*/
println 'groovy' ==~ /oo/
println(('groovy' =~ /o/) ? 'found' : 'not found')
def matcher = 'x=1, yy=22' =~ /(\w+)=(\d+)/
println matcher.count
println matcher[0]
println matcher[1][2]
println matcher[-1]
println matcher.collect { all, name, value -> "$name:$value" }
matcher.each { println it }
def (whole, left, right) = ('a-b' =~ /(\w)-(\w)/)[0]
println "$whole $left $right"
println 'a1b22'.findAll(/\d+/)
println 'a1b22'.findAll(/([a-z])(\d+)/) { all, letter, digits -> letter * digits.size() }
println 'a1b22'.find(/\d\d/)
println 'a1b22'.find(/z/)
def pattern = ~/(?i)HELLO\s+(?<who>\w+)/
println pattern.class.name
def greeting = pattern.matcher('hello  world')
println "${greeting.matches()} ${greeting.group('who')} ${greeting.start(1)}"
println(['ab', 'b', 'abc'].grep(~/a.*/))
switch ('2024-05-06') {
    case ~/\d{4}-\d\d-\d\d/: println 'date'; break
    default: println 'other'
}
println 'aXbXc'.split('X').toList()
println 'one  two'.split(/\s+/).size()
println 'été' ==~ /\w+/
println 'a\nb' ==~ /a.b/
println 'a\nb' ==~ /(?s)a.b/
println 'a\nb'.findAll(/(?m)^./)
