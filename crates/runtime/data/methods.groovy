// Writes methods.txt: every method and property that Apache Groovy finds on
// the classes that rustgroovy supports. The order matters, because Groovy
// suggests equally good methods in this order.
//
//     groovy methods.groovy > methods.txt
import org.codehaus.groovy.reflection.ClassInfo

def types = [Integer, Long, Short, Byte, Character, Boolean, Float, Double, BigInteger, BigDecimal,
             String, org.codehaus.groovy.runtime.GStringImpl]
def script = new GroovyShell().parse('1').class
(types + script).each { type ->
    def metaClass = ClassInfo.getClassInfo(type).metaClass
    println "# ${type == script ? 'groovy.lang.Script' : type.name}"
    println "@ ${metaClass.properties*.name.join(' ')}"
    metaClass.methods.each { println "${it.name}(${it.parameterTypes*.name.join(',')})" }
    // The script's own methods go here.
    println '-'
    metaClass.metaMethods.each { println "${it.name}(${it.parameterTypes*.name.join(',')})" }
}
