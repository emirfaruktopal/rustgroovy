def root = new File('directories')
def path = { File file -> file.path.replace('\\', '/') }
println new File(root, 'a/b').mkdirs()
new File(root, 'x.txt').text = '1'
new File(root, 'y.csv').text = '22'
new File(root, 'a/b/w.txt').text = '333'

def seen = []
root.eachFileRecurse { seen << path(it) }
println seen.sort()
seen = []
root.eachDirRecurse { seen << path(it) }
println seen
root.eachFileMatch(~/.*\.txt/) { println path(it) }
root.eachDir { println path(it) }

def moved = new File(root, 'z.txt')
println new File(root, 'x.txt').renameTo(moved)
println new File(root, 'x.txt').exists()
moved.withWriterAppend { it.writeLine(' and more') }
print moved.text
println moved.size()
println moved.createNewFile()
println new File(root, 'none').renameTo(moved)
println moved.deleteDir()
println root.deleteDir()
println root.exists()
println root.deleteDir()
