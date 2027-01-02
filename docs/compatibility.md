# Compatibility

The target is Apache Groovy **6.0.1**. Moving to another release is a separate
change, because even patch releases change behavior.

## Not possible without a JVM

- Java libraries, except for what the next section describes
- `@Grab`, JDBC, Swing
- Gradle, Jenkins, Spock, Grails
- AST transformations written by users
- Java reflection beyond the classes implemented here

Rejected with an error until implemented: threads and `async`/`await`.

## Static code

Apache Groovy compiles code with `@CompileStatic`, and always the code in records,
by the types in the source. rustgroovy runs it like all other code, by the values.
Most code gives the same results. Where it could not, a script with static code is
refused if it has

- two methods or constructors in a class, or two functions, with the same name for
  the same number of arguments but other types, or
- a `?:` with a number and something that static code gives another type, such as
  `b ? x + 1 : 1.5d`.

These differences remain and are not reported:

- Mistakes in types, such as an unknown method, are found when the code runs, if at
  all, and not before the script starts. The same is true for `@TypeChecked`.
- `NaN` equals itself, `a <=> b` of strings is -1 or 1 instead of any number with
  that sign, and `case 1` also matches `1L`.
- `f as double` of a `float` gives `0.1` instead of `0.10000000149011612`.
- Methods of the library are chosen by the values: `list.remove(o)` with an `Object`
  that is a number removes by the index.
- Some mistakes throw another exception or work, such as null for a number, `a[-1]++`
  of an array, and `printf('%s', null)`.

## Java classes with `--classpath`

`rustgroovy --classpath lib.jar script.groovy` needs Java 17
or later and starts a JVM once the script uses a class that does not exist here.
Classes of Java itself work in the same way, with any class path. What works:
imports, `new`, methods and static methods with a variable number of arguments,
nested classes, `==`, `<=>`, `println` and the other operators, properties with
getters and setters, public fields, and constants such as `TimeUnit.DAYS`.

Numbers, strings, booleans, classes and `null` are copied. Of `ArrayList`,
`HashMap`, `LinkedHashMap`, `TreeMap`, `HashSet`, `LinkedHashSet`, parts of the keys of a
`TreeMap`, arrays, `StringBuilder`, `StringBuffer`, `Arrays.asList(...)` and the
unmodifiable versions of `ArrayList`, `HashMap` and `LinkedHashMap`, both sides have a copy, and each
call passes on what changed. All other objects stay in the JVM.

This includes collections of other classes, such as `LinkedList`, `List.of(...)`,
`ConcurrentHashMap` or those of a library. Their own methods run in the JVM. Loops,
`==`, `println`, `x[i]`, `map.key`, `in`, `*.`, `<<` and the methods of Groovy that
only read them work as well, for example `collect`, `find` and `groupBy`.

Java code can call closures, also through interfaces such as `Comparator` or
`IntPredicate`, and those can call Java again.

Refused with an error for now:

- a `GString` that is not converted to a `String`, also in a list or as the result
  of a closure; objects of script classes, ranges, `keySet()` and the like, parts of
  lists, files, and values of `java.time`
- a `TreeMap` with a comparator; a `LinkedHashMap` in the order of access; and a view
  from Java, such as `Collections.unmodifiableList(list)`, of a collection that the
  script uses as well
- for collections that stay in the JVM: methods of Groovy that change them, such as
  `list.sort()`, `unique()` or `removeAll { }`; those whose result Groovy gives a
  special class, such as `linkedList.findAll { }` or `treeSet + x`; changing the
  collection, or an entry of a map, in the closure of a method of Groovy; and
  `map.toString()` where Java and Groovy show different text (`println map` works)
- collections more than 500 levels deep in each other
- calls where Java knows more interfaces of an argument than there are here, for
  example a list for a parameter of the type `Serializable`; in the same way, a script
  method for such a type if another one has as many parameters, or if it takes any number
- objects of other subclasses of `Number`, such as `AtomicInteger`, and of other
  classes that are a `CharSequence`
- passing some exceptions that the script created to Java, for example an
  `ExecutionException`, whose message cannot be set from outside
- going through the exceptions in a `SQLException`
- methods and fields that are not public
- closures that Java calls from another thread, or that and Java code calling each
  other more than 500 times
