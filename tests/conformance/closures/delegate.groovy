// A captured local always wins; the strategy orders owner and delegate.
def who() { 'owner' }
def target = new Object() { def who() { 'delegate' } }
def ask = { who() }
ask.delegate = target
println ask()
ask.resolveStrategy = Closure.DELEGATE_FIRST
println ask()

def local = 'captured'
def read = { local }
read.delegate = [local: 'from delegate']
read.resolveStrategy = Closure.DELEGATE_FIRST
println read()
