// The last value is returned, also from inside `if` and `switch`.
def branch(x) {
    if (x > 0) {
        'positive'
    } else if (x < 0) {
        'negative'
    }
}
println branch(1)
println branch(-1)
println branch(0)

def pick(x) {
    switch (x) {
        case 1: 'one'; break
        case 2: 'two'
        case 3: 'three'
    }
}
println pick(1)
println pick(2)
println pick(3)
println pick(4)

int rounded() { 3.9 }
println rounded()
String text() { 42 }
println text().class
void nothing() { 42 }
println nothing()
def loop() { for (i in 1..3) i }
println loop()
def last() { def x = 5 }
println last()
boolean truth() { 'x' }
println truth()
