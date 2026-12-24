[null, 0, 64, 65, 129, 200].each { size ->
    def bits = size == null ? new BitSet() : new BitSet(size)
    def sizes = [bits.size()]
    [0, 64, 128, 256, 1000, 1024].each {
        bits.set(it)
        sizes << bits.size()
    }
    println "$size $sizes ${(~bits).cardinality()}"
}

// A clone keeps the size that was asked for, but not one that came from growing.
def asked = new BitSet(200)
asked.set(1)
println "${asked.clone().size()} ${asked.size()}"
asked.set(300)
asked.clear(300)
println "${asked.size()} ${asked.clone().size()} ${asked.size()}"

def small = new BitSet()
def large = new BitSet(640)
large.set(130)
println "${(small | large).size()} ${(small ^ large).size()} ${(large | small).size()} ${(small & large).size()}"
