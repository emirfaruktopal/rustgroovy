// Writes shared.txt: the methods that `Class.&name` can call for an object of
// any class below the class, because Groovy finds the same ones for both.
//
//     groovy shared.groovy > shared.txt
//
// A line has the name of a class, and its methods with the number of their
// parameters.
import static java.lang.reflect.Modifier.isAbstract
import static java.lang.reflect.Modifier.isStatic

import org.codehaus.groovy.reflection.ClassInfo

def here = new File(getClass().protectionDomain.codeSource.location.toURI()).parentFile
def builtIn = (new File(here, '../src/class.rs').text =~ /=> "((?:java|groovy|org|sun)\.[\w.$]+)"/)*.getAt(1)
def defined = new File(here, 'classes.txt').readLines()*.split(' ')*.getAt(1)
def types = (builtIn + defined).unique().sort().collect { Class.forName(it, false, getClass().classLoader) }

// By name and number of parameters: the parameters, and the class that Groovy
// adds the method to if it is not one of Java.
def methodsOf = { type ->
    def found = [:].withDefault { new TreeSet() }
    def add = { method, owner ->
        def kind = isStatic(method.modifiers) ? 'static' : owner
        found["$method.name/${method.parameterTypes.length}".toString()] << "$kind ${method.parameterTypes*.name}".toString()
    }
    type.methods.each { add(it, 'Java') }
    def own = found.collectEntries { name, all -> [name, all*.replaceFirst('Java ', '')] }
    ClassInfo.getClassInfo(type).metaClass.metaMethods.each {
        // Groovy does not find what every object has through an interface.
        if (type.interface && it.declaringClass.theClass == Object) return
        def params = "${it.parameterTypes*.name}".toString()
        // Groovy prefers what the class has itself.
        if (!own["$it.name/${it.parameterTypes.length}".toString()]?.contains(params)) add(it, it.declaringClass.name)
    }
    found
}
def known = types.collectEntries { [it, methodsOf(it)] }
for (type in types) {
    def below = types.findAll { it != type && type.isAssignableFrom(it) && !isAbstract(it.modifiers) }
    if (!below) continue
    def shared = known[type].findAll { name, all ->
        !all.any { it.startsWith('static ') } && below.every { known[it][name] == all }
    }
    if (shared) println(([type.name] + shared.keySet().sort()).join(' '))
}
