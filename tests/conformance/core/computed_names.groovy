class Account {
    String owner
    int balance
    int calls

    def deposit(int amount) { balance += amount; this }
    String describe() { "$owner: $balance" }
    static twice(n) { n * 2 }
}

def account = new Account(owner: 'Ada', balance: 10)
def name = 'balance'
println account."$name"
println account."bal${'ance'}"
println account.('own' + 'er')
account."$name" = 25
account."$name" += 5
account."$name"++
println account.balance

def action = 'deposit'
println account."$action"(4).describe()
println account."${['describe'].first()}"()
println Account."${'twice'}"(21)
['toUpperCase', 'reverse', 'size'].each { println 'groovy'."$it"() }

def settings = [port: 80]
def key = 'host'
settings."$key" = 'localhost'
settings."${key}s" = 2
println settings
println settings?."$key"

def nothing = null
println nothing?."$key"
println([[port: 1], [port: 2]]*."${'port'}")
println(['a', 'bc']*."${'size'}"())
println([3, 1, 2]."${'collect'}" { it * 10 })

def greet(who) { "hello $who" }
def method = 'greet'
println "$method"('Ada')

def missing = { closure ->
    try {
        closure()
    } catch (MissingPropertyException | MissingMethodException e) {
        println "${e.class.simpleName}: ${e.message.readLines().first()}"
    }
}
missing { account."${'colour'}" }
missing { account."${'close'}"(1) }

def log = []
def step = { text, value -> log << text; value }
step('target', account)."${step('name', 'balance')}" = step('value', 7)
step('target', account).owner = step('value', 'Grace')
println log
println account.describe()
