int[] numbers = [3, 1, 2]
Arrays.sort(numbers)
println numbers
println Arrays.toString(numbers)
println Arrays.binarySearch(numbers, 2)
println Arrays.stream(numbers).sum()
println Arrays.equals(numbers, [1, 2, 3] as int[])
def longer = Arrays.copyOf(numbers, 5)
longer[4] = 9
println longer
println longer.class
int[][] table = new int[2][2]
Arrays.fill(table[0], 5)
println table
println Arrays.deepToString(table)
String[] names = ['b', 'a']
Arrays.sort(names)
println names
Integer[] boxed = [3, 1, 2]
Arrays.sort(boxed, Collections.reverseOrder())
println boxed
long[] longs = new long[3]
Arrays.setAll(longs, { it * 2L })
println longs
char[] letters = 'hello'
Arrays.sort(letters)
println letters
byte[] bytes = [1, 2]
println Base64.encoder.encodeToString(bytes)
println new ArrayDeque([1, 2]).toArray(new Integer[0]).class
