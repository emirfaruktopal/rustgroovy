def bits = new BitSet()
[1, 3, 64, 70].each { bits.set(it) }
def other = new BitSet(100)
other.set(3, 6)
other[70] = true
println "$bits $other"
println "${bits.length()} ${bits.size()} ${bits.cardinality()} ${bits.empty} ${bits.hashCode()}"
println "${other.length()} ${other.size()} ${other.cardinality()} ${other.isEmpty()} ${other.hashCode()}"

println "${bits[1]} ${bits[2]} ${bits[-1]} ${bits.get(3)} ${bits[999]}"
println "${bits[1..3]} ${bits[3..<70]} ${bits[3..0]} ${bits.get(2, 70)}"

// In Groovy, only `andNot` changes the bits.
println "${bits & other} ${bits | other} ${bits ^ other}"
println "${bits.and(other)} ${bits.or(other)} ${bits.xor(other)}"
println "$bits $other ${bits.intersects(other)}"
bits.andNot(other)
println bits
println "${(~bits).length()} ${(~bits).cardinality()}"

bits.flip(0, 5)
bits.clear(2)
bits[10..12] = true
bits[11] = false
bits.set(20, false)
println bits
println bits.nextSetBit(5) + ' ' + bits.nextClearBit(0) + ' ' + bits.nextSetBit(65)
println bits.previousSetBit(9) + ' ' + bits.previousClearBit(4) + ' ' + bits.previousSetBit(500)

def copy = bits.clone()
println "${copy == bits} ${copy.is(bits)} ${[(bits): 'found'][copy]}"
copy.clear()
println "$copy $bits ${copy ? 'true' : 'false'} ${copy == bits}"

def primes = new BitSet()
primes.set(2, 50)
for (int i = 2; i * i < 50; i++) {
    if (primes[i]) {
        for (int j = i * i; j < 50; j += i) primes.clear(j)
    }
}
def found = []
for (int i = primes.nextSetBit(0); i >= 0; i = primes.nextSetBit(i + 1)) found << i
println found

def attempt = { action ->
    try {
        println action()
    } catch (Exception e) {
        println "${e.class.name}: ${e.message}"
    }
}
attempt { new BitSet(-1) }
attempt { bits.set(-1) }
attempt { bits.get(5, 2) }
attempt { bits.clear(-2, 2) }
attempt { bits.nextSetBit(-1) }
attempt { bits.previousSetBit(-2) }
attempt { ~new BitSet() }
attempt { bits[-1] = true }
