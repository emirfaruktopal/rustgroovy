printf('%s|%s\n', [1, 2])
printf('%s\n', 'x')
printf('none\n')
printf('%d %d\n', 1, 2)
printf('%s\n', 1..2)
printf("%s %s%n", 'gs', "${2}")
class K {
    def go() { printf('%s!\n', 'k'); sprintf('%03d', 5) }
    static st() { sprintf('%x', 255) }
}
println new K().go()
println K.st()
def c = { printf('%5.1f|\n', 2.25d) }
c()
[1, 2].each { printf('%d;', it) }
println()
try { printf('%s\n', null) } catch (e) { println "${e.class.name}: ${e.message}" }
try { printf('%d\n', 'x') } catch (e) { println "${e.class.name}: ${e.message}" }