- Java code that handles an exception of a closure instead of passing it on, if the
  class of that exception does not exist in Java
- closures as objects of abstract classes
- script classes that extend or implement Java types

Differences to Apache Groovy:

- A missing method is reported as not supported instead of throwing
  `MissingMethodException`, because Groovy could have added it. Inside of a closure
  with a delegate, such a method is looked up in the owner.
- Java code that reads `System.in` gets an `IOException`.
- Java code that ends the JVM ends the script with exit code 3.
- A missing property is also reported as not supported.
- Exceptions work in `try`, `catch` and `throw` on both sides. Their stack traces are
  not supported.
- Strings and big numbers are copied, so `is()` does not recognize one that comes
  back from Java.
- `getClass()` in Java code returns another class for a closure.
- What a thread of Java changes in a collection is visible after the next call.
- Objects that refer to each other on both sides stay until the end of the script.

## How it is tested

Each case in `tests/conformance` is a script with the recorded behavior of
Apache Groovy next to it. Compared are:

- standard output, byte for byte
- the exit code
- class and message of an exception that ends the script
- for compile errors, the line but not the wording

| Result | Meaning | Allowed |
|---|---|---|
| pass | Same behavior | yes |
| unsupported | Refused with a clear message; output so far was right | if listed in `tests/conformance/pending.txt` |
| MISMATCH | Anything else, including crashes and hangs | no |

| Command | What it does | Needs Groovy |
|---|---|---|
| `cargo conformance check [FILTER]` | Compares this implementation with the records | no |
| `cargo conformance check --always-collect` | The same, collecting garbage as often as possible | no |
| `cargo conformance record` | Records results again | yes |
| `cargo conformance verify` | Checks the records against Apache Groovy | yes |

`tests/conformance/origin.json` names the versions used for recording. Locale
and time zone are fixed to `en_US` and UTC, because even `toUpperCase()`
depends on them, and messages of the operating system are in English. Each
script starts in an empty working directory. The cases in `jvm` run with
`--classpath .` and need Java 17 or later.

`crates/regex/tests` compares regular expressions with recorded results of
`java.util.regex`. `java.groovy` there records them again.

Besides these cases, `crates/sema/tests/fuzz.rs` feeds damaged scripts to the
parser, which must never panic. `RUSTGROOVY_FUZZ_ROUNDS` and
`RUSTGROOVY_FUZZ_SEED` start a longer or different run.

## Known differences

- The class of an argument that is written as a cast decides which method a call
  means, as in Apache Groovy. Refused are casts to interfaces, `Object` or `Number`
  if there are several methods, and a cast of null for a primitive parameter, as in
  `f((Integer) null)` for `f(int x)`.
- A constructor whose default value uses another parameter with a default value
  (`A(a, b = a + 1, c = b)`) works here as in a method. The compiler of Apache
  Groovy refuses it unless the value is just that parameter and its default is a
  constant.
- A default value of a primitive type that is null, and that another default
  value captures in a closure, gives `NaN` or false instead of
  `NullPointerException`.
- `{ a, b = a -> }`, a default value right before the arrow, is refused, because
  it is read as a lambda.
- Exceptions of a few operators have another class or wording: a number `%`, `**`
  or `*` a list, and `Integer + 1`. `e.class` of a missing method can be
  `MissingMethodExceptionNoStack` in Apache Groovy and is always
  `MissingMethodException` here.
- `**` and `Math.pow` with fractions can differ in the last digit, because Java
  and Rust use different approximations.
- "Possible solutions" in error messages can come in another order if several
  fit equally well. In Apache Groovy that order can also change between JVMs.
- Some programs run here although the compiler of Apache Groovy 6.0.1 fails on
  them with an internal error or writes invalid bytecode, for example
  `(Number) (a ? b : b)` with an `int b`, or `Boolean b = 5`.
- `null.each { }` and `null.eachWithIndex { }` return null. In Apache Groovy
  the result looks like null too, but `getClass()` works on it.
- Values without a hash code of their own, such as classes and closures, have
  another one than in Java, where it changes with every run. So a set of them,
  or `list.sort { it.class }`, can have another order.
- A sort closure with one parameter is called in another order or number of
  times if the list has 32 or more items. The result is the same.
