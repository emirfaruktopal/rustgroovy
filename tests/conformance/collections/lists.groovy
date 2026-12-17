def list = [3, 1, 2]
println "$list ${list.size()} ${list.empty} ${[] ? 'full' : 'empty'}"
list << 5
list.add(0, 9)
list += [7, 8]
list -= 9
println list
println([list[0], list[-1], list[99], list[1..2], list[2..0], list[0, 2], list[-2..-1]])
list[8] = 'far'
println list
list[0..1] = ['x']
println list
println list.remove(0)
println list.removeElement(2)
println list

println([1, [2, [3, null]]].flatten())
println([1, 2] * 2)
println([1, 2, 3, 4, 5].collate(2))
println([1, 2, 3, 4, 5].collate(2, 1, false))
println([[1, 2], [3, 4]].transpose())
println([[1, 2], ['a', 'b']].combinations())
println([1, 2, 3].withIndex())
println(['a', 'b'].indexed(1))
println([1, 2, 3, 4].with { [take(2), drop(2), takeRight(1), dropRight(3), head(), tail(), init(), last()] })
println([1, 2, 2, 3].with { [intersect([2, 3]), minus(2), plus([4]), disjoint([9]), contains(3), indexOf(2), lastIndexOf(2), count(2)] })
println([1, 1.0, 1L] == [1.0, 1L, 1])
println([1, 2] as Set == [2, 1] as Set)
println([null, 'a', "b${1}", 1.50, 'c' as char])
println(-[1, [2, -3]])
println([[a: 1], [a: 2], [b: 3]]*.a)
println([[a: 1], [a: 2]].a)
println([*[1, 2], 3, *(4..5)])
println([1, 2, 3].join('-') + [].join('-') + ['x', null].join(', '))
