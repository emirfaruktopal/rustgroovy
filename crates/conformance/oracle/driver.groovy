// Runs scripts on Apache Groovy and writes what each one did as JSON.
//
// Usage: driver.groovy RESULT_FILE LIST_FILE WORK_DIR
//
// WORK_DIR must be the working directory. It is emptied before each script.
//
// Starting a JVM for each script would take about a second each, so all of
// them run in this one. Each gets its own GroovyShell, and changes to shared
// state (metaclasses, locale, time zone) are undone afterwards.
import groovy.json.JsonOutput
import org.codehaus.groovy.control.MultipleCompilationErrorsException
import org.codehaus.groovy.control.messages.SyntaxErrorMessage
import org.codehaus.groovy.runtime.InvokerInvocationException

class Driver {
    static final long TIMEOUT_MS = 30_000

    static Map run(File script) {
        def stdout = new ByteArrayOutputStream()
        def (realOut, realErr) = [System.out, System.err]
        Locale.setDefault(Locale.US)
        TimeZone.setDefault(TimeZone.getTimeZone('UTC'))

        def registry = GroovySystem.metaClassRegistry
        def changed = [] as Set
        def listener = { changed << it.classToUpdate } as MetaClassRegistryChangeEventListener
        registry.addMetaClassRegistryChangeEventListener(listener)

        Map ending = null
        def shell = new GroovyShell(GroovyObject.classLoader)
        def worker = new Thread({ ending = execute(shell, script) })
        worker.daemon = true
        worker.contextClassLoader = shell.classLoader
        try {
            System.out = new PrintStream(stdout, true, 'UTF-8')
            System.err = new PrintStream(OutputStream.nullOutputStream())
            worker.start()
            worker.join(TIMEOUT_MS)
        } finally {
            System.out.flush()
            System.out = realOut
            System.err = realErr
            registry.removeMetaClassRegistryChangeEventListener(listener)
            changed.each { registry.removeMetaClass(it) }
        }
        if (worker.alive) throw new IllegalStateException("$script did not finish in $TIMEOUT_MS ms")
        [stdout: stdout.toString('UTF-8'), ending: ending]
    }

    private static Map execute(GroovyShell shell, File script) {
        try {
            shell.run(script.getText('UTF-8'), script.name, new String[0])
            [status: 'completed']
        } catch (MultipleCompilationErrorsException e) {
            def first = e.errorCollector.errors.find { it instanceof SyntaxErrorMessage }
            [status: 'compile_error', line: first?.cause?.line]
        } catch (Throwable e) {
            while (e instanceof InvokerInvocationException && e.cause) e = e.cause
            [status: 'exception', class: e.class.name, message: e.message]
        }
    }
}

// Checked before the first script, since Driver.run overrides both.
assert Locale.default == Locale.US && TimeZone.default.ID == 'UTC' : 'JAVA_OPTS were not applied'

def (resultFile, listFile, workDir) = args.collect { new File(it) }
assert workDir.canonicalPath == new File('').canonicalPath : 'WORK_DIR is not the working directory'
def run = { File script ->
    workDir.listFiles().each { it.deleteDir() }
    Driver.run(script)
}
resultFile.setText(JsonOutput.toJson([
    groovy : GroovySystem.version,
    java   : Runtime.version().toString(),
    results: listFile.readLines('UTF-8').collect { run(new File(it)) },
]), 'UTF-8')
// Scripts may have left threads behind.
System.exit(0)