- Java leaves out the message of a `NullPointerException` after it was thrown
  many times. Here the message is always there.
- `$/` strings accept a few odd combinations of `$` and `/` that Apache Groovy
  refuses.
- `File` follows the rules for paths on Linux and macOS, also on Windows. A
  missing file has the message of Linux there too; other errors of the system
  keep its own wording.
- `HashMap` and `HashSet` have the order of Java 27. Other versions of Java can
  choose another number of buckets, and so another order.
- Text always follows the `en_US` locale, whatever the system's is. For example
  `String.format('%.2f', 3.14159)` gives `3.14`, while Apache Groovy on a Turkish
  system gives `3,14`.
- `TimeZone.getDefault()`, and with it the text of a `Date`, follows the variable `TZ` like
  Java does on Linux: `GMT+3` is three hours ahead of UTC, and an unknown name means GMT.
  Values that Java hands to the C library are refused, such as `CET-1CEST` or the path of a
  file. On Windows, `TZ` is ignored.
- A `Date` in `Asia/Gaza` or `Asia/Hebron` after the year 2100 can be an hour off for up to a
  week in spring or autumn, because Java then uses other days for changing the clock.
- `File.deleteDir()` removes a symbolic link inside the directory but not what it
  points to. Apache Groovy also empties a directory behind a link.
- An exception in the first value of a variable with `@Field` is reported itself. Apache
  Groovy reports an `InvocationTargetException` or `ExceptionInInitializerError` that it
  causes.
- If `propertyMissing` throws the `MissingPropertyException` of the property that was read,
  and that has a setter, Apache Groovy says that it is write-only instead.
- The "Possible solutions" of a missing property do not name properties that `metaClass`
  added. Those of Apache Groovy do.
- A method that `metaClass` or a category added is used before the methods of a Java class from
  `--classpath`, and before the static methods of Java if an object calls it, as in
  `3.parseInt('5')`. Apache Groovy calls the one that fits the arguments best.
- A method that a category has for a `Class` is used before one that `metaClass.static` added to
  the class. Apache Groovy calls the added one.
- If a class has a private method and a subclass a public one with the same name, a method closure
  (`this.&f`) that other code calls, an inner class, `++`, `--`, `for` and conditions use the one
  of the subclass for objects of it. Apache Groovy uses the private one. This is also so for a
  private method of a trait if the class that implements it has one with the same name.
- Private methods are also found in a few places where Apache Groovy does not find them, such as
  `super.f(1)`, and `[this]*.f(1)` for an object of a subclass.
- A closure in the code of a class does not find a private method that a subclass has with the same
  name, but the one of the class. Apache Groovy uses the one of the subclass for objects of it.
- The code of a class that implements a trait, and of inner classes, uses a method that `metaClass`
  added to a subclass of the class instead of the declared one. Apache Groovy uses the declared one.
- If a class has a `methodMissing` and a method whose parameters do not fit, the code of its
  superclass calls a fitting one that `metaClass` added. Apache Groovy calls `methodMissing`.
- If an object has a `metaClass` of its own, methods added to its class before replace private static
  ones with the same parameters also in the code of the class. The code of a class that implements a
  trait uses a private method of that instead of an added one. Apache Groovy does neither.
- `map.f(1)` uses a method that `metaClass` added to `Map` or `Object` before a closure in the map.
  Apache Groovy does the same if the script used no map of this class before the addition, and
  calls the closure otherwise. A method added to `Cloneable` is not found for maps.
- `Name.&f` takes the object as its first argument, as in `list.sort(Shape.&area)`. These are
  refused: methods of traits; methods that `metaClass` or a category added, for an object of a
  subclass; `Name.&f(object, 1)` if `Class` has a method `f` with such parameters too, such as
  `isInstance`; and methods of library classes that a subclass could have in another form, such as
  `Number.&plus`, `Collection.&remove` or `Object.&each`. `List.&size`, `Map.Entry.&getValue` and
  `Number.&intValue` work.
- For a method with a variable number of parameters, `object.&f.rcurry(1)`, `ncurry` and `curry`
  with more arguments than parameters are refused.
- The `maximumNumberOfParameters` of a method closure can differ from Apache Groovy for library
  interfaces such as `List.&add`, and after `metaClass` added methods with the name.
