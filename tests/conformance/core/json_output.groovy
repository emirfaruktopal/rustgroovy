import groovy.json.JsonOutput

println JsonOutput.toJson([name: 'Ali', tags: ['a', 'b'], nested: [x: 1, y: [true, null]]])
println JsonOutput.toJson(['quote " backslash \\ slash / tab \t newline \n é 😀 \u0001 \u007f'])
println JsonOutput.toJson([1, 2L, 3.0d, 1.5f, 10G, 1.50G, 1e20d, 0.00001d, -0.0d, (byte) 4, (short) 5])
println JsonOutput.toJson('text')
println JsonOutput.toJson(null)
println JsonOutput.toJson(true)
println JsonOutput.toJson(42)
println JsonOutput.toJson('c' as char)
def v = 3
println JsonOutput.toJson(["key$v": "value$v"])
println JsonOutput.toJson([(1): 'one', (2.5G): 'x', '': 'empty'])
println JsonOutput.toJson(1..3)
println JsonOutput.toJson([a: 1].entrySet())
println JsonOutput.toJson([:])
println JsonOutput.toJson([])
println JsonOutput.toJson([a: [], b: [:], c: ['']])
println JsonOutput.toJson { name 'closure'; size 2 }

for (value in [Double.NaN, Double.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY]) {
    try {
        JsonOutput.toJson([value])
    } catch (e) {
        println "${e.class.name}: ${e.message}"
    }
}
try {
    JsonOutput.toJson([(null): 1])
} catch (e) {
    println "${e.class.name}: ${e.message}"
}

println JsonOutput.prettyPrint('{"a":1,"b":[1,{"c":[]}],"d":{},"e":"x y","f":1.50,"g":"\\u00e9\\/","h":null}')
println JsonOutput.prettyPrint(' [ 1 , "a\\"b" , true ] ')
println JsonOutput.prettyPrint('5')
println JsonOutput.prettyPrint('{"a":')
println JsonOutput.prettyPrint(JsonOutput.toJson([list: [1, 2], map: [k: 'v']]))
