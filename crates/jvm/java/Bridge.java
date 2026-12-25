import java.io.*;
import java.lang.ref.*;
import java.lang.reflect.*;
import java.math.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.Callable;
import java.util.concurrent.locks.LockSupport;

/**
 * Answers the requests that rustgroovy sends through standard input. Its objects
 * are the stream behind System.out and the closures of the script, because
 * rustgroovy only takes a single class.
 */
public final class Bridge extends OutputStream implements InvocationHandler {
    private static final int INTERFACE = 2, ABSTRACT = 1;
    private static final int STATIC = 1, HIDDEN = 2;

    private static final DataInputStream in =
        new DataInputStream(new BufferedInputStream(new FileInputStream(FileDescriptor.in)));
    private static final OutputStream pipe =
        new BufferedOutputStream(new FileOutputStream(FileDescriptor.out));
    private static final ByteArrayOutputStream answer = new ByteArrayOutputStream();
    private static final DataOutputStream out = new DataOutputStream(answer);

    private static final List<Class<?>> classes = new ArrayList<>();
    private static final Map<Class<?>, Integer> classNumbers = new HashMap<>();
    /** Methods, constructors and fields. */
    private static final List<Member> members = new ArrayList<>();
    private static final Map<Integer, Object> objects = new HashMap<>();
    private static final Map<Object, Integer> objectNumbers = new IdentityHashMap<>();
    private static int nextNumber = 0;

    /**
     * The numbers of the collections, arrays and string builders. Both sides
     * have a copy of these and tell each other what changed.
     */
    private static final List<Integer> shared = new ArrayList<>();
    /** What the other side knows as their contents, and the changes until then. */
    private static final Map<Integer, Object> contents = new HashMap<>();
    private static final Map<Integer, Integer> counts = new HashMap<>();
    /** The collections behind views, which must not be shared as well. */
    private static final Map<Object, Object> hidden = new IdentityHashMap<>();
    private static final Map<String, Field> fields = new HashMap<>();
    /** What an answer adds, which is undone if it cannot be sent. */
    private static final List<Integer> fresh = new ArrayList<>();
    private static final Map<Integer, Object> freshContents = new HashMap<>();
    private static final Map<Integer, Integer> freshCounts = new HashMap<>();
    private static final List<Runnable> undo = new ArrayList<>();
    private static String refusal;

    /** The exceptions that rustgroovy knows. Both sides have a copy of these too. */
    private static Set<String> exceptions;
    /** Why the other side has an exception that is different here. */
    private static String broken;

    private static final Thread main = Thread.currentThread();
    /** The objects for closures, as long as something uses them. */
    private static final Map<Integer, Reference<?>> closures = new HashMap<>();
    private static final Map<Reference<?>, Integer> closureNumbers = new IdentityHashMap<>();
    private static final ReferenceQueue<Object> dropped = new ReferenceQueue<>();
    /** Whether this uses the pipe or an answer, so that no closure can run. */
    private static boolean isBusy = true;
    /**
     * What a closure threw, if Java code must not handle it because it is
     * different here, and its number on the other side or -1.
     */
    private static Throwable passing;
    private static int own;
    /** Whether an UndeclaredThrowableException around it does not exist in Groovy. */
    private static boolean isWrapped;

    /** The number and hash code of a closure, and whether it has no interface of its own. */
    private final int number, hash;
    private final boolean isPlain;

    private Bridge(int number, int hash, boolean isPlain) {
        this.number = number;
        this.hash = hash;
        this.isPlain = isPlain;
    }

    /** What Groovy treats in a special way and rustgroovy does not know. */
    private static final List<Class<?>> special = List.of(CharSequence.class, Number.class);
    private static final Set<String> known = Set.of("java.io.File", "java.io.BufferedWriter",
        "java.math.RoundingMode", "java.time.DayOfWeek", "java.time.Duration", "java.time.LocalDate",
        "java.time.LocalDateTime", "java.time.LocalTime", "java.time.Month", "java.time.Period",
        "java.time.format.DateTimeFormatter", "java.time.temporal.ChronoUnit", "java.util.BitSet",
        "java.util.Locale", "java.util.regex.Matcher", "java.util.regex.Pattern",
        "java.util.ArrayList$SubList", "java.util.HashMap", "java.util.HashSet",
        "java.util.LinkedHashMap", "java.util.LinkedHashMap$Entry",
        "java.util.LinkedHashMap$LinkedEntrySet", "java.util.LinkedHashMap$LinkedKeySet",
        "java.util.LinkedHashMap$LinkedValues", "java.util.TreeMap",
        "java.util.Collections$UnmodifiableMap");

    public static void main(String[] args) throws IOException {
        exceptions = Set.of(args);
        InputStream closed = InputStream.nullInputStream();
        closed.close();
        System.setIn(closed);
        System.setOut(new PrintStream(new Bridge(-1, 0, false), true, StandardCharsets.UTF_8));
        out.writeByte('R');
        send();
        serve();
    }