- If `metaClass` added methods with the same name to a class and to its superclass or interface,
  those of the superclass are not used for arguments that only they accept.
- After `metaClass.static` added `getX` for a static property `x`, `Name.@x` still reads the
  field. Apache Groovy throws a `MissingFieldException`.
- In a method of an object, `super.f()` and `super.x` find a static method or getter of the
  superclass, and `this.&f` one that a subclass hides. Apache Groovy throws a
  `MissingMethodException` or `MissingPropertyException` for `super`, and `this.&f` means the
  method of the class that contains it.
- `f()` in a method of an object, where `f` is static, uses a closure that `metaClass` added to
  the class. Apache Groovy only uses one that `metaClass.static` added. A category can replace
  `f` here, but not there.
- A static method of a class hides the one of its trait also for calls in the trait.
- In the REPL, `f()` in a class of an earlier input can call the static method `f` of a
  subclass that was entered later.
- A class with a property `boolean x` is accepted if its superclass or interface has a
  `Boolean isX()`. Apache Groovy reports a compile error.
- A constructor may use an earlier parameter in the default value of a later one, as in
  `T(int a = 2, int b = a * 3)`, also as the first values of properties with `@Canonical` or
  `@TupleConstructor`. Apache Groovy reports a compile error.
- `hashCode()` of `@Immutable` objects is calculated each time. Apache Groovy keeps the first
  result, which differs if something in the object changes later.
- `switch (x) { ... }.method()` and `case 1 -> x -> x + 1` are accepted. Apache Groovy
  finds a syntax error there.
- `new P(null)` for a record with one component throws a `NullPointerException` with
  another message.
- `Boolean[] a = [1]` stores `true`. Apache Groovy throws a
  `WrongMethodTypeException` for numbers and characters there, but accepts
  `a[0] = 1`.

### Refused on purpose

Some expressions mean something surprising in Apache Groovy. They are refused
until they behave the same:

- `(x) in (y)`, and `(x & y)` before another value, which Groovy takes for casts
- a cast to `Object`, `Number` or an interface where it decides which method is
  called, as in `1 + (Object) 2`

- a method of objects that replaces an inherited static one, and a private static method that
  hides an inherited one
- changing what a static import brings in with `n++` or `n += 1`. Apache Groovy
  loses the new value or fails to load the class. `n = 1` works.
- for `@Field`: use in blocks, closures, methods and the REPL; assignments to a final
  field, which fail in several ways; numbers as the value of a `boolean` field, for which
  Apache Groovy often throws a `WrongMethodTypeException`; the names `args`, `it`, `owner`,
  `delegate` and those of classes and static imports; and `this`, closures, methods of the
  script and fields that are not static in the first value of a static field
- for `@ToString`: other arguments than `includeNames`, `includes`,
  `excludes`, `includeFields`, `includeSuper`, `includePackage` and `ignoreNulls`, such as
  `includeSuperProperties` and `cache`; its use on records, traits, classes with traits
  and classes in other classes; and a getter that returns `void`, has the name of a static
  field, or exists as both `getX()` and `isX()`
- for `@EqualsAndHashCode`: other arguments than `includes`, `excludes`, `includeFields`,
  `callSuper`, `useCanEqual` and `useGetters`, such as `cache`; its use on enums, records,
  traits, classes with traits and classes in other classes; and `includeFields` with a field
  whose type is the class, for which the compiler of Apache Groovy fails
- for `@TupleConstructor`: other arguments than `includes`, `excludes`, `includeProperties`,
  `includeFields`, `includeSuperProperties`, `callSuper`, `force` and `defaults`, such as
  `pre`, `post` and `includeSuperFields`; its use on records, traits, classes with traits and
  classes in other classes, or together with `@Immutable`; `force` if the class declares a
  constructor of a similar length; and a constructor for only properties of the classes
  above whose first one could hold a map, which ignores its parameters in Apache Groovy
- in records: components with the names of their methods, such as `size`; own
  `getX()` for a component `x`; a constructor for a map; `return` in a constructor
  without parameters; and annotations that generate code
- closures with parameters inside strings, as in `"${out -> out << 1}"`
- parts of ranges such as `'d'..'a'`, where Apache Groovy returns other items
  than one would expect. For `4..1` the same surprising result is returned.
