// Defaults, implicit return, and overloads chosen by the runtime type.
def greet(name, greeting = 'Hello') { "$greeting, $name!" }
println greet('Ada')
println greet('Ada', 'Hi')

def kind(Object o) { 'object' }
def kind(String s) { 'string' }
def kind(Integer i) { 'integer' }
Object value = 'a'
println kind(value)
value = 1
println kind(value)
value = 1L
println kind(value)

def fib(n) { n < 2 ? n : fib(n - 1) + fib(n - 2) }
println fib(15)
