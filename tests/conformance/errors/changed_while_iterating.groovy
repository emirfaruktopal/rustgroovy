def list = [1, 2, 3]
list.each { println it; if (it == 1) list << 4 }
