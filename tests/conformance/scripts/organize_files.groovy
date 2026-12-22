// Creates a directory with files, sorts them into folders and edits them.
def root = new File(System.getProperty('java.io.tmpdir') ?: '.', 'organize-files-example')
root.deleteDir()
assert root.mkdirs() : "cannot create $root"

try {
    ['notes.txt': 'first line\nTODO: second line\nthird line\n',
     'a.properties': '# settings\ncolor=blue\nsize = 12\n\nurl=http://example.org/?a=b\n',
     'photo.jpg': 'not really a photo',
     'README': 'Read me',
     'todo.txt': 'TODO: write tests\nTODO: buy milk\ndone: sleep\n'].each { name, text ->
        new File(root, name).text = text
    }

    def folders = [txt: 'texts', properties: 'config'].withDefault { 'other' }
    root.listFiles().findAll { it.isFile() }.sort { it.name }.each { file ->
        def dot = file.name.lastIndexOf('.')
        def folder = new File(root, folders[dot < 0 ? '' : file.name.substring(dot + 1)])
        folder.mkdir()
        assert file.renameTo(new File(folder, file.name))
        println "$file.name -> $folder.name"
    }

    def settings = [:]
    new File(root, 'config/a.properties').eachLine { line ->
        if (!line.trim() || line.startsWith('#')) return
        def (key, value) = line.split('=', 2)*.trim()
        settings[key] = value
    }
    println settings

    def todos = []
    new File(root, 'texts').eachFileMatch(~/.*\.txt/) { file ->
        file.eachLine { line, number ->
            if (line =~ /^TODO/) todos << "$file.name:$number ${line - 'TODO: '}"
        }
    }
    todos.sort().each { println it }

    def notes = new File(root, 'texts/notes.txt')
    notes.text = notes.readLines().collect { it.replaceFirst(/^TODO: /, '') }.join('\n')
    notes << '\nadded at the end'
    notes.withWriterAppend { it.writeLine('!') }
    println notes.text
    println "${notes.length()} bytes"

    def total = 0
    def names = []
    root.eachFileRecurse { file ->
        if (file.file) {
            total += file.size()
            names << file.path.substring(root.path.length() + 1).replace('\\', '/')
        }
    }
    println names.sort()
    println "$total bytes in all files"
} finally {
    root.deleteDir()
}
println root.exists()
