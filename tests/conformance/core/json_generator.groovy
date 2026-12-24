import groovy.json.JsonBuilder
import groovy.json.JsonGenerator
import groovy.json.JsonOutput
import java.time.LocalDate

class Person {
    String name
    Integer age
    def secret = 'x'
    LocalDate born = LocalDate.of(2000, 1, 2)
}

def person = new Person(name: 'Zoë')

def dates = new JsonGenerator.Options()
    .excludeNulls()
    .excludeFieldsByName('secret')
    .addConverter(LocalDate) { it.toString() }
    .build()
println dates.toJson(person)
println dates.toJson([a: null, b: [null, 1, [null]], c: [null] as Set, secret: 1, d: LocalDate.of(2024, 5, 6)])
println "[${dates.toJson(null)}]"

def raw = new JsonGenerator.Options().disableUnicodeEscaping().build()
println raw.toJson(['é€': "\u0001\"\\/\n", c: 'ü' as char])
println JsonOutput.toJson(['é€': "\u0001\"\\/\n"])

def names = { Object... args -> new JsonGenerator.Options().excludeFieldsByName(*args).build() }
println names('a', 'b').toJson([a: 1, b: 2, c: [a: 3, d: 4]])
println names(['a', 'b']).toJson([a: 1, b: 2, c: 3])
println names("${'a'}").toJson([a: 1, b: 2])
println names('key').toJson([a: 1].entrySet()[0])

def types = { Object... args -> new JsonGenerator.Options().excludeFieldsByType(*args).build() }
println types(Number).toJson([a: 1, b: 2.5, c: 'x', d: [1, 'y'], e: null, f: [1, 2] as int[]])
println types([String, List]).toJson([a: 1, b: 'x', c: [1]])
println "[${types(String).toJson('x')}]"
println types(Enum, Integer).toJson(LocalDate.of(2024, 1, 2))
println types(LocalDate).toJson(person)

def convert = { Class type, Closure closure -> new JsonGenerator.Options().addConverter(type, closure).build() }
println convert(Integer) { value, key -> "$key=$value" }.toJson([a: 1, b: [2], c: 3L])
println convert(Integer) { it > 0 ? [it - 1] : 'end' }.toJson(2)
println convert(Person) { Person p, String key -> [key: key, name: p.name] }.toJson([p: person])
println convert(Integer) { value, key = 'none' -> key }.toJson([a: 1])
println convert(Map) { it.size() }.toJson([[a: 1, b: 2], [:]])

def last = new JsonGenerator.Options()
    .addConverter(Integer) { 'first' }
    .addConverter(Number) { 'second' }
    .addConverter(Integer) { 'third' }
    .build()
println last.toJson([1, 2L])

def fails = { Closure code ->
    try {
        println code()
    } catch (Exception e) {
        println "${e.class.name}: ${e.message}"
    }
}
fails { convert(Integer) { -> 1 } }
fails { convert(Integer) { String s -> 1 } }
fails { convert(Integer) { a, int b -> 1 } }
fails { new JsonGenerator.Options().addConverter(null) { 1 } }
fails { convert(Integer, null) }
fails { convert(Integer) { null }.toJson(1) }
fails { dates.toJson([(null): 1]) }
fails { dates.write(1) }

def options = new JsonGenerator.Options()
JsonGenerator before = options.build()
println options.excludeNulls().is(options)
println before.toJson([a: null]) + options.build().toJson([a: null])
println([before.class.name, options.class.name, before instanceof JsonGenerator, JsonGenerator.Options.simpleName])
println([before.isExcludingValues(null), dates.isExcludingValues(null), dates.isExcludingFieldsNamed('secret')])

def builder = new JsonBuilder(raw)
builder.people {
    first person.name
    other([1, 2]) { id it }
}
println builder
println builder.toPrettyString()
println new JsonBuilder([a: null, b: person], dates)
