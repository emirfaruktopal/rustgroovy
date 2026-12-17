// Variables without a type belong to the script and are visible in methods.
count = 1
def increase() {
    count += 1
    count
}
println increase()
println increase()
println count
def make() { created = 'later' }
make()
println created
