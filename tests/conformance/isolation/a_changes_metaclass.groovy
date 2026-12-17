// Runs before b_metaclass_is_clean, which must not see this method.
Integer.metaClass.leaked = { -> 'changed' }
println 1.leaked()
