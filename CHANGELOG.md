# Changes

## 0.1.36 (2027-01-02)

Corrected:

- `Class.&name` is fast again. In `0.1.35`, each call of a method of a script class through it, as in
  `shapes.collect(Shape.&area)`, took about 0.1 milliseconds. It takes about 0.001 now. Calls of
  library methods such as `List.&size` and `String.&length`, which had become slower in `0.1.35`, are
  faster too.
- Such a call no longer runs `toString` of its arguments, as in Apache Groovy. This could print
  additional lines if `toString` prints something.

## 0.1.35 (2027-01-02)

New: `Class.&name` and `Class::name` call methods of objects, with the object as the first argument,
as in `shapes.collect(Shape.&area)` or `names.sort(String.&length)`. Before, methods of script
classes ended in a `MissingMethodException`.

Corrected to match Groovy:

- `Class.&name` of a static method takes its arguments from a single list.
- If a static method called through `Class.&name` misses a method inside, the
  `MissingMethodException` names the static method.
- `maximumNumberOfParameters` of `Integer.&parseInt`, `Math.&max`, `List.&size` and the like, so
  `map.sort(Map.Entry.&getValue)` works.

Now refused: methods that Groovy does not find through the class, such as `Object.&toUpperCase`,
which gave a result before, and library methods that a subclass could have in another form, such as
`Number.&plus`, `Map.&getAt` and `Object.&each`. `docs/compatibility.md` has the details.

## 0.1.34 (2027-01-02)

Corrected:

- `[1, 2, 3] * 715827882` no longer crashes the program with exit code 134 because it asks for 34 GB
  of memory. It ends with "not supported yet: lists this long" and exit code 3.
- `'' * n` is immediate for a large `n`. Before, `'' * 2147483647` took three seconds.

Now refused: more than 134,217,728 items or characters that `list * n`, `text * n`, `padLeft`,
`padRight` or `center` would add at once. This is the limit that `new int[n]` already had. Before,
such text was built if there was enough memory, as Apache Groovy does.

## 0.1.33 (2026-12-31)

New:

- `Date`, `Calendar`, `TimeZone` and `SimpleDateFormat` with the methods that Groovy adds, such as
  `date + 1`, `date.format('yyyy-MM-dd')`, `Date.parse(pattern, text)`, `calendar[Calendar.YEAR]`,
  `copyWith` and `upto`.
- `Instant`, `ZoneId`, `ZoneOffset`, `ZonedDateTime` and `OffsetDateTime`, `now(zone)` for all of
  `java.time`, and the letters `V z O X x Z` in patterns of `DateTimeFormatter`.
- The time zones are part of the program, so results do not depend on the system.
- `Date`, `Calendar` and `Instant` in `JsonOutput.toJson`, and `dateFormat` and `timezone` in
  `JsonGenerator.Options`.

`docs/compatibility.md` lists what is still refused, for example the text of a `Calendar`.

Corrected to match Groovy:

- `now()` reads the variable `TZ` like Java does on Linux and macOS. The result can change without
  an error: `TZ=GMT+3` is now three hours ahead of UTC instead of behind it, and an unknown name
  means GMT instead of the time zone of the system. On Windows, `TZ` is still ignored.
- Static fields can be read through an object, as in `date.MIN` for a `LocalDate`. Before, this
  threw a `MissingPropertyException`.

Now refused: `now()` with a `TZ` that Java hands to the C library, such as `CET-1CEST`. With
`--classpath`, `localDateTime.atZone(zone)` and similar calls that mix the dates of the program with
a time zone from Java; before, they threw a `MissingMethodException`.

## 0.1.32 (2026-12-31)

Corrected to match Groovy:

- Method closures of objects and classes of the script, such as `shop.&price`, know how many
  parameters the method has. `shop.&price.curry(3)(5)` calls `price(3, 5)`; before, `curry`,
  `rcurry` and `ncurry` threw an `IllegalArgumentException`. `maximumNumberOfParameters` is no
  longer `0`.
