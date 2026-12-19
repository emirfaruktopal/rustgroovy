// A small HTML builder with closure delegates and methodMissing.
class Html {
    private List lines = []
    private int depth = 0

    def methodMissing(String tag, args) {
        def attributes = args.find { it instanceof Map } ?: [:]
        def body = args.find { it instanceof Closure }
        def text = args.find { !(it instanceof Map) && !(it instanceof Closure) }
        def attrs = attributes.collect { k, v -> " $k=\"$v\"" }.join()
        def indent = '  ' * depth
        if (body) {
            lines << "$indent<$tag$attrs>"
            depth++
            body.delegate = this
            body.resolveStrategy = Closure.DELEGATE_FIRST
            body()
            depth--
            lines << "$indent</$tag>"
        } else {
            lines << "$indent<$tag$attrs>${text ?: ''}</$tag>"
        }
        this
    }

    String toString() { lines.join('\n') }
}

def page = new Html()
page.html {
    head { title 'Shop' }
    body(class: 'main') {
        h1 'Products'
        ul {
            ['pen', 'cup'].each { item -> li item }
        }
        p(id: 'end', 'Bye')
    }
}
println page
