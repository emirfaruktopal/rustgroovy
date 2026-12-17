// for-in has a new variable each round; the classic for shares one.
def each = []
for (i in 0..2) each << { i }
println each*.call()

def shared = []
for (int i = 0; i < 3; i++) shared << { i }
println shared*.call()