    /** Answers requests until one ends the call of a closure, and returns its kind. */
    private static int serve() throws IOException {
        while (true) {
            int request = in.read();
            if (request < 0 || request == 'V' || request == 'X' || request == 'Y') return request;
            if (request == 'S') {
                takeChanges();
                continue;
            }
            try {
                answer(request);
                if (request == 'I') putChanges();
            } catch (Throwable thrown) {
                refuseAnswer(thrown);
            }
            finishAnswer();
        }
    }

    private static void refuseAnswer(Throwable thrown) throws IOException {
        answer.reset();
        out.writeByte('U');
        putText(refusal != null ? refusal : describe(thrown));
        for (Integer number : fresh) release(number);
        for (Runnable each : undo) each.run();
        freshContents.clear();
        refusal = null;
    }

    private static void finishAnswer() throws IOException {
        contents.putAll(freshContents);
        counts.putAll(freshCounts);
        fresh.clear();
        undo.clear();
        freshContents.clear();
        freshCounts.clear();
        System.out.flush();
        send();
    }

    /** Runs a closure of the script, which is the object of an interface here. */
    @Override
    public Object invoke(Object proxy, Method method, Object[] arguments) throws Throwable {
        if (method.isDefault()) return InvocationHandler.invokeDefault(proxy, method, arguments);
        String name = method.getName();
        if (method.getDeclaringClass() == Object.class) {
            if (name.equals("hashCode")) return hash;
            if (name.equals("equals") && (arguments[0] == proxy || closure(arguments[0]) == null)) {
                return arguments[0] == proxy;
            }
        }
        if (Thread.currentThread() != main) {
            byte[] reason = "closures that Java calls from another thread".getBytes(StandardCharsets.UTF_8);
            frame('X', reason, 0, reason.length);
            while (true) LockSupport.park();
        }
        if (isBusy) {
            broken = "closures that Java calls while it passes on a collection";
            throw refuse(broken);
        }
        Throwable outer = passing;
        isBusy = true;
        try {
            out.writeByte('B');
            out.writeInt(number);
            putText(name);
            Class<?> returned = method.getReturnType();
            out.writeInt(returned == void.class ? -2 : isPlain ? -1 : number(returned));
            out.writeInt(arguments == null ? 0 : arguments.length);
            if (arguments != null) for (Object argument : arguments) putValue(argument);
            putChanges();
        } catch (Throwable thrown) {
            refuseAnswer(thrown);
        }
        finishAnswer();
        int kind = serve();
        if (kind < 0) Runtime.getRuntime().halt(0);
        Throwable thrown = null;
        Object result = null;
        passing = null;
        if (kind == 'Y') {
            own = in.readInt();
            thrown = passing = exception(classes.get(in.readInt()), "");
        } else {
            result = value();
        }
        if (kind == 'X') {
            thrown = (Throwable) result;
            // Java only lets a proxy throw what its method declares, but not a closure.
            if (isPlain && !(thrown instanceof RuntimeException) && !(thrown instanceof Error)) {
                own = -1;
                passing = thrown;
            }
        }
        isBusy = false;
        if (thrown != null) {
            isWrapped = isPlain;
            throw thrown;
        }
        passing = outer;
        return result;
    }

    private static Bridge closure(Object value) {
        if (value == null || !Proxy.isProxyClass(value.getClass())) return null;
        return Proxy.getInvocationHandler(value) instanceof Bridge closure ? closure : null;
    }

    private static Object closure(int number, int type, int hash) {
        Reference<?> known = closures.get(number);
        Object proxy = known == null ? null : known.get();
        if (proxy != null) return proxy;
        Class<?>[] interfaces = {Runnable.class, Callable.class, Cloneable.class, Serializable.class};
        if (type >= 0) interfaces = new Class<?>[] {classes.get(type)};
        try {
            ClassLoader loader = interfaces[0].getClassLoader();
            proxy = Proxy.newProxyInstance(loader, interfaces, new Bridge(number, hash, type < 0));
        } catch (IllegalArgumentException e) {
            broken = "passing a closure to Java as " + interfaces[0].getName();
            return null;
        }
        Reference<?> reference = new WeakReference<>(proxy, dropped);
        closures.put(number, reference);
        closureNumbers.put(reference, number);
        return proxy;
    }

    /** Tells which closures the Java code does not use anymore. */
    private static void putDropped() throws IOException {
        List<Integer> numbers = new ArrayList<>();
        for (Reference<?> at = dropped.poll(); at != null; at = dropped.poll()) {
            Integer number = closureNumbers.remove(at);
            if (closures.remove(number, at)) numbers.add(number);
        }
        out.writeInt(numbers.size());
        for (int number : numbers) out.writeInt(number);
    }