- A method with two parameters gets the key and the value of map entries, as in
  `[tea: 2].collect(shop.&line)`, and one with a single parameter can be the key for `sort`, `max`
  and `min`. Before, both threw a `MissingMethodException`.
- A curried closure or a method closure in a map only acts as a method if it takes the arguments.
  If it does not, `map.with { f('a') }` calls the method `f` of the script. Before, this threw a
  `MissingMethodException`.
- The message for a call that such a closure in a map or a property does not take names the method
  that was called, and no longer lists values that were not arguments.

The result can change without an error if a class has methods with the same name for one and for
two arguments: `[a: 1].collect(shop.&show)` now calls `show(key, value)`. Before, it called
`show(entry)`.

Now refused: `rcurry`, `ncurry`, and `curry` with more arguments than parameters, for a method with
a variable number of parameters. Before, `this.&f.rcurry(1)(2)` passed the arguments in the wrong
order.

## 0.1.31 (2026-12-30)

Corrected to match Groovy. The result of scripts with traits that have fields, or with several
traits, can change without an error:

- The fields of a trait get their first values after the fields and the initializers of the class.
  With `trait T { static size = 5 }`, `class A implements T { static { size = 9 } }` leaves
  `A.size` at `5`, and the block sees `null` if it reads `size`. Before, the result was `9`. The
  same is true for fields that are not static and `{ }` blocks. A constructor still runs last, so
  set such fields there.
- Static final fields of a trait have their values before the `static { }` blocks of the class,
  but after its static fields. In an enum, they have them before the constants are made.
- With several traits, the fields of the last one get their values first, and those of a trait
  before the ones of the trait that it extends. The final fields of a trait come before its
  others, ordered by name.
- The same order decides which method a class gets. With `trait C extends A`, a class that
  `implements C, A` has the method of `A` if both have one. Before, it had the one of `C`. A trait
  that `extends A implements B` prefers the method of `A`; before, it preferred the one of `B`.

## 0.1.30 (2026-12-30)

Corrected to match Groovy:

- The closures that `withDefault` makes for a map can be called as methods. After
  `def map = [:].withDefault { name -> { x -> "$name $x" } }`, `map.f(1)` gives `f 1` and stores
  the closure under the key `f`. The same is true for `f(1)` in `map.with { }`. Before, both threw
  a `MissingMethodException`.
- A closure in a map only acts as a method if it takes the arguments. If it does not,
  `map.with { f(1) }` calls the method `f` of the script. Before, this threw a
  `MissingMethodException`.
- The message for such a call of `map.f(1)` names `f` and the class of the map, not `doCall` and
  the closure.

If the closure of `withDefault` makes something else than a closure, `map.f(1)` still throws a
`MissingMethodException`, but the map now has the key `f`, as in Groovy.

## 0.1.29 (2026-12-30)

Corrected to match Groovy. The result of scripts that add methods through `metaClass` to a class
that extends another one of the script, or to an object of it, can change:

- The code of the superclass uses the declared methods first. If `Shape` has `name()` and calls it
  in `label()`, then after `Circle.metaClass.name = { -> 'circle' }` the call
  `new Circle().label()` still uses the one of `Shape`. Before, it used the added one. This is so
  for `name()`, `this.name()` and `other.name()`, also if the added method fits the arguments
  better. If no declared one accepts them, the added one is called.
- The same is true for setters: `x = 1` and `this.x = 1` in the code of the superclass call the
  declared `setX`.

As before, `new Circle().name()`, `name()` in a closure and `*.name()` call the added one.

Now refused in the code of the superclass: calling a method that `metaClass` added both to the
subclass and to a class above it, and calling an added or declared one with a cast to `Object`, as
in `f((Object) 1)`. Before, the one added to the subclass ran, but Groovy can call another one.

## 0.1.28 (2026-12-29)

