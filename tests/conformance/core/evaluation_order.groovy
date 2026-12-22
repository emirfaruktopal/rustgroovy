// Operands keep the value that they had when they were evaluated.
int i = 1
println i + (i = 5) + i
println i + i++ + i
println i++ * 2 + ++i
println((i += 2) - (i -= 3) + i)
i += i++ + (i = 10)
println i
println i < (i = 20) && i == 20
println([i, i++, i].toString())

def pair(a, b) { "$a,$b" }
println pair(i, i = 3)
println pair(i++, i)

// So do variables that closures share.
int shared = 1
def change = { shared = it }
println shared + change(7) + shared
shared += change(2)
println shared
println shared++ + shared

// Assignments give the value before its conversion.
byte small = 0
println((small = 300) + small)
long wide = 1
println((wide = 2).class.simpleName + ' ' + wide.class.simpleName)
int max = Integer.MAX_VALUE
println max + 1
println max++ + ' ' + max
short narrow = 32767
narrow++
println narrow

// Jumps out of nested loops and switches.
outer:
for (int a = 0; a < 5; a++) {
    int b = 0
    while (true) {
        switch (b++) {
            case 1: continue
            case 3: if (a == 1) continue outer
                break
            case 4: break outer
        }
        println "$a $b"
    }
}

// Variables of a method that is called again start from nothing.
def fresh(int n) {
    int count
    def text
    if (n > 0) {
        count = n
        text = "n$n"
        fresh(n - 1)
    }
    "$count $text"
}
println fresh(3) + ' ' + fresh(0)

def early(int n) {
    for (int k = 0; k < 10; k++) {
        try {
            if (k == n) return "found $k"
        } finally {
            if (k == 2) println 'cleanup'
        }
    }
}
println early(2) + ' ' + early(20)

int depth(int n) { n == 0 ? 0 : 1 + depth(n - 1) }
println depth(300)
def forever(int n) { forever(n + 1) + 1 }
for (int round = 0; round < 2; round++) {
    try {
        forever(0)
    } catch (StackOverflowError e) {
        println e.class.name
    }
}
println depth(300)