- regular expressions with a repeated part that can be empty, as in `(a*)*`,
  groups repeated with `{0,1}`, repeated groups in a lookbehind, and classes
  like `\p{L}`
- in `groovy.json`: slurper settings such as `setType`, input other than text
  or a `File` (and files of 2,000,000 bytes or more, which Groovy reads with
  another parser), `StreamingJsonBuilder`, and a few malformed numbers, escapes and
  `prettyPrint` inputs whose error messages were not ported
- in `toJson`: objects whose class extends a class of a library or got members through
  `metaClass`, public fields of traits, and objects in which a static member or a getter
  that is not public shares the name of a property, because Groovy's result then follows no
  simple rule; also objects of most library classes, such as `File`
- in `JsonGenerator.Options`: `dateFormat` with another locale than `US` or `ENGLISH`,
  `JsonGenerator.Converter`, method references as converters, and
  converters for `Object`, `Enum` or `Comparable` that would get the chronology or era of a
  date
- changing the lists that a JSON builder makes from several arguments
  (`Arrays$ArrayList`), and keys of a slurped map that are not strings
- in `java.time`: `Year`, `YearMonth`, `OffsetTime`, `Clock`, `ChronoField`, `from`, localized
  styles, `datesUntil`, `is` for equal dates that are different objects, and passing null to
  most methods
- in `ZoneId`: `rules`, `availableZoneIds`, `SHORT_IDS`, `getDisplayName` and the names that
  Groovy adds (`shortName`, `fullName`); in `Instant`: `plusSaturating` and reading years beyond
  999999999; spans between times with a zone at both ends of the range of years; objects with a
  zone or offset in JSON, except `Instant`
- in `java.util.Date`: reading text without a pattern, as in `new Date('1 Jan 2024')`,
  `toLocaleString`, `toOffsetTime`, `%t` in `String.format`, classes that extend it,
  `@Immutable` classes with such a property, years before 1 in `toLocalDate` and
  `date - date`, some hours in October 1582, and passing null to most methods
- in `Calendar`: its text (also in messages and `println calendar`) and hash code, so it cannot
  be in a set or a key of a map; `setLenient(false)`, `getInstance` with another locale than
  `US`, `setWeekDate`, `getWeeksInWeekYear`, `getDisplayNames`, narrow names, `gregorianChange`,
  `GregorianCalendar.from`, and names of fields without `Calendar.` inside `calendar.with { }`,
  unless they are imported; also classes that extend it and `@Immutable` classes with such a
  property
- in the fields of a `Calendar`: setting `ZONE_OFFSET` and `DST_OFFSET`, `roll` for weeks, for
  `DAY_OF_WEEK` at the turn of the year and right after changing the time zone, changing how
  weeks are counted after setting a field, weeks and days of the years 1582 and 1583, fields
  that lead from one side of October 1582 to the other, more than 100,000,000 days, weeks or
  months, years before 1 for `calendar - calendar`, `getActualMaximum` and the classes of
  `java.time`, `getWeekYear` before 1584, and `getLeastMaximum` of weeks that are counted in
  another way
- in `TimeZone`: its text and hash code, long names, `availableIDs`, its setters, `toZoneId()`
  for old names such as `PST`, and `is` for a zone that was read twice from the same place
- in `SimpleDateFormat`: long names of time zones (`zzzz`), locales other than `US` and
  `ENGLISH`, its text, comparing two of them, `DateFormat.getDateInstance()` and similar, and
  `Y`, `w`, `W` and `F` for years before 1583; when reading, the letters `G Y w W F`, `D`
  together with a month or day, `E` and `u` without a day, names of other time zones than UTC,
  GMT and that of the format, and incomplete offsets
- `errorOffset` of a `ParseException`
- with `--classpath`, `Date`, `Calendar`, `TimeZone`, `SimpleDateFormat`, `Instant`, `ZoneId`,
  `ZonedDateTime` and `OffsetDateTime` come from Java, without the methods that Groovy adds,
  cannot be written as JSON, and cannot be used together with `LocalDate`, `Duration` and the
  other classes of `java.time`