    /** How many parameters the only abstract method has, found like Groovy does, or -1. */
    private static int functional(Class<?> type) {
        Method found = null;
        for (Method method : type.getMethods()) {
            if (!Modifier.isAbstract(method.getModifiers())) continue;
            try {
                Object.class.getMethod(method.getName(), method.getParameterTypes());
            } catch (NoSuchMethodException e) {
                if (found != null) return -1;
                found = method;
            }
        }
        return found == null ? -1 : found.getParameterCount();
    }

    private static RuntimeException refuse(String what) {
        refusal = what;
        return new UnsupportedOperationException(what);
    }

    private static void answer(int request) throws Throwable {
        switch (request) {
            case 'C' -> {
                Class<?> found = find(text());
                out.writeByte('C');
                out.writeInt(found == null ? -1 : number(found));
            }
            case 'D' -> describeClass(classes.get(in.readInt()));
            case 'M' -> {
                Class<?> type = classes.get(in.readInt());
                listExecutables(type, text());
            }
            case 'I' -> {
                Member member = members.get(in.readInt());
                Object receiver = value();
                Object[] arguments = new Object[in.readInt()];
                for (int i = 0; i < arguments.length; i++) arguments[i] = value();
                if (broken != null) throw refuse(broken);
                Object result;
                Throwable thrown = null;
                passing = null;
                isBusy = false;
                try {
                    if (member instanceof Method method) {
                        result = method.invoke(receiver, arguments);
                    } else if (member instanceof Constructor<?> constructor) {
                        result = constructor.newInstance(arguments);
                    } else if (arguments.length == 0) {
                        result = ((Field) member).get(receiver);
                    } else {
                        ((Field) member).set(receiver, arguments[0]);
                        result = null;
                    }
                } catch (InvocationTargetException e) {
                    result = thrown = e.getCause();
                } catch (LinkageError e) {
                    result = thrown = e;
                } finally {
                    isBusy = true;
                }
                boolean isOwn = passing != null;
                if (isOwn) {
                    if (isWrapped && thrown instanceof UndeclaredThrowableException) thrown = thrown.getCause();
                    if (thrown != passing) throw refuse("Java code that handles this exception of a closure");
                    result = thrown;
                    isOwn = own >= 0;
                }
                if (broken != null) throw refuse(broken);
                out.writeByte('V');
                out.writeByte(isOwn ? 2 : thrown != null ? 1 : 0);
                if (isOwn) out.writeInt(own);
                else putValue(result);
            }
            case 'A' -> {
                Class<?> above = classes.get(in.readInt());
                boolean isAbove = above.isAssignableFrom(classes.get(in.readInt()));
                out.writeByte('A');
                out.writeBoolean(isAbove);
            }
            case 'Q' -> {
                Class<?> type = classes.get(in.readInt());
                describeProperty(type, text(), in.readBoolean());
            }
            default -> throw new IllegalStateException("unknown request " + request);
        }
    }

    private static String describe(Throwable thrown) {
        try {
            return thrown.toString();
        } catch (Throwable e) {
            return thrown.getClass().getName();
        }
    }

    private static void send() throws IOException {
        synchronized (pipe) {
            DataOutputStream frame = new DataOutputStream(pipe);
            frame.writeByte('A');
            frame.writeInt(answer.size());
            answer.writeTo(frame);
            frame.flush();
        }
        answer.reset();
    }

    /** Finds a class by its name in Java or in source code, or returns null. */
    private static Class<?> find(String name) {
        while (true) {
            try {
                return Class.forName(name, false, Bridge.class.getClassLoader());
            } catch (ClassNotFoundException | LinkageError e) {
                int dot = name.lastIndexOf('.');
                if (dot < 0) return null;
                name = name.substring(0, dot) + '$' + name.substring(dot + 1);
            }
        }
    }

    private static int number(Class<?> type) {
        Integer known = classNumbers.putIfAbsent(type, classes.size());
        if (known != null) return known;
        classes.add(type);
        return classes.size() - 1;
    }

    private static void describeClass(Class<?> type) throws IOException {
        Class<?> above = type.getSuperclass(), element = type.getComponentType();
        // Not all of them are known there for the classes above that are.
        Set<Class<?>> interfaces = new LinkedHashSet<>();
        for (Class<?> at = type; at != null; at = at.getSuperclass()) {
            interfaces.addAll(List.of(at.getInterfaces()));
        }
        out.writeByte('D');
        putText(type.getName());
        putText(type.getSimpleName());
        out.writeByte(type.isInterface() ? INTERFACE
            : Modifier.isAbstract(type.getModifiers()) && element == null ? ABSTRACT : 0);
        out.writeInt(above == null ? -1 : number(above));
        out.writeInt(element == null ? -1 : number(element));
        out.writeInt(functional(type));
        out.writeInt(interfaces.size());
        for (Class<?> each : interfaces) out.writeInt(number(each));
    }

