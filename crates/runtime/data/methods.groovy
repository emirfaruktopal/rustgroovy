// Writes methods.txt: every method and property that Apache Groovy finds on
// the classes that rustgroovy supports. The order matters, because Groovy
// suggests equally good methods in this order. That order of the added methods
// changes between runs, so copy only the sections of new classes.
//
//     groovy methods.groovy > methods.txt
import org.codehaus.groovy.reflection.ClassInfo

def types = [Integer, Long, Short, Byte, Character, Boolean, Float, Double, BigInteger, BigDecimal,
             String, org.codehaus.groovy.runtime.GStringImpl, ArrayList, LinkedHashMap, HashMap, TreeMap,
             MapWithDefault, LinkedHashSet, HashSet, [a: 1].keySet().getClass(), [a: 1].values().getClass(),
             [a: 1].entrySet().getClass(), [a: 1].entrySet()[0].getClass(), IntRange, NumberRange, ObjectRange,
             EmptyRange, Object[], String[], int[], long[], double[],
             byte[], short[], char[], float[], boolean[], StringBuffer, StringBuilder, java.util.regex.Pattern,
             java.util.regex.Matcher, File, BufferedWriter, groovy.json.JsonSlurper, groovy.json.JsonBuilder,
             groovy.json.JsonDelegate, groovy.json.JsonGenerator.Options, groovy.json.DefaultJsonGenerator,
             org.apache.groovy.json.internal.LazyMap,
             java.time.LocalDate, java.time.LocalTime, java.time.LocalDateTime, java.time.Duration, java.time.Period,
             java.time.DayOfWeek, java.time.Month, java.time.temporal.ChronoUnit,
             java.math.RoundingMode, Locale, [].subList(0, 0).getClass(), BitSet,
             java.time.format.DateTimeFormatter, Closure, TreeSet, Date,
             TimeZone.getTimeZone('UTC').getClass(), java.text.SimpleDateFormat, GregorianCalendar, java.time.Instant,
             java.time.ZoneId.of('UTC').getClass(), java.time.ZoneOffset, java.time.ZonedDateTime,
             java.time.OffsetDateTime]
[new HashMap(a: 1), new TreeMap(a: 1)].each {
    types += [it.keySet(), it.values(), it.entrySet(), it.entrySet()[0]]*.getClass()
}
def closure = { -> }.getClass()
def script = new GroovyShell().parse('1').class
def signature = { "${it.name}(${it.parameterTypes*.name.join(',')})".toString() }
def show = { type, name ->
    // Groovy only suggests what it lists for the class of a single closure.
    def metaClass = ClassInfo.getClassInfo(type == Closure ? closure : type).metaClass
    println "# $name"
    println "@ ${(ClassInfo.getClassInfo(type).metaClass.properties*.name - 'A').join(' ')}"
    def methods = metaClass.methods.collect(signature) - 'doCall()'
    methods.each { println it }
    // The script's own methods go here.
    println '-'
    def added = metaClass.metaMethods.collect(signature)
    added.each { println it }
    // Methods that can be called although Groovy never suggests them.
    println '+'
    def isPublic = java.lang.reflect.Modifier.isPublic(type.modifiers)
    def hidden = type.methods.findAll { it.default || type == Closure || !isPublic }.collect(signature)
    (hidden - methods - added).unique().each { println it }
}
types.each { show(it, it.name) }
show(script, 'groovy.lang.Script')
// What every class, enum and exception of a script has.
show(new GroovyShell().evaluate('class Sample {}; Sample'), 'java.lang.Object')
show(new GroovyShell().evaluate('enum Sample { A }; Sample'), 'java.lang.Enum')
show(Throwable, 'java.lang.Throwable')
// The exceptions that have more than that.
[GroovyRuntimeException, MissingFieldException, MissingMethodException, MissingPropertyException,
 ReadOnlyPropertyException, ClassNotFoundException, ExceptionInInitializerError,
 java.time.format.DateTimeParseException, IllegalFormatConversionException, MissingFormatArgumentException,
 MissingResourceException, UnknownFormatConversionException,
 java.util.regex.PatternSyntaxException, java.text.ParseException].each { show(it, it.name) }
show(Class, 'java.lang.Class')
// What the interfaces add that a class of a script can implement.
def shell = new GroovyShell()
def sample = shell.evaluate('abstract class Sample {}; Sample')
def all = { metaClass -> metaClass.methods.collect(signature) + metaClass.metaMethods.collect(signature) }
def known = all(ClassInfo.getClassInfo(sample).metaClass)
'''java.lang.Iterable java.lang.Comparable java.lang.AutoCloseable java.io.Closeable java.lang.Runnable
java.util.Comparator java.util.Iterator java.util.concurrent.Callable java.util.function.BiFunction
java.util.function.Consumer java.util.function.Function java.util.function.Predicate java.util.function.Supplier
'''.split().each { name ->
    def metaClass = ClassInfo.getClassInfo(shell.evaluate("abstract class Sample implements $name {}; Sample")).metaClass
    println "# $name"
    println '@ ' + (metaClass.properties*.name - 'class').join(' ')
    (metaClass.methods.collect(signature) - known).unique().each { println it }
    println '-'
    (metaClass.metaMethods.collect(signature) - known).unique().each { println it }
    println '+'
    Class.forName(name).methods.findAll { it.default }.collect(signature).unique().each { println it }
}
