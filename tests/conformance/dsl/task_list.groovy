// A task DSL: script-level methodMissing, metaClass additions and categories.
class Task {
    String name
    List steps = []
    Map options = [:]

    def propertyMissing(String key, value) { options[key] = value }
    def propertyMissing(String key) { options[key] }
    String toString() { "$name${steps}${options ?: ''}" }
}

tasks = []

def methodMissing(String name, args) {
    def task = new Task(name: name)
    def body = args[-1]
    body.delegate = task
    body.resolveStrategy = Closure.DELEGATE_FIRST
    body()
    tasks << task
    task
}

Task.metaClass.step = { String text -> delegate.steps << text; delegate }
Task.metaClass.getStepCount = { -> delegate.steps.size() }

class Durations {
    static String getMinutes(Integer self) { "${self}m" }
    static String getHours(Integer self) { "${self}h" }
}

class Loud {
    static String getMinutes(Integer self) { "${self} MINUTES" }
}

use(Durations) {
    build {
        step 'compile'
        step 'test'
        timeout = 5.minutes
    }
    deploy {
        step('upload').step('restart')
        timeout = 1.hours
        retries = 3
        use(Loud) { note = 2.minutes }
        after = 2.minutes
    }
}

tasks.each { println it }
println tasks*.stepCount
println tasks.find { it.name == 'deploy' }.retries
println tasks[0].missing
try {
    5.minutes
} catch (MissingPropertyException e) {
    println e.message
}
try {
    new Task(name: 'x').run()
} catch (MissingMethodException e) {
    println e.message.readLines()[0]
}