    /** Lists the methods with a name, or the constructors for an empty name. */
    private static void listExecutables(Class<?> type, String name) throws IOException {
        Map<List<Class<?>>, Executable> found = new LinkedHashMap<>();
        if (name.isEmpty()) {
            for (Constructor<?> each : type.getDeclaredConstructors()) add(found, each);
        } else {
            for (Method each : type.getMethods()) if (each.getName().equals(name)) add(found, each);
            if (type.isInterface()) {
                for (Method each : Object.class.getMethods()) if (each.getName().equals(name)) add(found, each);
            }
            for (Class<?> at = type; at != null; at = at.getSuperclass()) {
                for (Method each : at.getDeclaredMethods()) {
                    boolean isPublic = Modifier.isPublic(each.getModifiers());
                    if (!isPublic && each.getName().equals(name)) add(found, each);
                }
            }
        }
        out.writeByte('M');
        out.writeInt(found.size());
        for (Executable each : found.values()) {
            Executable callable = callable(each);
            // An interface of the class can have a method that a hidden class above it declares.
            for (Class<?> at = type; callable == null && at != null; at = at.getSuperclass()) {
                int flags = each.getModifiers();
                if (each instanceof Method method && Modifier.isPublic(flags) && !Modifier.isStatic(flags)) {
                    callable = inherited(at, method);
                }
            }
            putMember(each, callable, each.getParameterTypes());
        }
    }

    private static void putMember(Member member, Member callable, Class<?>... parameters) throws IOException {
        out.writeInt(members.size());
        members.add(callable == null ? member : callable);
        out.writeByte((Modifier.isStatic(member.getModifiers()) ? STATIC : 0)
            | (callable == null ? HIDDEN : 0));
        out.writeInt(parameters.length);
        for (Class<?> parameter : parameters) out.writeInt(number(parameter));
    }

    /** Tells the getter of a property, its field, and the name of its setters. */
    private static void describeProperty(Class<?> type, String name, boolean isStatic) throws IOException {
        Set<Method> methods = new LinkedHashSet<>(List.of(type.getMethods()));
        for (Class<?> at = type; at != null; at = at.getSuperclass()) {
            if (isOpen(at)) methods.addAll(List.of(at.getDeclaredMethods()));
        }
        Method getter = null;
        String setter = "";
        for (Method each : methods) {
            if (isStatic && !Modifier.isStatic(each.getModifiers()) || each.isBridge()) continue;
            String method = each.getName();
            boolean isFlag = method.startsWith("is") && each.getReturnType() == boolean.class;
            if (each.getParameterCount() == 0 && each.getReturnType() != void.class
                && (isFlag && name.equals(property(method, 2))
                    || method.startsWith("get") && name.equals(property(method, 3)))) {
                // Groovy prefers isX(), and what is public or further below comes first.
                boolean isBetter = getter == null || isFlag && !getter.getName().startsWith("is");
                if (isBetter) getter = each;
            }
            if (each.getParameterCount() == 1 && method.startsWith("set") && name.equals(property(method, 3))) {
                setter = method;
            }
        }
        Field field = field(type, name);
        if (field != null && isStatic && !Modifier.isStatic(field.getModifiers())) field = null;
        out.writeByte('Q');
        out.writeBoolean(getter != null);
        if (getter != null) putMember(getter, callable(getter));
        out.writeBoolean(field != null);
        if (field != null) {
            Class<?> owner = field.getDeclaringClass();
            boolean isPublic = Modifier.isPublic(field.getModifiers());
            boolean canRead = isPublic && (isExported(owner) || isOpen(owner) && field.trySetAccessible());
            putMember(field, canRead ? field : null, field.getType());
            out.writeBoolean(Modifier.isFinal(field.getModifiers()));
        }
        putText(setter);
    }

    /** The property for the rest of a method's name, or null. */
    private static String property(String method, int start) {
        String name = method.substring(start);
        if (name.isEmpty()) return null;
        boolean isKept = name.length() > 1 && Character.isUpperCase(name.charAt(1))
            || Character.isLowerCase(name.charAt(0));
        return isKept ? name : Character.toLowerCase(name.charAt(0)) + name.substring(1);
    }

    private static Field field(Class<?> type, String name) {
        for (Class<?> at = type; at != null; at = at.getSuperclass()) {
            try {
                Field found = at.getDeclaredField(name);
                if (Modifier.isPublic(found.getModifiers()) || isOpen(at)) return found;
            } catch (NoSuchFieldException e) {
                // It can be further above.
            }
        }
        try {
            return type.getField(name);
        } catch (NoSuchFieldException e) {
            return null;
        }
    }