- in patterns of `DateTimeFormatter`: the letters
  `G Q q w W e c Y F n N A B g v p`, long names of time zones (`zzzz`), reading names of
  zones (`z`) and of one letter, and the name of a zone for a local time; `RFC_1123_DATE_TIME`
  and the constants for weeks and days of the year; also its `parse`, its text, and comparing
  two of them
- the cause, `errorIndex` and `parsedString` of a `DateTimeParseException`
- a value that has to be converted for a setter that a category or `metaClass`
  adds
- a single list whose items would be the arguments of a method that `metaClass` added to a
  superclass or interface, because Groovy only calls it if it did not use the class before
- a method that `metaClass` added if Groovy or Java has one with the same name whose parameter
  types are not known here, as for static methods, unless the added one names the classes of the
  arguments: after adding `parseInt = { Object x -> }`, `Integer.parseInt('5')`
- a method of a category if Groovy or Java has one with the same name and parameter types for a
  subclass of what the category takes, as `static size(Collection self)` for an `ArrayList`, or
  one whose parameter types are not known here; also one for a `Class` that inherits a static
  method with this name, and methods with the same parameters for two unrelated interfaces
- more than 134,217,728 items or characters that `list * n`, `text * n`, `padLeft`, `padRight`,
  `center` or `new int[n]` would add at once
- computed names in `obj.&"$name"`, `obj.@"$name"` and `super."$name"`, null as a
  name, compound assignment with `?.`, and the values that a failed `assert`
  shows if its condition has a computed name
- properties of `@Immutable` classes of other collection types than `List` and
  `Map`, and other maps than those written as `[a: 1]`
- locales other than `ENGLISH`, `US` and `ROOT`, and `ofPattern` with `ROOT`,
  because Java then writes other names of days and months
- `new BigDecimal(text)` for text that is not a number, and dividing a
  `BigDecimal` by zero with a rounding mode, because Java has many different
  messages for them
- system properties that Java sets, except `java.io.tmpdir`, `user.dir`,
  `os.name` (not on Windows), `file.separator`, `path.separator` and
  `line.separator`
- `subList` of other lists than an `ArrayList`, a sub list or an immutable list,
  and `subList(range)`
- in `BitSet`: shifts, `valueOf`, `stream`, `toLongArray`, `toByteArray`, null
  or missing arguments, and bit sets in `toJson`
- keys of a sorted map (`TreeMap`, `map.sort()`) of different classes, also for
  looking one up, where Java throws a `ClassCastException`; and adding a `GString`
  key to a map with `String` keys. Finding a `String` key by a `GString` works.
- `new TreeSet(...)` and the name `TreeSet`, except with `--classpath`. Parts of the `keySet()`
  of a `TreeMap` are a `TreeSet`, but methods that only sorted sets have, such as `higher` and
  `headSet`, are refused for them.
- reading a property that only has several setters. Apache Groovy throws a
  `GroovyRuntimeException` or a `MissingPropertyException`, depending on how it is read.
- the class and the text of an iterator, as in `list.iterator().class`; messages about its
  missing methods name `java.util.Iterator` instead of its class
- of iterators: `flatten`, `reverse`, `collate`, `chop`, `zip`, `buffered`, `findIndexValues`,
  `iterator[i]`, `toUnique { }`, `remove`, `forEachRemaining`, and going back with `previous`
- of arrays: `equals`, sorting arrays of arrays, `grep` on them, `swap`, `chop`,
  `reverse(true)`, `stream`, `String.join` with an array, and `transpose`,
  `column` and `eachColumn` of nested arrays of numbers
- storing null in an array of a primitive type, or a value that Java cannot
  store there; and nested braces in an array with one dimension
- properties of array types in `@Immutable` classes, and the message of a failed
  `assert` with `new int[]{1}` in its condition

### The REPL

`rustgroovy repl` works like one long script, not like `groovysh`. Methods do
not see variables declared with `def` or a type, a variable can be declared
again, and a new method replaces one with the same parameters.

### Limits of the tests

- Recording runs all scripts in one JVM to save about a second per script.
  Metaclasses, locale and time zone are reset between scripts; system
  properties are not.
- Scripts cannot call `System.exit` or read standard input.
- The working directory of a script has another path in each run, so scripts
  should not print absolute paths.
- Standard error is not compared.
