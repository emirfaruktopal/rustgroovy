// Turns a CSV file with quoted fields into a report.
def csv = '''\
date,region,product,quantity,price
2024-01-05,North,"Desk, small",3,120.50
2024-01-17,South,Chair,10,45.00
2024-02-02,North,Chair,4,45.00
2024-02-11,East,"Lamp ""Sun""",7,19.99
2024-02-28,South,"Desk, small",1,118.00
2024-03-09,East,Chair,,45.00
2024-03-15,North,"Lamp ""Sun""",12,18.75
'''

List<String> parseLine(String line) {
    def fields = []
    def field = new StringBuilder()
    boolean quoted = false
    for (int i = 0; i < line.length(); i++) {
        char c = line.charAt(i)
        if (c == '"') {
            if (quoted && i + 1 < line.length() && line[i + 1] == '"') {
                field << '"'
                i++
            } else {
                quoted = !quoted
            }
        } else if (c == ',' && !quoted) {
            fields << field.toString()
            field.setLength(0)
        } else {
            field << c
        }
    }
    fields << field.toString()
    return fields
}

def lines = csv.readLines()
def header = parseLine(lines.head())
def rows = lines.tail().collect { line -> [header, parseLine(line)].transpose().collectEntries() }

def (valid, invalid) = rows.split { it.quantity }
invalid.each { println "No quantity: $it" }

def sales = valid.collect { row ->
    row + [quantity: row.quantity.toInteger(), price: row.price.toBigDecimal(), month: row.date[0..6]]
}
sales.each { it.total = it.quantity * it.price }

def table(String title, Map<String, BigDecimal> values) {
    def width = values.keySet()*.size().max()
    println "\n$title"
    println '-' * (width + 12)
    values.each { name, value ->
        println name.padRight(width) + value.setScale(2).toString().padLeft(12)
    }
}

def sumBy = { Closure key ->
    sales.groupBy(key).collectEntries { k, list -> [k, list.sum { it.total }] }
}

table 'Per region', sumBy { it.region }.sort()
table 'Per month', sumBy { it.month }
table('Per product', sumBy { it.product }.sort { -it.value })

def total = sales*.total.sum()
println "\nTotal: $total"
println "Average sale: ${(total / sales.size()).round(2)}"

def best = sales.max { it.total }
println "Best sale: ${best.subMap(['date', 'product', 'total'])}"

def matrix = sales.groupBy({ it.region }, { it.month })
matrix.sort().each { region, months ->
    println "$region: " + months.collect { month, list -> "$month=${list.sum { it.quantity }}" }.join(' ')
}
assert sales.every { it.total > 0 } : 'every sale must have a total'