    /** Keeps one method for each list of parameters, the one with the closest result. */
    private static void add(Map<List<Class<?>>, Executable> found, Executable each) {
        boolean isPublic = Modifier.isPublic(each.getModifiers());
        // Groovy does not see these either.
        if (!isPublic && !isOpen(each.getDeclaringClass())) return;
        List<Class<?>> parameters = List.of(each.getParameterTypes());
        Executable old = found.get(parameters);
        boolean isBetter = old == null
            || isPublic && each instanceof Method a && old instanceof Method b
                && a.getReturnType() != b.getReturnType()
                && b.getReturnType().isAssignableFrom(a.getReturnType());
        if (isBetter) found.put(parameters, each);
    }

    private static boolean isExported(Class<?> type) {
        return Modifier.isPublic(type.getModifiers())
            && type.getModule().isExported(type.getPackageName(), Bridge.class.getModule());
    }

    /** Whether Groovy could use what is not public. This package is only open for peek(). */
    private static boolean isOpen(Class<?> type) {
        return !type.getPackageName().equals("java.util") && type.getModule().isOpen(type.getPackageName(), Bridge.class.getModule());
    }

    /** The declaration of a public method that can be called from here, or null. */
    private static Executable callable(Executable executable) {
        if (!Modifier.isPublic(executable.getModifiers())) return null;
        Class<?> owner = executable.getDeclaringClass();
        if (isExported(owner)) return executable;
        if (executable instanceof Method method && !Modifier.isStatic(method.getModifiers())) {
            Executable above = inherited(owner, method);
            if (above != null) return above;
        }
        return isOpen(owner) && executable.trySetAccessible() ? executable : null;
    }

    private static Executable inherited(Class<?> owner, Method method) {
        List<Class<?>> above = new ArrayList<>(List.of(owner.getInterfaces()));
        if (owner.getSuperclass() != null) above.add(owner.getSuperclass());
        for (Class<?> type : above) {
            Executable found;
            try {
                found = callable(type.getMethod(method.getName(), method.getParameterTypes()));
            } catch (NoSuchMethodException e) {
                continue;
            }
            if (found != null) return found;
        }
        return null;
    }

    private static String text() throws IOException {
        char[] units = new char[in.readInt()];
        for (int i = 0; i < units.length; i++) units[i] = in.readChar();
        return new String(units);
    }

    private static Object value() throws IOException {
        int kind = in.readByte();
        switch (kind) {
            case 'n': return null;
            case 'Z': return in.readBoolean();
            case 'C': return in.readChar();
            case 'B': return in.readByte();
            case 'S': return in.readShort();
            case 'I': return in.readInt();
            case 'J': return in.readLong();
            case 'F': return in.readFloat();
            case 'D': return in.readDouble();
            case 's': return text();
            case 'i': return new BigInteger(text());
            case 'd':
                int scale = in.readInt();
                return new BigDecimal(new BigInteger(text()), scale);
            case 'c': return classes.get(in.readInt());
            case 'o': return objects.get(in.readInt());
            case 'p': return closure(in.readInt(), in.readInt(), in.readInt());
            case 'a':
                Object array = Array.newInstance(classes.get(in.readInt()), in.readInt());
                for (int i = 0; i < Array.getLength(array); i++) Array.set(array, i, value());
                return array;
            default: throw new IllegalStateException("unknown value " + kind);
        }
    }

    private static void putText(String text) throws IOException {
        out.writeInt(text.length());
        out.writeChars(text);
    }

    private static void putValue(Object value) throws IOException {
        if (value == null) {
            out.writeByte('n');
        } else if (value instanceof Boolean flag) {
            out.writeByte('Z');
            out.writeBoolean(flag);
        } else if (value instanceof Character unit) {
            out.writeByte('C');
            out.writeChar(unit);
        } else if (value instanceof Byte number) {
            out.writeByte('B');
            out.writeByte(number);
        } else if (value instanceof Short number) {
            out.writeByte('S');
            out.writeShort(number);
        } else if (value instanceof Integer number) {
            out.writeByte('I');
            out.writeInt(number);
        } else if (value instanceof Long number) {
            out.writeByte('J');
            out.writeLong(number);
        } else if (value instanceof Float number) {
            out.writeByte('F');
            out.writeFloat(number);
        } else if (value instanceof Double number) {
            out.writeByte('D');
            out.writeDouble(number);
        } else if (value instanceof String text) {
            out.writeByte('s');
            putText(text);
        } else if (value.getClass() == BigInteger.class) {
            out.writeByte('i');
            putText(value.toString());
        } else if (value.getClass() == BigDecimal.class) {
            BigDecimal number = (BigDecimal) value;
            out.writeByte('d');
            out.writeInt(number.scale());
            putText(number.unscaledValue().toString());
        } else if (value instanceof Class<?> type) {
            out.writeByte('c');
            out.writeInt(number(type));
        } else if (closure(value) != null) {
            out.writeByte('p');
            out.writeInt(closure(value).number);
        } else {
            Integer number = objectNumbers.get(value);
            if (number == null) {
                boolean isShared = isShared(value);
                if (!isShared) checkOpaque(value);
                number = nextNumber;
                fresh.add(number);
                register(number, value, isShared);
            }
            out.writeByte('o');
            out.writeInt(number);
            out.writeInt(number(value.getClass()));
        }
    }

