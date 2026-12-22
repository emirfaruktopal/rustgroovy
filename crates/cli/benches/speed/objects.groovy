class Counter {
    int total
    int add(int n) { total += n; total }
}
def counter = new Counter()
for (int i = 0; i < 600000; i++) counter.add(1)
println counter.total
