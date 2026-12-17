// A captured local always wins; the strategy orders owner and delegate.
def size() { 'script' }
def ask = { size() }
println ask()
ask.delegate = 'four'
println ask()
for (strategy in [Closure.DELEGATE_FIRST, Closure.OWNER_FIRST, Closure.DELEGATE_ONLY,
                  Closure.OWNER_ONLY, Closure.TO_SELF]) {
    ask.resolveStrategy = strategy
    if (strategy != Closure.TO_SELF) println "$strategy ${ask()}"
}

def local = 'captured'
def read = { local }
read.delegate = [local: 'from delegate']
read.resolveStrategy = Closure.DELEGATE_FIRST
println read()

// Names that are not declared come from the delegate.
def settings = [:]
def configure = { name = 'x'; level = 3; nested { inner = level + 1 } }
settings.nested = { it.delegate = settings; it.resolveStrategy = Closure.DELEGATE_FIRST; it() }
configure.delegate = settings
configure.resolveStrategy = Closure.DELEGATE_FIRST
configure()
println settings.findAll { it.key != 'nested' }

println 'text'.with { length() + size() }
println([1, 2].tap { add 3 })
def outer = { def inner = { owner.delegate }; inner() }
outer.delegate = 'of outer'
println outer()
