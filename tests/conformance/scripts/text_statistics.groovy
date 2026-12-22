// Counts words, builds a histogram and wraps the text.
def text = '''The quick brown fox jumps over the lazy dog. The dog sleeps;
the fox -- being quick -- doesn't. "Why," asks the dog, "are you so quick?"
Nobody knows: 42 foxes, 7 dogs and 1 lazy narrator can't say.'''

def words = text.toLowerCase().findAll(/[a-z]+(?:'[a-z]+)?/)
println "${words.size()} words, ${words.toSet().size()} different"

def counts = words.countBy { it }
def top = counts.sort { a, b -> b.value <=> a.value ?: a.key <=> b.key }.take(5)
int longest = top.keySet().max { it.size() }.size()
top.each { word, count -> println "${word.padLeft(longest)} | ${'*' * count}" }

def lengths = words.groupBy { it.size() }.sort().collectEntries { n, list -> [n, list.unique().sort()] }
lengths.findAll { it.key > 4 }.each { println it }

String wrap(String text, int width) {
    def lines = [new StringBuilder()]
    text.split(/\s+/).each { word ->
        if (lines.last().length() + word.length() + 1 > width) lines << new StringBuilder()
        if (lines.last()) lines.last() << ' '
        lines.last() << word
    }
    lines.join('\n')
}
def wrapped = wrap(text, 30)
wrapped.eachLine { println "|${it.padRight(30)}|" }
assert wrapped.readLines().every { it.size() <= 30 }

def vowels = text.toLowerCase().toList().findAll { it in ['a', 'e', 'i', 'o', 'u'] }.countBy { it }
println vowels.sort()
println text.findAll(/\d+/)*.toInteger().sum()

def average = words*.size().sum() / words.size()
println "Average length: ${average.round(3)}"
def palindromes = ['Anna', 'level', 'A man, a plan', 'Never odd or even'].findAll {
    def letters = it.toLowerCase().replaceAll(/[^a-z]/, '')
    letters == letters.reverse()
}
println palindromes

def shift = { String s, int n ->
    s.collectReplacements { char c ->
        if (!Character.isLetter(c)) return null
        def base = Character.isUpperCase(c) ? 'A' : 'a'
        ((((c as int) - (base as char as int) + n + 26) % 26) + (base as char as int)) as char as String
    }
}
def secret = shift('Hello, World!', 3)
println "$secret ${shift(secret, -3)}"

def soundsLike = [b: 1, f: 1, p: 1, v: 1, c: 2, g: 2, j: 2, k: 2, q: 2, s: 2, x: 2, z: 2, d: 3, t: 3, l: 4, m: 5, n: 5, r: 6]
def soundex = { String name ->
    def codes = name.toLowerCase().collect { soundsLike[it] ?: 0 }
    def rest = [codes, codes.tail() + 0].transpose().findAll { a, b -> a != b }.collect { it[0] }
    (name[0].toUpperCase() + rest.drop(1).findAll().join('')).padRight(4, '0').take(4)
}
println(['Robert', 'Rupert', 'Lee'].collectEntries { [it, soundex(it)] })