Corrected to match Groovy. The result of scripts that add methods through `metaClass` to classes
with private methods can change:

- A method that `metaClass` adds does not replace a private one of the class with the same
  parameters. If `A` has `private f(int x)`, then after `A.metaClass.f = { int x -> ... }` the
  private one still runs, in the class and outside. Before, the added one ran. This is also so for
  `metaClass.static`, enums, single objects and the private methods of a trait in its own code. An
  added `getP()` is still used for the property `p`.
- `{ 'added' }` accepts no argument or one. If the class has `private f()`, only `f(1)` calls the
  added closure.

Now refused: calling a private method of a superclass if `metaClass` added one to that class that
fits the arguments better. In Groovy the result depends on whether the class was used before.
Before, the private one ran.

Now works: adding closures with the same name of which one has default values, as in
`A.metaClass.f = { int x, int y = 2 -> ... }` and then `A.metaClass.f = { int x -> ... }`. As in
Groovy, `f(1)` calls the second one and `f(1, 2)` the first. The same is true beside a method of the
class with default values. Such calls were refused before.

## 0.1.27 (2026-12-29)

Corrected to match Groovy. The result of scripts with private methods, categories or closures in
maps can change:

- The code of a class uses its own private methods before those of a subclass. If `Base` has
  `private f(int x)` and calls `f(1)`, that method runs even if a subclass has a public
  `f(int x)`. Before, the one of the subclass ran. The same is true for `name` with a private
  `getName()`, and for operators such as `this + 1` and `this[1]`. `f(1)` and `name` in a closure
  still find those of the subclass.
- A method of a category is used before a private one of a class or script with the same
  parameters.
- A closure in a map, as in `[f: { ... }].f(1)`, is only called if no method of a category and none
  that `metaClass` added accepts the arguments.

Now works: calling a static method on the class that declares it (`A.f(1)`) while a category in use
has a method with the same name. It was refused before, and still is for a class that inherits it.

## 0.1.26 (2026-12-29)

Corrected to match Groovy. The result of scripts that use categories can change:

- Methods of the script compete with those of categories, and the one that fits the arguments best
  is called. With `def f(Object x)` in the script and `static f(Object self, String x)` in a
  category, `f('a')` called the one of the script before. If both have the same parameters, the
  one of the script is still called.
- A method of a category is used before a closure in a variable of the script with the same name.
- `print` and `println` find the methods of a category too. In a closure they return `null`, also
  if the method of the category returns something.

Now refused: `f((Object) 'a')` if the script and a category in use both have an `f`. It worked
before, but a cast to `Object`, `Number` or an interface cannot choose between methods yet.

## 0.1.25 (2026-12-28)

Corrected to match Groovy. The result of scripts that use categories can change:

- The methods that a category has for closures are found. With `static twice(Closure self)` in a
  category, `code.twice()` calls it. Before, it threw a `MissingMethodException`, or called a
  method of the script with the same name.
- The code of a closure finds them too, and before the methods of the script, of the class or of
  the delegate: with `static f(Closure self, int x)` in a category, `f(1)` in a closure calls it.
- A method that a category has for any object gets the closure if it is called on one. With
  `static who(Object self)` in a category, `code.who()` got the script before.

## 0.1.24 (2026-12-28)

Corrected to match Groovy. The result of scripts that use categories can change:

- A method of a category is only called if no other method with the same name fits the arguments
  better. With `static take(String self, Object x)` in a category, `'abc'.take(2)` calls the one
  of Groovy. Before, the one of the category was called.
- If several categories in use have methods with the same name, the one that fits the arguments
  best is called. Before, only those of the last category were tried, and others threw a
  `MissingMethodException`.
- The items of a single list are the arguments of a method of a category if nothing takes the
  list: `'x'.f([1, 2])` calls `static f(String self, int a, int b)`. Before, it threw a
  `MissingMethodException`.

New:

