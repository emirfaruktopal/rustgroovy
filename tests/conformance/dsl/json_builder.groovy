import groovy.json.JsonBuilder

def builder = new JsonBuilder()
builder.person {
    name 'Ann'
    age 30
    tags 'a', 'b'
    address {
        city 'İzmir'
        zip(35000)
    }
    phones([[type: 'home'], [type: 'work']])
}
println builder
println builder.toPrettyString()
println builder.content.getClass().name
println builder.content.person.name

def items = new JsonBuilder()
items.items([1, 2, 3]) { n ->
    id n
    square n * n
}
println items

def users = new JsonBuilder()
users([[name: 'x', admin: true], [name: 'y', admin: false]]) { user ->
    name user.name
    role user.admin ? 'admin' : 'user'
}
println users

def root = new JsonBuilder()
root(id: 1) { extra 'yes' }
println root
root { a 1; b([1, 2]) }
println root
root.config(debug: true) { level 'info' }
println root
root.empty()
println root
root([1, 'two', null])
println root
root(5)
println root

println new JsonBuilder([a: [1, 2], b: 'c'])
println new JsonBuilder().toString()
println new JsonBuilder().toPrettyString()

def keys = new JsonBuilder()
keys {
    none()
    pair 1, 2
    nothing null
}
println keys
println keys.content.pair.getClass().name
println "builder in a string: ${new JsonBuilder([x: 1])}"

try {
    new JsonBuilder().root(1, 2)
} catch (e) {
    println "${e.class.name}: ${e.message}"
}
try {
    new JsonBuilder().with { a 1 }
} catch (e) {
    println "${e.class.name}: ${e.message}"
}
try {
    def b = new JsonBuilder()
    b { a missing }
} catch (e) {
    println "${e.class.name}: ${e.message}"
}
try {
    new JsonBuilder().foo
} catch (e) {
    println "${e.class.name}: ${e.message}"
}
