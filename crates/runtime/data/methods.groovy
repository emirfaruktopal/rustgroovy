// Writes methods.txt: every method and property that Apache Groovy finds on
// the classes that rustgroovy supports. The order matters, because Groovy
// suggests equally good methods in this order.
//
//     groovy methods.groovy > methods.txt
import org.codehaus.groovy.reflection.ClassInfo

def types = [Integer, Long, Short, Byte, Character, Boolean, Float, Double, BigInteger, BigDecimal,
             String, org.codehaus.groovy.runtime.GStringImpl, ArrayList, LinkedHashMap, HashMap, TreeMap,
             MapWithDefault, LinkedHashSet, HashSet, [a: 1].keySet().getClass(), [a: 1].values().getClass(),
             [a: 1].entrySet().getClass(), [a: 1].entrySet()[0].getClass(), IntRange, NumberRange, ObjectRange,
             EmptyRange, Object[], String[], StringBuffer, StringBuilder, java.util.regex.Pattern,
             java.util.regex.Matcher, Closure]
def closure = { -> }.getClass()
def script = new GroovyShell().parse('1').class
def signature = { "${it.name}(${it.parameterTypes*.name.join(',')})".toString() }
(types + script).each { type ->
    // Groovy only suggests what it lists for the class of a single closure.
    def metaClass = ClassInfo.getClassInfo(type == Closure ? closure : type).metaClass
    println "# ${type == script ? 'groovy.lang.Script' : type.name}"
    println "@ ${ClassInfo.getClassInfo(type).metaClass.properties*.name.join(' ')}"
    def methods = metaClass.methods.collect(signature) - 'doCall()'
    methods.each { println it }
    // The script's own methods go here.
    println '-'
    def added = metaClass.metaMethods.collect(signature)
    added.each { println it }
    // Methods that can be called although Groovy never suggests them.
    println '+'
    def hidden = type.methods.findAll { it.default || type == Closure }.collect(signature)
    (hidden - methods - added).unique().each { println it }
}
