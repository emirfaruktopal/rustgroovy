long sum = 0
for (int i = 0; i < 3000000; i++) {
    if (i % 3 == 0) sum += i * 2
}
println sum
