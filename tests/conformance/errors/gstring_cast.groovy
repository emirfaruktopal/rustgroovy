def attempt(Closure action) {
    try {
        println action()
    } catch (e) {
        println "${e.class.name}: ${e.message}"
    }
}

class Plain {
    List items
}

def one = 1
attempt { (List) "a$one" }
attempt { (Map) "a$one" }
attempt { (Plain) "a$one" }
attempt { "a$one" as Plain }
attempt { (Closure) "a$one" }
attempt { Set set = "a$one"; set }
attempt { new Plain(items: "a$one") }
attempt { (Integer) "a$one" }
attempt { (char) "a$one" }
attempt { (BigDecimal) "a$one" }
attempt { (Number) "a$one" }
attempt { (List) 'a1' }
attempt { (double) "$one" }

def calls = 0
attempt { (Map) "a${-> calls++; one}" }
println calls
attempt { (Integer) "a${-> calls++; one}" }
println calls
attempt { (int) "${-> calls++; one}" }
println calls
