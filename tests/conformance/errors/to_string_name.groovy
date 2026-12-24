import groovy.transform.ToString

@ToString(excludes = ['a', 'b'])
class A { int a }
