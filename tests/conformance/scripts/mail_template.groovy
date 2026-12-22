// Fills a text template with conditions, loops and filters.
class Template {
    private final List<String> lines
    private final Map<String, Closure> filters = [
        upper: { it.toString().toUpperCase() },
        money: { String.format(Locale.US, '%,.2f', it as BigDecimal) },
        title: { it.toString().split(' ').collect { word -> word.capitalize() }.join(' ') },
    ]

    Template(String text) { lines = text.stripIndent().trim().readLines() }

    Template filter(String name, Closure code) {
        filters[name] = code
        this
    }

    String render(Map values) { renderLines(lines, values).join('\n') }

    private List<String> renderLines(List<String> part, Map values) {
        def out = []
        int i = 0
        while (i < part.size()) {
            def line = part[i]
            switch (line.trim()) {
                case ~/#each (\w+) as (\w+)/:
                    def (list, name) = (line =~ /#each (\w+) as (\w+)/)[0][1, 2]
                    int end = closing(part, i)
                    values[list].eachWithIndex { item, index ->
                        out.addAll(renderLines(part.subList(i + 1, end), values + [(name): item, index: index + 1]))
                    }
                    i = end
                    break
                case ~/#if .*/:
                    int end = closing(part, i)
                    if (lookup(line.trim() - '#if ', values)) out.addAll(renderLines(part.subList(i + 1, end), values))
                    i = end
                    break
                default:
                    out << line.replaceAll(/\{\{\s*([\w.]+)\s*(?:\|\s*(\w+)\s*)?}}/) { all, path, filter ->
                        def value = lookup(path, values)
                        filter ? filters[filter](value) : value
                    }
            }
            i++
        }
        out
    }

    private int closing(List<String> part, int from) {
        int depth = 0
        for (i in from..<part.size()) {
            def line = part[i].trim()
            if (line.startsWith('#each') || line.startsWith('#if')) depth++
            if (line == '#end' && --depth == 0) return i
        }
        throw new IllegalArgumentException("no #end for '${part[from].trim()}'")
    }

    private Object lookup(String path, Map values) {
        path.tokenize('.').inject(values) { object, name -> object?."$name" }
    }
}

def template = new Template('''
    Dear {{ customer.name | title }},

    your order {{number}} contains:
    #each items as item
      {{index}}. {{ item.name | upper }} x {{item.count}}: {{ item.price | money }}
      #if item.gift
         (wrapped as a gift)
      #end
    #end
    #if discount
    You save {{ discount | percent }}.
    #end
    Total: {{ total | money }} EUR
    ''').filter('percent') { "${it * 100 as int}%" }

def order = [
    customer: [name: 'ada lovelace'],
    number  : 1815,
    items   : [
        [name: 'Notebook', count: 2, price: 4.5, gift: true],
        [name: 'Engine', count: 1, price: 12500, gift: false],
    ],
    discount: null,
]
order.total = order.items.sum { it.count * it.price }
println template.render(order)
println '=' * 30
println template.render(order + [discount: 0.15, items: order.items.take(1), total: 7.65])

try {
    new Template('#each items as item\nx').render(items: [1])
} catch (IllegalArgumentException e) {
    println e.message
}
