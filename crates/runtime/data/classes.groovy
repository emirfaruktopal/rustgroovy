// Writes classes.txt: the exceptions and interfaces of the Java and Groovy
// libraries that scripts can throw, catch, extend or implement.
//
//     groovy classes.groovy > classes.txt
//
// A line has the name of a class, what it extends or implements as far as it
// is listed here, and either its constructors or, for an interface, the
// methods that a class must have to implement it.
import static java.lang.reflect.Modifier.*

def names = '''
java.lang.Throwable java.lang.Exception java.lang.Error java.lang.RuntimeException
java.lang.ArithmeticException java.lang.ArrayIndexOutOfBoundsException java.lang.ArrayStoreException
java.lang.AssertionError java.lang.ClassCastException java.lang.ClassNotFoundException
java.lang.CloneNotSupportedException java.lang.ExceptionInInitializerError java.lang.IllegalAccessException
java.lang.IllegalArgumentException java.lang.IllegalStateException java.lang.IndexOutOfBoundsException
java.lang.InstantiationException java.lang.InterruptedException java.lang.LinkageError
java.lang.NegativeArraySizeException java.lang.NoSuchFieldException java.lang.NoSuchMethodException
java.lang.NullPointerException java.lang.NumberFormatException java.lang.OutOfMemoryError
java.lang.ReflectiveOperationException java.lang.SecurityException java.lang.StackOverflowError
java.lang.StringIndexOutOfBoundsException java.lang.UnsupportedOperationException java.lang.VirtualMachineError
java.io.EOFException java.io.FileNotFoundException java.io.IOException java.io.UncheckedIOException
java.util.ConcurrentModificationException java.util.EmptyStackException java.util.InputMismatchException
java.util.MissingResourceException java.util.NoSuchElementException java.util.IllegalFormatException
java.util.MissingFormatArgumentException java.util.UnknownFormatConversionException
java.util.IllegalFormatConversionException
java.util.concurrent.TimeoutException java.util.concurrent.ExecutionException
java.util.regex.PatternSyntaxException java.text.ParseException
groovy.lang.GroovyRuntimeException groovy.lang.MissingFieldException groovy.lang.MissingMethodException
groovy.lang.MissingPropertyException groovy.lang.ReadOnlyPropertyException groovy.json.JsonException
java.time.DateTimeException java.time.format.DateTimeParseException
java.time.temporal.UnsupportedTemporalTypeException java.time.zone.ZoneRulesException
org.codehaus.groovy.runtime.typehandling.GroovyCastException
org.codehaus.groovy.runtime.powerassert.PowerAssertionError
java.lang.AutoCloseable java.io.Closeable java.io.Serializable java.lang.Cloneable java.lang.Runnable
java.util.Comparator java.util.Iterator java.util.concurrent.Callable
java.util.function.BiFunction java.util.function.Consumer java.util.function.Function
java.util.function.Predicate java.util.function.Supplier java.util.function.UnaryOperator
java.util.function.BinaryOperator java.util.function.BiConsumer java.util.function.BiPredicate
java.lang.Enum groovy.lang.GroovyObject
'''.split()
def types = { it*.name.join(',') }
def object = Object.methods*.name.toSet()
for (type in names.collect { Class.forName(it) }) {
    def above = ([type.superclass] + (type.interfaces as List)).findAll { it?.name in names }
    def members = type.interface
        ? type.methods.findAll { isAbstract(it.modifiers) && !(it.name in object) }
            .sort { it.name }.collect { "$it.name(${types(it.parameterTypes)})" }
        : type.constructors.sort { types(it.parameterTypes) }.collect { "(${types(it.parameterTypes)})" }
    println(([type.interface ? 'interface' : isAbstract(type.modifiers) ? 'abstract' : 'class', type.name,
              above*.name.join(',') ?: '-'] + members).join(' '))
}
