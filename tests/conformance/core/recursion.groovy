def fib(n) { n < 2 ? n : fib(n - 1) + fib(n - 2) }
println fib(18)
def factorial(n) { n <= 1 ? 1G : n * factorial(n - 1) }
println factorial(25)
def isEven(n) { n == 0 ? true : isOdd(n - 1) }
def isOdd(n) { n == 0 ? false : isEven(n - 1) }
println isEven(101)
int gcd(int a, int b) { b ? gcd(b, a % b) : a }
println gcd(1071, 462)