- Some calls that ended the script with `not supported yet` work, such as those of a method that a
  category has for `Object` and the class of the object has too.

No longer supported, because the result was or could be wrong:

- Calling a method of a category if Groovy calls its own one, or one of Java, that rustgroovy
  does not have: `'abc'.compareToIgnoreCase('b')` with
  `static compareToIgnoreCase(String self, Object x)` in a category.
- Calling a method of a category if Groovy or Java has one with the same name whose parameter
  types rustgroovy does not know, unless the one of the category names the classes of the
  arguments.

## 0.1.23 (2026-12-28)

Corrected to match Groovy. The result of scripts that add methods through `metaClass` can change:

- A method that `metaClass` added is only called if no other method with the same name fits the
  arguments better. After `A.metaClass.f = { Object x -> }`, `f(1)` calls a declared `f(int)`,
  and after `String.metaClass.take = { Object x -> }`, `'abc'.take(2)` calls the one of Groovy.
  Before, the added method was called.
- The items of a single list are the arguments of an added method if nothing takes the list:
  `f([1, 2])` calls an added `{ int x, int y -> }`. Before, it threw a
  `MissingMethodException`.

New:

- A class can declare `println(Object)`. Before, calling it on an object ended the script with
  `not supported yet`.

No longer supported, because the result could be wrong:

- Calling an added method if Groovy or Java has one with the same name whose parameter types
  rustgroovy does not know, unless the added one names the classes of the arguments. An example
  is `Integer.parseInt('5')` after adding `parseInt = { Object x -> }` to `metaClass.static`.

## 0.1.22 (2026-12-28)

Nothing changes for scripts, the command line or the library. The code inside is simpler, and
comments that only repeated a name are gone.

## 0.1.21 (2026-12-28)

Corrected to match Groovy:

- An object that gets a member through its own `metaClass`, as in `a.metaClass.g = { -> 1 }`,
  finds what `metaClass` added to its class before that. Before, objects that were older than
  the additions to the class threw a `MissingMethodException`.

New:

- The same works for objects that were made after the additions. Before, using such a member
  of the class ended the script with `not supported yet`.

## 0.1.20 (2026-12-27)

Corrected to match Groovy:

- A method `isName` of a category reads the property `name` if it returns a `boolean`: with
  `static boolean isOk(String s) { true }`, `'a'.ok` works inside `use`. Before, it threw a
  `MissingPropertyException`.
- A getter of a category that takes a `String` also reads a property of a `GString`, as in
  `"a$x".kind`.
- If categories have both `isName` and `getName`, the same one as in Groovy reads the property.
  Before, it was always `getName`, so the result of such scripts can change.

## 0.1.19 (2026-12-27)

Corrected to match Groovy:

- A `GString` finds the methods that `metaClass` or a category adds to `String`: after
  `String.metaClass.shout = { -> delegate.toUpperCase() }`, `"a$x".shout()` works. Before, it
  threw a `MissingMethodException`.

## 0.1.18 (2026-12-27)

Faster:

- Scripts that change a `metaClass` run as fast as in 0.1.16 again. In 0.1.17, each method call
  and each use of a property took longer after such a change: about 20% in a loop of method
  calls.

## 0.1.17 (2026-12-27)

Corrected to match Groovy:

- Objects find the methods that `metaClass.static` adds to their class, or to a class or
  interface above it. After `Name.metaClass.static.f = { -> 1 }`, `new Name().f()` works like
  `Name.f()`. Before, it threw a `MissingMethodException`.
- Objects of a subclass can use accessors that `metaClass.static` adds to the superclass as
  properties, for example `new Below().foo` after `Above.metaClass.static.getFoo` was set.
- Setting a property that only has a setter from `metaClass.static` says that the property is
  write-only, as Groovy does.

## 0.1.16 (2026-12-26)

New:

- Classes have the properties `canonicalName`, `typeName`, `packageName`, `enum`, `interface`
  and `primitive`, and the getters of these, such as `isEnum()`. Classes of the script also
  have `superclass` and `interfaces`.

Corrected to match Groovy:

- A property of `java.lang.Class` that is not supported, such as `Name.package`, is refused for
  classes of the script. Before, it threw a `MissingPropertyException`.
- The class of an enum constant with a body has its number as `simpleName`, for example `1`.
  Before, it was empty.

## 0.1.15 (2026-12-26)

Corrected to match Groovy:

- The static initializers of a class run only when one of its static fields or methods is used
  or an object is made. Before, `Name.simpleName`, a property or method that does not exist,
  and `use(Name)` ran them too.
- Using a static member of a superclass through a subclass, for example `Below.f()`, runs only
  the static initializers of the superclass. Before, it also ran those of the subclass.

## 0.1.14 (2026-12-26)

Corrected to match Groovy:

- The constants of an enum see what `Name.metaClass` adds, for example `Name.ONE.f()` after
  `Name.metaClass.f = { ... }`, unless the enum was used before. The same holds for other
  objects that static initializers make, such as `static instance = new Name()`. Before, the
  method or property was not found.

## 0.1.13 (2026-12-26)

Corrected to match Groovy:

- After `Name.metaClass.getAbc = { ... }`, `object.Abc` finds the property, as `object.abc`
  does. The same holds for `isAbc` and for a value `abc`.
- Setting a property for which `metaClass` or `metaClass.static` added only a getter throws a
  `ReadOnlyPropertyException`, also for values such as strings and maps. Before, it threw a
  `MissingPropertyException`, called `propertyMissing`, or put a key into the map.
- `object.Abc = value` no longer calls a `setAbc` that `metaClass` added.
- If a property cannot be set, an assignment in a closure, such as `object.with { x = 1 }`,
  tries the next object, for example the script. Before, it threw the exception at once.
- If `metaClass` added `getAbc` to a superclass and the class has or inherits a `getAbc` of its
  own, reading `object.Abc` is reported as not supported, as for `object.abc`.

## 0.1.12 (2026-12-25)

Corrected to match Groovy:

- Objects of script classes, enums, the script itself, `GString` and `JsonBuilder` are a
  `GroovyObject`. Before, `instanceof GroovyObject` was false for them, and variables and
  parameters of this type did not accept them. Records are not a `GroovyObject`.
- Calls of a method with several versions reach the same one as in Groovy in more cases. An
  interface that a superclass names is further away than one that the class itself names, an
  enum is closer to its own interfaces than to `Comparable`, and `f(GroovyObject)` is closer to
  the script than `f(Script)`. Scripts with such methods may now call another one than before.
- With `--classpath`, values can be checked against types that only Java has, such as
  `treeMap instanceof SortedMap` or `list instanceof RandomAccess`. The same holds for `in`,
  `switch`, `isInstance`, `grep`, casts, and the types of variables, parameters and array items.
  Before, the checks were false. If a script has several methods with as many parameters and
  one of them takes such a type, the call is reported as not supported.

## 0.1.11 (2026-12-25)

Corrected to match Groovy:

- `take`, `drop`, `takeWhile`, `dropWhile`, `dropRight`, `init`, `tail`, `withIndex`, `indexed`,
  `toUnique`, `unique`, `sort` and `toSorted` of an iterator return an iterator, which asks the
  first one for an item only when Groovy does. Before, they returned a list. Use `toList()` to
  print the result.
- `any`, `every`, `each`, `eachWithIndex`, `inject`, `grep`, `split`, `findResult` and
  `findIndexOf` work for iterators. Before, they were reported as missing.
- Parts of the `keySet()` of a `TreeMap`, such as `keys.findAll { }` or `keys - x`, are a
  `TreeSet`, so they stay sorted when something is added. `keys + x` works. `toSorted()` of
  sorted keys returns a set.