    private static void register(int number, Object value, boolean isShared) {
        objects.put(number, value);
        objectNumbers.put(value, number);
        if (isShared) shared.add(number);
        nextNumber = number + 1;
    }

    private static void release(Integer number) {
        Object value = objects.remove(number);
        objectNumbers.remove(value);
        if (contents.remove(number) != null || fresh.contains(number)) {
            hidden.values().removeIf(view -> view == value);
            counts.remove(number);
            shared.remove(number);
        }
    }

    private static void checkOpaque(Object value) {
        if (value instanceof Throwable) return;
        Class<?> type = value.getClass();
        for (Class<?> each : special) {
            if (each.isInstance(value)) throw refuse("objects of " + type.getName() + " from Java");
        }
        if (known.contains(type.getName())) throw refuse("objects of " + type.getName() + " from Java");
    }

    /** Whether rustgroovy has the same class, so that both sides can have a copy. */
    private static boolean isShared(Object value) {
        boolean isShared = switch (value.getClass().getName()) {
            case "java.util.ArrayList", "java.util.LinkedHashSet",
                "java.lang.StringBuilder", "java.lang.StringBuffer" -> true;
            case "java.util.HashMap" -> hasDefaultLoad(value);
            case "java.util.LinkedHashMap" -> !(boolean) peek(LinkedHashMap.class, "accessOrder", value);
            case "java.util.HashSet" -> hasDefaultLoad(peek(HashSet.class, "map", value));
            case "java.util.TreeMap" -> ((TreeMap<?, ?>) value).comparator() == null;
            case "java.util.Arrays$ArrayList" -> true;
            case "java.util.Collections$UnmodifiableRandomAccessList" -> true;
            case "java.util.Collections$UnmodifiableMap" -> {
                Class<?> behind = behind(value).getClass();
                yield behind == HashMap.class || behind == LinkedHashMap.class;
            }
            default -> value.getClass().isArray()
                || value instanceof Throwable && exceptions.contains(value.getClass().getName());
        };
        if (!isShared) return false;
        // The copies of two collections with the same items would not change together.
        // Several views do no harm if none of them can change the items.
        boolean isAlias = hidden.containsKey(value);
        for (Object at = behind(value); at != null; at = behind(at)) {
            Object other = hidden.get(at);
            isAlias |= objectNumbers.containsKey(at) || other != null && !(isFixed(value) && isFixed(other));
        }
        if (isAlias) throw refuse("a collection from Java that shares its items with another one");
        for (Object at = behind(value); at != null; at = behind(at)) hidden.put(at, value);
        return true;
    }

    private static boolean isFixed(Object view) {
        return view.getClass().getName().startsWith("java.util.Collections$");
    }

    private static boolean hasDefaultLoad(Object map) {
        return (float) peek(HashMap.class, "loadFactor", map) == 0.75f;
    }

    /** The collection or array that a view shows, or null. */
    private static Object behind(Object view) {
        Class<?> type = view.getClass();
        String name = type.getName();
        if (name.equals("java.util.Arrays$ArrayList")) return peek(type, "a", view);
        if (name.equals("java.util.Collections$UnmodifiableMap")) return peek(type, "m", view);
        if (name.startsWith("java.util.Collections$Unmodifiable")) {
            return peek(Collections.unmodifiableCollection(List.of()).getClass(), "c", view);
        }
        return null;
    }

    /** Reads a field that is not public. The JVM is started so that this works. */
    private static Object peek(Class<?> type, String name, Object object) {
        try {
            return internal(type, name).get(object);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        }
    }

    private static Field internal(Class<?> type, String name) {
        return fields.computeIfAbsent(type.getName() + ' ' + name, key -> {
            try {
                Field field = type.getDeclaredField(name);
                field.setAccessible(true);
                return field;
            } catch (NoSuchFieldException e) {
                throw new IllegalStateException(e);
            }
        });
    }

    /** What decides about a ConcurrentModificationException. */
    private static int changes(Object value) {
        if (value instanceof ArrayList<?>) return (int) peek(AbstractList.class, "modCount", value);
        if (value instanceof HashMap<?, ?>) return (int) peek(HashMap.class, "modCount", value);
        if (value instanceof HashSet<?>) return changes(peek(HashSet.class, "map", value));
        if (value instanceof TreeSet<?>) return changes(peek(TreeSet.class, "m", value));
        if (value instanceof TreeMap<?, ?>) return (int) peek(TreeMap.class, "modCount", value);
        return isFixed(value) ? changes(behind(value)) : 0;
    }

