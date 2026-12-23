def show(value) { println "${value.getClass().simpleName} $value" }
def attempt(Closure code) {
    try { show(code()) } catch (Exception e) { println e }
}

int[] numbers = [3, 1.9, 'x', 4L]
show numbers
String[] names = ['a', 2, null, "g$numbers.length"]
show names
double[] halves = (1..3).collect { it / 2 }
show halves
char[] letters = 'hey'
letters[0] = 'H'
show letters
println letters
println new String(letters)
byte[] bytes = [1, 200, -1]
show bytes
boolean[] flags = new boolean[2]
flags[1] = true
show flags
Object[] objects = [1, 'two', [3], null]
show objects
show(names as List)
show([1, 2] as long[])
show(['1', '2'] as int[])
show(numbers as Integer[])
show(5 as int[])
show((String[]) ['x'])

int[][] table = new int[2][3]
table[1][2] = 7
table[0] = [9]
show table
println table*.length
int[][] triangle = new int[3][]
println triangle[0]
for (int i = 0; i < 3; i++) triangle[i] = new int[i + 1]
show triangle
show(new int[]{1, 2, 3})
show(new String[][]{{'a'}, {'b', 'c'}, {}})
show(new int[0])

numbers[0]++
numbers[-1] += 10
numbers[1] = 2.7
show numbers
println numbers.length + numbers.size()
println numbers.sum() + numbers.max() + numbers.min()
show numbers[1..2]
show numbers.findAll { it > 3 }
show numbers.collect { it * 2 }
show numbers.clone()
println numbers.is(numbers.clone())
println numbers == [4, 2, 120, 14]
println numbers.contains(120)
println(120 in numbers)
for (int number : numbers) print "$number;"
for (n in names) print "$n;"
println()
Integer[] boxed = [3, 1, 2]
boxed.sort()
show boxed
def (first, second) = boxed
println "$first $second"
names += 'more'
show names
println([1] as int[] == [1] as int[])
println(([[1] as int[], [1] as int[]] as Set).size())

println numbers instanceof int[]
println names instanceof Object[]
println numbers instanceof Object[]
println table instanceof Object[]
println numbers.class
println int[].simpleName
println String[][].name
println numbers.class == int[]
switch (numbers) {
    case long[]: println 'longs'; break
    case int[]: println 'ints'; break
}
int[] nothing = null
println nothing == null

attempt { new int[2][2][0] }
attempt { numbers[4] }
attempt { numbers[4] = 1 }
attempt { numbers[-5] }
attempt { new String[-1] }
attempt { int[] wrong = ['xy'] }
attempt { ['xy'] as int[] }
attempt { boxed[0] = [1] }
attempt { names[0] = true }
attempt { List[] lists = [1] }
attempt { new int[1].missing }
attempt { new int[1].missing() }
attempt { new int[0].max() }
try {
    assert !(numbers as String[]), 'cast'
} catch (AssertionError e) { println e.message }
try {
    assert new int[2][].length == 3
} catch (AssertionError e) { println e.message }
