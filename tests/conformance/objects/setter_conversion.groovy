// Assigning a property converts the value for its only setter.
enum Size { S, L }

class Shirt {
    Size size
    String label
    long price
    BigDecimal tax
    void setSize(Size size) { this.size = size == Size.S ? Size.L : size }
    void setLabel(String label) { this.label = "<$label>" }
    void setPrice(long price) { this.price = price * 2 }
}

class Tee extends Shirt {
    void setPrice(long price) { super.setPrice(price + 1) }
}

class Either {
    def value
    void setChoice(Size size) { value = size }
    void setChoice(Integer number) { value = number }
}

def shirt = new Shirt(size: 'S', label: 5, price: 9.9)
println([shirt.size, shirt.label, shirt.price])
shirt.label = [1, 2]
shirt.tax = 0.1d
println([shirt.label, shirt.tax])
shirt.with { price = 1.5 }
println shirt.price
def tee = new Tee()
tee.price = 2.7
println tee.price
def either = new Either()
either.choice = 4
println either.value
try {
    either.choice = 'S'
} catch (MissingMethodException e) {
    println e.message.readLines()[0]
}
try {
    shirt.size = 'XL'
} catch (IllegalArgumentException e) {
    println e.message
}
println shirt.size