- `keySet()`, `values()`, `entrySet()` and the entries of a `HashMap` or `TreeMap` have the
  classes that they have in Java, for example in messages about missing methods.

## 0.1.10 (2026-12-25)

Corrected to match Groovy:

- A static method may hide an inherited method that returns something else, is final or
  belongs to objects, for example `static int getX()` over `static String getX()`. Before, this
  was refused. `@Override` is accepted on it.
- If a subclass has a static method `f()` too, `f()` in a method of the superclass calls the
  one of the superclass, also for objects of the subclass. Before, it called the other one.
  `this.f()` and calls in closures still depend on the object.

## 0.1.9 (2026-12-25)

Corrected to match Groovy:

- After `Name.metaClass.static.setX = { ... }`, `Name.x = value` calls the closure and converts
  the value to its parameter. Before, the value was set in the static field `x` without calling
  it, or the property was not found. For a subclass of `Name`, this is reported as not
  supported, because Groovy's result depends on whether the subclass was used before.

## 0.1.8 (2026-12-25)

Corrected to match Groovy:

- After `Name.metaClass.static.getX = { ... }` or `isX`, `Name.x` calls the closure. For a
  subclass of `Name`, this is reported as not supported, because Groovy's result depends on
  whether the subclass was used before.
- In the code of a class `Name`, `Name.x` reads and sets its static field `x` directly, also
  if the class has a `static getX()` or `setX()`. Closures still use the methods.
- Adding something to the `metaClass` of a class runs its static initializers.

## 0.1.7 (2026-12-25)

Corrected to match Groovy:

- After `metaClass.isX = { ... }`, `object.x` calls the closure, as for `getX`.
- If `metaClass` adds more than one of `getX`, `isX` and a value for `x`, `object.x` uses the
  one that was added last. Closures with required or variable parameters no longer count.

## 0.1.6 (2026-12-25)

Corrected to match Groovy:

- A property `boolean x` gets `getX()` and `isX()` also if the class declares `isX()` with
  another return type, for example `Boolean`. `toJson` left out such a property.
  `isX()` now returns the property, and only `super.isX()` calls the declared method.
- `object.x` calls a method `boolean isX()` even if there is a `getX()`, for example that of
  a property `Boolean x`.

## 0.1.5 (2026-12-24)

New:

- The crate `rustgroovy` is also a library. `rustgroovy::run` and `Script` run or check
  scripts from a Rust program.

Scripts and the command line work as in 0.1.4.

## 0.1.4 (2026-12-24)

New:

- `@EqualsAndHashCode` with `includes`, `excludes`, `includeFields`, `callSuper`,
  `useCanEqual` and `useGetters`.
- `@TupleConstructor` with `includes`, `excludes`, `includeProperties`, `includeFields`,
  `includeSuperProperties`, `callSuper`, `force` and `defaults`, also on enums.
- `JsonOutput.toJson` and `JsonBuilder` write objects of script classes, records and the
  classes of `java.time` with their properties.
- `JsonGenerator` with `excludeNulls`, `disableUnicodeEscaping`, `excludeFieldsByName`,
  `excludeFieldsByType` and `addConverter`, also for `JsonBuilder`.

Corrected to match Groovy:

- `==` of `@Canonical` objects that contain themselves in a property of their own class no
  longer throws a `StackOverflowError`.
- `hashCode()` of `@Canonical` objects counts the items of arrays. Before, equal objects with
  arrays had different values.
- `new T(map: [a: 1])` for a `@Canonical` class whose only property is a `Map` sets the
  property to the whole map `[map: [a: 1]]`, as in Groovy, and `new T([a: 1])` works.
- `object.@name` of a missing field throws a `MissingFieldException`. Before, it threw a
  `MissingPropertyException`, which a script could catch as such.
- The message of a failed cast of a string such as `"a$b"` names its class `GStringImpl`,
  except for casts to numbers and characters, and closures in the string run only once.

## 0.1.3 (2026-12-24)

