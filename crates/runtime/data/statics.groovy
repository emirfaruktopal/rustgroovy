// Writes statics.txt: the static members of the library classes that
// rustgroovy knows, for static imports.
//
//     groovy statics.groovy > statics.txt
//
// A line has the name of a class, its static fields, and its static methods
// with the number of their parameters, or the smallest number of arguments and
// a `+` if the last parameter takes any number of them.
import static java.lang.reflect.Modifier.isStatic

def here = new File(getClass().protectionDomain.codeSource.location.toURI()).parentFile
def builtIn = (new File(here, '../src/class.rs').text =~ /=> "((?:java|groovy)\.[\w.$]+)"/)*.getAt(1)
def defined = new File(here, 'classes.txt').readLines()*.split(' ')*.getAt(1)
for (name in (builtIn + defined).unique().sort()) {
    def type = Class.forName(name, false, getClass().classLoader)
    def fields = type.fields.findAll { isStatic(it.modifiers) }*.name
    def methods = type.methods.findAll { isStatic(it.modifiers) && !it.synthetic }.collect {
        def count = it.parameterCount
        "${it.name}/${it.varArgs ? "${count - 1}+" : count}".toString()
    }
    def members = (fields + methods).unique().sort()
    if (members) println(([name] + members).join(' '))
}
