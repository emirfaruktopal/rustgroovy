import java.nio.ByteBuffer
import java.util.concurrent.atomic.AtomicReference

def bytes = Base64.decoder.decode('aGk/')
println bytes
println bytes.length
println bytes[0]
println bytes[0].class
bytes[2] = 33
println Base64.encoder.encodeToString(bytes)
println ByteBuffer.wrap(bytes).get(1)
println bytes.toList()
println bytes.class
println Arrays.equals(bytes, Base64.decoder.decode('aGkh'))

def items = [3, 1, 2].toArray()
Arrays.sort(items)
println items
items[0] = 'x'
println Arrays.toString(items)
println items.class

def letters = new StringBuilder('text')
def holder = new AtomicReference(letters)
letters << 5
println holder.toString()
println letters.toList()

println new TreeMap([b: 1, a: 2]).toSorted()