New:

- `@ToString` with `includeNames`, `includes`, `excludes`, `includeFields`, `includeSuper`,
  `includePackage` and `ignoreNulls`, also together with `@Canonical` or `@Immutable`.
- `@Field`, for variables of the script that its methods can use.
- `LocalDate.now()`, `LocalTime.now()` and `LocalDateTime.now()`, in the time zone of the
  system.
- `?=`, as in `name ?= 'default'`.
- `inspect()`, which shows strings in quotes.

Corrected to match Groovy:

- The text of `@Canonical` and `@Immutable` objects also shows properties that only have a
  getter, shows `(this)` for the object itself if the type of the property says so, and
  leaves out names with `$`. Before, the first were missing, and an object that contains
  itself threw a `StackOverflowError`.
- A property whose name starts with a capital letter, as in `file.Directory`, is found when
  it is read. Setting one, as in `point.X = 1`, throws a `MissingPropertyException`.
  Before, it set `x`.
- `getProperty('name')` on objects that do not have this method in Groovy, such as numbers
  and strings, throws a `MissingMethodException`. Before, it returned the property.
- Reading a property that only has a setter says `Cannot get write-only property`, also for
  files. If the class is an inner one, the property of the object around it is no longer
  returned to code outside of the class. A property with several setters and nothing to read
  is refused as not supported.
- Records have no `getProperty` and `setProperty`, as in Groovy. Before, the first returned
  the component.

## 0.1.2 (2026-12-24)

- Reading dates and times with a pattern works in cases that were refused before: a text
  with only AM or PM (06:00 or 18:00), different hours in one text, which give the message
  of Groovy, and wrong seconds after an hour without minutes, which Groovy ignores.
- `LocalTime.parse` of a text with only seconds is refused as not supported. Before, it
  threw the right exception with a wrong message.
- Parts of the code for dates, times and `BitSet` are written anew, because they followed
  the source code of OpenJDK closely.
- The source code is now under the MIT License or the Apache License 2.0, except for the
  files that `NOTICE` names, and the documentation under CC-BY-4.0. The program as a
  whole stays under the Apache License 2.0.

## 0.1.1 (2026-12-23)

More of the syntax of Groovy:

- Static imports: `import static java.lang.Math.max`, also with `*` and `as`.
- `switch` as a value, with `->` or `yield`, and arrows and lists of values in
  `switch` statements.
- Records.
- `@CompileStatic`, `@TypeChecked`, `@CompileDynamic`, `@Deprecated`,
  `@SuppressWarnings`, `@FunctionalInterface` and `@SafeVarargs`.
  [docs/compatibility.md](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/compatibility.md)
  says where static code can still behave differently.
- `new AssertionError('text')`.

## 0.1.0 (2026-12-23)

The first version. It runs a subset of Groovy without a JVM and is checked
against Apache Groovy 6.0.1. What it does not support ends with a "not supported
yet" message and exit code 3.

- **Language:** numbers, strings, lists, maps, ranges, arrays, closures, regular
  expressions, functions, classes, interfaces, traits, enums, exceptions and power
  assertions.
- **Dynamic features:** `methodMissing` and the other hooks of objects,
  `metaClass`, categories, `@Canonical` and `@Immutable`.
- **Libraries:** the common methods that Groovy adds to Java classes, `File`,
  `groovy.json`, most of `java.time` without time zones, `printf` and
  `String.format`.
- **Java:** classes and libraries with `--classpath`, if Java 17 or later is
  installed.
- **Command line:** scripts, `-e`, `check` and `repl`.

Not supported are, among others, static imports, `@Grab`, threads, script classes
that extend Java classes, and most of the Java library without `--classpath`.
[docs/compatibility.md](https://github.com/emirfaruktopal/rustgroovy/blob/main/docs/compatibility.md)
lists the known differences.

It is developed and tested on Linux and Windows. It has not been tested on macOS
lately.
