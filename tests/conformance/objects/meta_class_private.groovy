// Methods that metaClass adds do not replace private ones of the class with the
// same parameters, but added getters do for properties.
class Account {
    private secret(int x) { "private int $x" }
    private secret(String x) { "private String $x" }
    private wide(Object x) { "private Object $x" }
    private token() { 'private token' }
    private pair(int x, int y = 2) { "private pair $x $y" }
    private getCode() { 'private code' }
    private static make(int x) { "private static $x" }
    private late(int x) { "private late $x" }

    def calls() { [secret(1), this.secret(1), [1].collect { secret(it) }] }
    def others() { [secret('a'), secret([2]), wide(1), wide('b')] }
    def tokens() { [token(), token(1)] }
    def pairs() { [pair(1), pair(1, 3)] }
    def codes() { [code, getCode()] }
    static made() { [make(1), [2].collect { make(it) }] }
}

class Savings extends Account {
    def own() { secret(1) }
}

Account.metaClass.secret = { int x -> "added int $x" }
Account.metaClass.wide = { int x -> "added wide $x" }
Account.metaClass.token = { "added token $it" }
Account.metaClass.pair = { int x -> "added pair $x" }
Account.metaClass.getCode = { -> 'added code' }
Account.metaClass.static.make = { int x -> "added static $x" }

def account = new Account()
println account.calls()
println account.others()
println account.tokens()
println account.pairs()
println account.codes()
println Account.made()
println Account.make(3)
println([account.secret(4), account.wide(4), account.token(), account.token(4), account.make(4)])

def savings = new Savings()
println savings.calls()
println([savings.token(), savings.token(5)])
for (call in [{ savings.secret(5) }, { savings.pair(5) }, { savings.make(5) }, { savings.own() }]) {
    try {
        println call()
    } catch (MissingMethodException e) {
        println 'missing'
    }
}

def single = new Account()
single.metaClass.late = { int x -> "added late $x" }
single.metaClass.other = { int x -> "added other $x" }
println([single.late(6), single.other(6), single.secret(6)])

class Overloads {
    def both(int x, int y = 2) { "own $x $y" }
}

Overloads.metaClass.twice = { int x, int y = 2 -> "first $x $y" }
Overloads.metaClass.twice = { int x -> "second $x" }
Overloads.metaClass.both = { int x -> "added $x" }
def overloads = new Overloads()
println([overloads.twice(1), overloads.twice(1, 3), overloads.both(1), overloads.both(1, 3)])

trait Named {
    private label(Object x) { "trait $x" }
    def labels() { [label(1), this.label(1), [1].collect { label(it) }] }
}

class Item implements Named { }

Item.metaClass.label = { int x -> "added $x" }
println new Item().labels()
println new Item().label(1)

enum Level {
    LOW

    private rank(int x) { "private rank $x" }
    def ranks() { rank(1) }
}

Level.metaClass.rank = { int x -> "added rank $x" }
println([Level.LOW.ranks(), Level.LOW.rank(1)])

class Formats {
    static secret(Account self, int x) { "category $x" }
}

use(Formats) {
    println([account.secret(7), account.calls()[0]])
}
