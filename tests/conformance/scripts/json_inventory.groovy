// Reads JSON, changes its structure and writes it again.
import groovy.json.JsonOutput
import groovy.json.JsonSlurper

def input = '''
{
  "warehouse": "Central",
  "items": [
    {"sku": "A-100", "name": "Bolt", "stock": 250, "price": 0.15, "tags": ["metal", "small"]},
    {"sku": "A-200", "name": "Drill", "stock": 4, "price": 89.9, "tags": ["tool"], "supplier": {"name": "Toolix", "days": 5}},
    {"sku": "B-310", "name": "Paint \\u00fc", "stock": 0, "price": 24, "tags": []},
    {"sku": "B-311", "name": "Brush", "stock": 32, "price": 3.5, "tags": ["small"], "supplier": null}
  ],
  "limits": {"default": 10, "A-100": 500}
}
'''

def data = new JsonSlurper().parseText(input)

def limit = { item -> data.limits[item.sku] ?: data.limits.default }

def orders = data.items
    .findAll { it.stock < limit(it) }
    .collect { item ->
        def missing = limit(item) - item.stock
        [
            sku     : item.sku,
            amount  : missing,
            cost    : missing * item.price,
            supplier: item.supplier?.name ?: 'unknown',
            urgent  : item.stock == 0,
        ]
    }
    .sort { a, b -> b.urgent <=> a.urgent ?: a.sku <=> b.sku }

println JsonOutput.prettyPrint(JsonOutput.toJson(warehouse: data.warehouse, orders: orders))

def byTag = data.items.inject([:].withDefault { [] }) { result, item ->
    item.tags.each { result[it] << item.name }
    result
}
println byTag
println JsonOutput.toJson(byTag)

def value = data.items.sum { it.stock * it.price }
println "Value of ${data.warehouse}: $value"

// Visits every value of the document.
def paths = []
def visit
visit = { node, path ->
    switch (node) {
        case Map:
            node.each { k, v -> visit(v, path ? "$path.$k" : k) }
            break
        case List:
            node.eachWithIndex { v, i -> visit(v, "$path[$i]") }
            break
        case null:
            paths << "$path is null"
            break
        case Number:
            if (node > 100) paths << "$path = $node"
    }
}
visit(data, '')
paths.each { println it }

try {
    new JsonSlurper().parseText('{"items": [1, 2}')
} catch (groovy.json.JsonException e) {
    println "Invalid: ${e.message.readLines().first()}"
}
