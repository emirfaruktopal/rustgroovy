def words = ['pear', 'fig', 'apple', 'Kiwi', 'date']
println words.sort(false)
println words.sort(false) { it.size() }
println words.sort(false) { a, b -> b <=> a }
println words.toSorted { a, b -> a.size() <=> b.size() ?: a <=> b }
println words
println words.sort()
println words
println([3, 1.5, 2L, -1G].sort())
println([null, 'b', null, 'a'].sort())
println([[2, 'b'], [1, 'z'], [2, 'a']].sort { it[0] })
println([2, 'a', 1, 'b'].sort())
println([5, 3, 9].min() + [5, 3, 9].max())
println(words.max { it.size() } + words.min { a, b -> a.size() <=> b.size() })
println([1, 2, 1, 3, 2].unique())
println(['a', 'B', 'A', 'b'].unique { it.toLowerCase() })
println([1, 2, 1].unique(false) { a, b -> a <=> b })
println([3, 1, 2].toSet().sort { -it })
println([3, 1, 2].reverse() + [3, 1, 2].toSorted())
