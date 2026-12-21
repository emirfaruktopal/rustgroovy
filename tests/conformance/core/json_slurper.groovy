import groovy.json.JsonSlurper
import groovy.json.JsonException

def slurper = new JsonSlurper()
def order = slurper.parseText('''
{
  "id": 7,
  "customer": {"name": "Ayşe", "vip": true},
  "items": [
    {"sku": "A-1", "qty": 2, "price": 9.90},
    {"sku": "B-2", "qty": 1, "price": 120.5}
  ],
  "note": null
}
''')
println order
println order.getClass().name
println order.customer.name
println order.items*.sku
println order.items.sum { it.qty * it.price }
println order.note == null
println order.keySet()
println order.toString()
println order == [id: 7, customer: [name: 'Ayşe', vip: true],
                  items: [[sku: 'A-1', qty: 2, price: 9.90], [sku: 'B-2', qty: 1, price: 120.5]], note: null]

def numbers = slurper.parseText('[1, -5, 2147483648, 92233720368547758070, 1.50, 1e3, 1.5E-2, -0, -0.0, 0001]')
numbers.each { println "$it ${it.getClass().simpleName}" }

println slurper.parseText('"a\\"b\\\\c\\/d\\t\\u00e9"')
println slurper.parseText('{"a": 1, "a": 2}')
println slurper.parseText('[[], {}, [[]]]')
println slurper.parseText('true')
println slurper.parseText(' null ')
println slurper.parseText('{"a": 1} trailing')

def map = slurper.parseText('{"b": 1}')
map.c = 2
map.remove('b')
println map
println map.getClass().simpleName
println map.findAll { true }.getClass().simpleName

for (text in ['{"a": }', '{"a": 1', '[1, 2', '[1,]', '{a: 1}', 'tru', '{"a" 1}', '[1 2]', '{"a":1,', '["\\x"]', '[' * 1001 + ']' * 1001]) {
    try {
        slurper.parseText(text)
    } catch (JsonException e) {
        println e.message
        println '--'
    }
}
try {
    slurper.parseText('')
} catch (IllegalArgumentException e) {
    println e.message
}

new File('data.json').text = '{"list": [1, 2, 3]}'
println slurper.parse(new File('data.json')).list.sum()
try {
    slurper.parse(new File('missing.json'))
} catch (JsonException e) {
    println e.message
}
