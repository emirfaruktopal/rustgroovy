def total = 0
50.times { total += (1..20000).collect { it * 2 }.findAll { it % 3 == 0 }.sum() }
println total
