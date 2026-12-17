def numbers = [1, 2, 3, 4, 5, 6]
println numbers.find { it > 3 }
println numbers.find { it > 9 }
println numbers.findAll { it % 2 }
println([0, 1, '', 'a', null, []].findAll())
println numbers.findIndexOf { it == 3 }
println numbers.findIndexValues { it % 2 == 0 }
println numbers.findResult { it > 2 ? it * 10 : null }
println numbers.findResults { it > 4 ? it * 10 : null }
println numbers.any { it > 5 } && numbers.every { it > 0 }
println numbers.inject { a, b -> a * b }
println numbers.inject('') { text, n -> text + n }
println numbers.sum { it / 2 }
println numbers.count { it > 2 }
println numbers.split { it > 4 }
println numbers.groupBy { it % 3 }
println numbers.groupBy({ it % 2 }, { it > 3 })
println numbers.countBy { it % 2 ? 'odd' : 'even' }
println numbers.collectMany { [it] * (it % 3) }
println numbers.collectEntries { [it, it * it] }
println numbers.takeWhile { it < 3 } + numbers.dropWhile { it < 5 }
println(['a1', 'b', 'c2'].grep(~/.\d/))
println([1, 'a', 2.5].grep(Number))
numbers.eachWithIndex { n, i -> if (i % 4 == 0) print "$i:$n " }
println()
numbers.removeAll { it < 3 }
numbers.retainAll { it != 5 }
println numbers
println([1, 2].average() + [1, 2].sum())
