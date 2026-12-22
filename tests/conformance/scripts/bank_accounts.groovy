// Accounts with traits, own exceptions and a history of transactions.
import groovy.transform.Canonical

enum Kind {
    DEPOSIT('+'), WITHDRAWAL('-'), INTEREST('%')

    final String sign

    Kind(String sign) { this.sign = sign }
}

@Canonical
class Transaction {
    Kind kind
    BigDecimal amount
    String note = ''
}

class InsufficientFunds extends RuntimeException {
    final BigDecimal missing

    InsufficientFunds(BigDecimal missing) {
        super("$missing missing")
        this.missing = missing
    }
}

trait Audited {
    private List<String> trail = []

    void audit(String message) { trail << "${getClass().simpleName}: $message".toString() }
    List<String> getTrail() { trail.asImmutable() }
}

interface Fee {
    BigDecimal of(BigDecimal amount)
}

abstract class Account implements Audited {
    private static int next = 1
    final String id = "ACC-${next++}"
    final String owner
    protected BigDecimal balance = 0
    final List<Transaction> history = []
    Fee fee = { 0 }

    Account(String owner) { this.owner = owner }

    abstract BigDecimal getLimit()

    BigDecimal getBalance() { balance }

    Account plus(BigDecimal amount) {
        if (amount <= 0) throw new IllegalArgumentException("Invalid amount: $amount")
        book(Kind.DEPOSIT, amount)
    }

    Account minus(BigDecimal amount) {
        def total = amount + fee.of(amount)
        def missing = total - balance - limit
        if (missing > 0) {
            audit("refused $amount")
            throw new InsufficientFunds(missing)
        }
        book(Kind.WITHDRAWAL, total, total == amount ? '' : 'with fee')
    }

    protected Account book(Kind kind, BigDecimal amount, String note = '') {
        balance += kind == Kind.WITHDRAWAL ? -amount : amount
        history << new Transaction(kind, amount, note)
        this
    }

    String toString() { "$id $owner ${balance.setScale(2)}" }
}

class Giro extends Account {
    Giro(String owner) {
        super(owner)
        fee = { amount -> (amount * 0.01).setScale(2, BigDecimal.ROUND_HALF_UP) }
    }

    BigDecimal getLimit() { 100 }
}

class Savings extends Account {
    BigDecimal rate = 0.025

    Savings(String owner) { super(owner) }

    BigDecimal getLimit() { 0 }

    void addInterest() { book(Kind.INTEREST, (balance * rate).setScale(2, BigDecimal.ROUND_HALF_UP)) }
}

def transfer(Account from, Account to, BigDecimal amount) {
    from - amount
    to + amount
    println "moved $amount from $from.owner to $to.owner"
}

def giro = new Giro('Ada')
def savings = new Savings('Grace')
giro + 250.00
savings + 1000
transfer(giro, savings, 199.99)
transfer(giro, savings, 100)
try {
    transfer(giro, savings, 500)
} catch (InsufficientFunds e) {
    println "refused: $e.message (${e.missing.class.simpleName})"
}
try {
    giro + -5
} catch (IllegalArgumentException e) {
    println e.message
}
savings.addInterest()

[giro, savings].each { account ->
    println account
    account.history.each { println "  $it.kind.sign${it.amount.toString().padLeft(10)} $it.note" }
}
println giro.trail
println savings.trail
println giro.history.first()
println giro.history.first() == new Transaction(Kind.DEPOSIT, 250.00)
def totals = [giro, savings]*.history.flatten().groupBy { it.kind }.collectEntries { k, v -> [k, v*.amount.sum()] }
println totals