    /** A copy of the contents to compare with, with two items for each entry of a map. */
    private static Object copy(Object value) {
        if (value instanceof Object[] array) return Arrays.copyOf(array, array.length, Object[].class);
        if (value.getClass().isArray()) {
            int length = Array.getLength(value);
            Object copy = Array.newInstance(value.getClass().getComponentType(), length);
            System.arraycopy(value, 0, copy, 0, length);
            return copy;
        }
        if (value instanceof Throwable thrown) return new Object[] {thrown.getCause()};
        if (value instanceof Collection<?> collection) return collection.toArray(new Object[0]);
        if (value instanceof Map<?, ?> map) {
            Object[] items = new Object[map.size() * 2];
            int at = 0;
            for (Map.Entry<?, ?> entry : map.entrySet()) {
                items[at++] = entry.getKey();
                items[at++] = entry.getValue();
            }
            return items;
        }
        return value.toString();
    }

    private static boolean isSame(Object a, Object b) {
        if (!(a instanceof Object[] first) || !(b instanceof Object[] second)) return Objects.deepEquals(a, b);
        if (first.length != second.length) return false;
        for (int i = 0; i < first.length; i++) if (first[i] != second[i]) return false;
        return true;
    }

    /** Sends what changed since the other side last knew it. */
    private static void putChanges() throws IOException {
        putDropped();
        // Contents can contain more of them.
        for (int i = 0; i < shared.size(); i++) {
            Integer number = shared.get(i);
            Object value = objects.get(number), before = contents.get(number);
            int count = changes(value);
            if (before != null && counts.get(number) == count && putItems(number, value, before)) continue;
            Object now = copy(value);
            if (before != null && isSame(before, now) && counts.get(number) == count) continue;
            out.writeBoolean(true);
            out.writeInt(number);
            out.writeInt(number(value.getClass()));
            out.writeBoolean(before != null && counts.get(number) != count);
            putContents(value, now, before);
            freshContents.put(number, now);
            freshCounts.put(number, count);
        }
        out.writeBoolean(false);
    }

    /**
     * Sends only the items that changed, which matters for closures that Java
     * calls while it sorts a list. Returns false if this is another collection.
     */
    private static boolean putItems(Integer number, Object value, Object before) throws IOException {
        Object items = value.getClass() == ArrayList.class ? peek(ArrayList.class, "elementData", value) : value;
        if (!(items instanceof Object[] now)) return false;
        Object[] known = (Object[]) before;
        boolean isChanged = false;
        for (int i = 0; i < known.length; i++) {
            if (now[i] == known[i]) continue;
            if (!isChanged) {
                out.writeBoolean(true);
                out.writeInt(number);
                out.writeInt(number(value.getClass()));
                out.writeBoolean(false);
                out.writeBoolean(true);
                isChanged = true;
            }
            Object old = known[i];
            int at = i;
            undo.add(() -> known[at] = old);
            known[i] = now[i];
            out.writeInt(i);
            putValue(now[i]);
        }
        if (isChanged) out.writeInt(-1);
        return true;
    }

    private static void putContents(Object value, Object now, Object before) throws IOException {
        if (now instanceof String text) {
            putText(text);
            return;
        }
        if (value instanceof Throwable thrown) {
            out.writeBoolean(false);
            out.writeInt(2);
            putValue(thrown.getMessage());
            putValue(thrown.getCause());
            return;
        }
        boolean isMap = value instanceof Map<?, ?>;
        if (!isMap && !(value instanceof Set<?>)) {
            int length = Array.getLength(now);
            out.writeBoolean(false);
            out.writeInt(length);
            for (int i = 0; i < length; i++) putValue(Array.get(now, i));
            return;
        }
        Object table = value instanceof HashSet<?> ? peek(HashSet.class, "map", value) : value;
        out.writeInt(table instanceof HashMap<?, ?> ? capacity(table) : 0);
        Object[] items = (Object[]) now;
        int step = isMap ? 2 : 1;
        Map<Object, Integer> places = new IdentityHashMap<>();
        if (before instanceof Object[] old) {
            for (int i = 0; i < old.length; i += step) places.put(old[i], i / step);
        }
        out.writeInt(items.length / step);
        for (int i = 0; i < items.length; i += step) {
            // Entries that stay keep their identity there.
            out.writeInt(places.getOrDefault(items[i], -1));
            out.writeInt(Objects.hashCode(items[i]));
            putValue(items[i]);
            if (isMap) putValue(items[i + 1]);
        }
    }

    /** The size of the table of a HashMap, which decides about its order. */
    private static int capacity(Object map) {
        Object[] table = (Object[]) peek(HashMap.class, "table", map);
        return table != null ? table.length : (int) peek(HashMap.class, "threshold", map);
    }

