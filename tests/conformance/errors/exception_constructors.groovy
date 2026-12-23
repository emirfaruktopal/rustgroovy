println new IndexOutOfBoundsException(3)
println new ArrayIndexOutOfBoundsException(4).message
println new StringIndexOutOfBoundsException(-5).message
println new IndexOutOfBoundsException('text')
println new ArithmeticException(null)
println new Exception("a${1}", null)
println new Exception(null, new Error('cause')).cause
