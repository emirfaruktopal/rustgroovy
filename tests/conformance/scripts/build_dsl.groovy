// A small build tool with its own language, dependencies and checks.
class Job {
    String name
    String description = ''
    List<String> needs = []
    List<Closure> actions = []

    void needs(String... names) { needs.addAll(names) }
    void description(String text) { description = text }
    void doLast(Closure action) { actions << action }
    void leftShift(Closure action) { doLast(action) }
    String toString() { "job '$name'" }
}

class Build {
    final Map<String, Job> jobs = new LinkedHashMap<>()
    final Map settings = [:]
    private final List<Runnable> listeners = []

    Job job(String name, @DelegatesTo(Job) Closure body) { job([:], name, body) }

    Job job(Map options, String name, @DelegatesTo(Job) Closure body = {}) {
        if (jobs.containsKey(name)) throw new IllegalArgumentException("Job '$name' exists already")
        def job = new Job(name: name)
        options.each { key, value -> job."$key" = value }
        body.delegate = job
        body.resolveStrategy = Closure.DELEGATE_FIRST
        body.call(job)
        jobs[name] = job
    }

    void finished(Runnable listener) { listeners << listener }

    def propertyMissing(String name) {
        if (settings.containsKey(name)) return settings[name]
        throw new MissingPropertyException(name, Build)
    }

    def propertyMissing(String name, value) { settings[name] = value }

    List<Job> order(String target, List<String> path = []) {
        if (target in path) throw new IllegalStateException("Cycle: ${(path + target).join(' -> ')}")
        def job = jobs[target]
        if (!job) throw new NoSuchElementException("No job '$target'")
        (job.needs.collectMany { order(it, path + target) } + job).unique()
    }

    void run(String... targets) {
        def todo = targets.collectMany { order(it) }.unique()
        println "> ${todo*.name.join(', ')}"
        todo.each { job ->
            job.actions.eachWithIndex { action, i -> action(job) }
        }
        listeners*.run()
    }
}

def build(@DelegatesTo(Build) Closure body) {
    new Build().with {
        body.delegate = it
        body.resolveStrategy = Closure.DELEGATE_FIRST
        body()
        it
    }
}

def output = []
def project = build {
    version = '1.2'
    def sources = ['Main', 'Util', 'Test']

    job('clean') { doLast { output.clear(); println 'cleaned' } }
    job('compile') {
        description 'Compiles all sources'
        needs 'clean'
        doLast { sources.each { output << "${it}.class" } }
        doLast { println "compiled $output" }
    }
    job('test', needs: ['compile']) { job ->
        job << { println "$it: ${output.count { it.contains('Test') }} tests of $version" }
    }
    job('jar') {
        needs 'compile', 'test'
        doLast {
            assert output : 'nothing to pack'
            println "app-${version}.jar with ${output.size()} files"
        }
    }
    finished { println 'finished' }
}

project.jobs.values().findAll { it.description }.each { println "$it.name: $it.description" }
project.run('jar')
project.run('clean', 'test')

project.job('a', needs: ['b'])
project.job('b', needs: ['a'])
[{ project.run('a') }, { project.run('deploy') }, { project.job('jar') { } }, { project.speed }].each { code ->
    try {
        code()
    } catch (IllegalStateException | NoSuchElementException | IllegalArgumentException e) {
        println "${e.class.simpleName}: $e.message"
    } catch (MissingPropertyException e) {
        println "unknown setting $e.property"
    }
}
