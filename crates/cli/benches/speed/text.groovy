def text = new StringBuilder()
for (int i = 0; i < 300000; i++) text << i << ','
println text.toString().split(',').collect { it.toInteger() }.sum()
