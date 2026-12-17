// Writes java.txt: what Java finds for the patterns in patterns.txt.
//
//     groovy java.groovy patterns.txt > java.txt
//
// A line of patterns.txt is a pattern and texts, separated by tabs. Both can
// contain the escapes of `unescape`. A line of java.txt is a pattern, a text
// and the result: the positions of all groups of all matches, then whether the
// whole text matches.
import java.util.regex.*

def unescape = { String s -> s.replaceAll(/<u([0-9a-f]{4})>/) { all, hex -> Matcher.quoteReplacement(String.valueOf((char) Integer.parseInt(hex, 16))) } }
System.out = new PrintStream(System.out, false, 'UTF-8')
new File(args[0]).eachLine('UTF-8') { line ->
    if (!line || line.startsWith('## ')) return
    def (pattern, texts) = line.split('\t', -1).toList().with { [it[0], it.drop(1)] }
    texts.each { text ->
        def result
        try {
            def matcher = Pattern.compile(unescape(pattern)).matcher(unescape(text))
            def found = []
            while (matcher.find()) {
                found << (0..matcher.groupCount()).collect { matcher.start(it) < 0 ? '-' : "${matcher.start(it)}-${matcher.end(it)}" }.join(',')
            }
            result = found.join(' ') + (matcher.reset().matches() ? ' whole' : ' part')
        } catch (PatternSyntaxException e) {
            result = "invalid ${e.index} ${e.description}"
        }
        println "$pattern\t$text\t$result"
    }
}