    /** Takes over what the other side forgot, added and changed. It gets no answer. */
    private static void takeChanges() throws IOException {
        int released = in.readInt();
        for (int i = 0; i < released; i++) release(in.readInt());
        int added = in.readInt();
        for (int i = 0; i < added; i++) {
            int number = in.readInt();
            Class<?> type = classes.get(in.readInt());
            int length = in.readInt();
            Object value = switch (type.getName()) {
                case "java.util.ArrayList" -> new ArrayList<>();
                case "java.util.LinkedHashSet" -> new LinkedHashSet<>();
                case "java.util.HashSet" -> new HashSet<>();
                case "java.util.LinkedHashMap" -> new LinkedHashMap<>();
                case "java.util.HashMap" -> new HashMap<>();
                case "java.util.TreeMap" -> new TreeMap<>();
                case "java.util.TreeSet" -> new TreeSet<>();
                case "java.lang.StringBuilder" -> new StringBuilder();
                case "java.lang.StringBuffer" -> new StringBuffer();
                case "java.util.Arrays$ArrayList" -> Arrays.asList(new Object[length]);
                case "java.util.Collections$UnmodifiableMap" -> Collections.unmodifiableMap(new LinkedHashMap<>());
                case "java.util.Collections$UnmodifiableRandomAccessList" ->
                    Collections.unmodifiableList(new ArrayList<>());
                default -> type.isArray() ? Array.newInstance(type.getComponentType(), length)
                    : exception(type, (String) value());
            };
            // One from Java stays there, because rustgroovy knows only a part of its methods.
            register(number, value, value instanceof TreeSet<?> || isShared(value));
        }
        int changed = in.readInt();
        for (int i = 0; i < changed; i++) {
            Integer number = in.readInt();
            Object value = objects.get(number);
            takeContents(value, in.readBoolean());
            contents.put(number, copy(value));
            counts.put(number, changes(value));
        }
    }

    private static Throwable exception(Class<?> type, String message) {
        for (Constructor<?> each : type.getConstructors()) {
            Class<?>[] parameters = each.getParameterTypes();
            if (parameters.length != (message == null ? 0 : 1)) continue;
            if (message != null && !parameters[0].isInstance(message)) continue;
            try {
                Throwable made = (Throwable) each.newInstance(message == null ? new Object[0] : new Object[] {message});
                if (Objects.equals(made.getMessage(), message)) return made;
            } catch (ReflectiveOperationException e) {
                continue;
            }
        }
        broken = "passing this " + type.getName() + " to Java";
        return new Throwable(message);
    }

    /** Only counts as a change of the collection if items were added or removed. */
    @SuppressWarnings("unchecked")
    private static void takeContents(Object value, boolean isResized) throws IOException {
        if (isFixed(value)) value = behind(value);
        if (value instanceof StringBuilder builder) {
            builder.replace(0, builder.length(), text());
        } else if (value instanceof StringBuffer buffer) {
            buffer.replace(0, buffer.length(), text());
        } else if (value instanceof Throwable thrown) {
            Throwable cause = (Throwable) value();
            try {
                if (thrown.getCause() != cause) thrown.initCause(cause);
            } catch (IllegalStateException | IllegalArgumentException e) {
                broken = "changing the cause of this " + thrown.getClass().getName();
            }
        } else if (value.getClass().isArray()) {
            int size = in.readInt();
            for (int i = 0; i < size; i++) Array.set(value, i, value());
        } else if (value instanceof List<?> items) {
            List<Object> list = (List<Object>) items;
            int size = in.readInt();
            if (isResized) list.clear();
            for (int i = 0; i < size; i++) {
                if (isResized) list.add(value());
                else list.set(i, value());
            }
        } else {
            int capacity = in.readInt(), size = in.readInt();
            Object table = value instanceof HashSet<?> ? peek(HashSet.class, "map", value) : value;
            Map<Object, Object> map = value instanceof Map<?, ?> ? (Map<Object, Object>) value : null;
            Set<Object> set = map == null ? (Set<Object>) value : null;
            if (isResized && map != null) map.clear();
            if (isResized && set != null) set.clear();
            if (table instanceof HashMap<?, ?>) grow(table, capacity);
            for (int i = 0; i < size; i++) {
                Object key = value();
                if (map != null) map.put(key, value());
                else set.add(key);
            }
        }
    }

    private static void grow(Object map, int capacity) {
        try {
            if (peek(HashMap.class, "table", map) == null) {
                if (capacity > 0) internal(HashMap.class, "threshold").setInt(map, capacity);
                return;
            }
            Method resize = HashMap.class.getDeclaredMethod("resize");
            resize.setAccessible(true);
            while (capacity(map) < capacity) resize.invoke(map);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    @Override
    public void write(int unit) throws IOException {
        write(new byte[] {(byte) unit}, 0, 1);
    }

    @Override
    public void write(byte[] bytes, int from, int length) throws IOException {
        frame('P', bytes, from, length);
    }

    private static void frame(char kind, byte[] bytes, int from, int length) throws IOException {
        synchronized (pipe) {
            DataOutputStream frame = new DataOutputStream(pipe);
            frame.writeByte(kind);
            frame.writeInt(length);
            frame.write(bytes, from, length);
            frame.flush();
        }
    }
}
