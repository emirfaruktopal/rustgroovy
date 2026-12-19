import java.util.regex.*
import java.util.regex.Matcher as Found
import java.util.List as Items
import java.util.Map.Entry
import java.util.regex.PatternSyntaxException as BadPattern

Pattern digits = Pattern.compile('[0-9]+')
Found found = digits.matcher('a12b345')
def numbers = []
while (found.find()) {
    numbers << found.group()
}
println numbers

Items items = [3, 1, 2]
println items.sort()
println(Items.name + ' ' + List.name)
println([a: 1].entrySet().first() instanceof Entry)

try {
    Pattern.compile('(')
} catch (BadPattern e) {
    println e.class.simpleName
}

class Parser {
    static List<String> words(String text) {
        Matcher matcher = text =~ /\w+/
        matcher.collect { it }
    }
}
println Parser.words('one two')

println 'after'
import java.util.function.Function
println Function.name
