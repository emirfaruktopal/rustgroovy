def words = 'c,a,b'.split(',')
println words
println words.length
println words.sort()
println words.contains('a')
println words[0..1]
println words[-1]
words[0] = 'z'
println words.toList()
println words.findAll { it > 'b' }
println words.collect { it * 2 }
println words + ['d']
println([1] + words)
def copy = words.clone()
copy[0] = 'changed'
println words[0]
def (first, second) = words
println "$first $second"
println words.indices
println words == ['z', 'b', 'c']
try {
    words[7]
} catch (ArrayIndexOutOfBoundsException e) {
    println e.message
}
try {
    words[7] = 'x'
} catch (ArrayIndexOutOfBoundsException e) {
    println e.message
}
def list = [1]
println list.addAll(words)
println list
