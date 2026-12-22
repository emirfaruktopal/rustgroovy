def stock = [apples: 3]
try {
    assert stock.apples > 5 : "only ${stock.apples} apples"
} catch (AssertionError e) {
    println e.message
}
assert stock.apples == 3 : 'not evaluated ' + stock.pears.size()
assert stock.pears, 'no pears in ' + stock
