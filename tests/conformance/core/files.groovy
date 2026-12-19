def notes = new File('notes.txt')
println([notes.name, notes.path, notes.parent, notes.exists()])

notes.text = 'first\r\nsecond\n'
notes << 'third' << '\n'
notes.append([4, 5])
println notes.readLines()
println notes.length()
def result = notes.eachLine { line, number -> println "$number: $line"; line.size() }
println result

notes.withWriter { writer ->
    writer.write('a')
    writer << 1 << '\n'
    writer.println('b')
    writer.print([c: 2])
    writer.newLine()
}
print notes.text
notes.write('done')
println notes.text

def dir = new File('reports')
println([dir.mkdir(), dir.mkdir(), dir.isDirectory(), dir.isFile()])
new File(dir, 'b.csv').text = 'b'
new File('reports/a.csv').text = 'a'
new File('reports//nested/').mkdirs()
println dir.listFiles().sort()*.name
def seen = []
dir.eachFile { seen << "$it.name:${it.isDirectory()}" }
println seen.sort()
println([new File(dir, 'a.csv').parent, new File(dir, 'a.csv').parentFile.name])
println([dir.delete(), new File('reports/nested').delete()])
println new File('reports/a.csv') == new File('reports//a.csv/')
println([new File('b') <=> new File('a'), [new File('y'), new File('x')].sort()])
println([notes.delete(), notes.delete(), notes.exists(), notes.length()])

try {
    notes.text
} catch (FileNotFoundException e) {
    println e.message
}
try {
    new File('missing/out.txt').text = 'x'
} catch (IOException e) {
    println "${e.class.simpleName}: ${e.message}"
}
try {
    def kept
    new File('w.txt').withWriter { kept = it }
    kept.write('late')
} catch (IOException e) {
    println e.message
}
