import java.io.*;
import java.lang.reflect.*;
import java.math.*;
import java.nio.charset.StandardCharsets;
import java.util.*;

/**
 * Answers the requests that rustgroovy sends through standard input. It is also
 * the stream behind System.out, because rustgroovy only takes a single class.
 */
public final class Bridge extends OutputStream {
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
    private static final List<Executable> executables = new ArrayList<>();
    private static final List<Object> objects = new ArrayList<>();
    private static final Map<Object, Integer> objectNumbers = new IdentityHashMap<>();

    public static void main(String[] args) throws IOException {
        InputStream closed = InputStream.nullInputStream();
        closed.close();
        System.setIn(closed);
        System.setOut(new PrintStream(new Bridge(), true, StandardCharsets.UTF_8));
        out.writeByte('R');
        send();
        while (true) {
            int request = in.read();
            if (request < 0) return;
            try {
                answer(request);
            } catch (Throwable thrown) {
                answer.reset();
                out.writeByte('T');
                putText(describe(thrown));
            }
            System.out.flush();
            send();
        }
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
                Executable executable = executables.get(in.readInt());
                Object receiver = value();
                Object[] arguments = new Object[in.readInt()];
                for (int i = 0; i < arguments.length; i++) arguments[i] = value();
                Object result;
                try {
                    result = executable instanceof Method method
                        ? method.invoke(receiver, arguments)
                        : ((Constructor<?>) executable).newInstance(arguments);
                } catch (InvocationTargetException e) {
                    throw e.getCause();
                }
                out.writeByte('V');
                putValue(result);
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
            answer.writeTo(pipe);
            pipe.flush();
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
            out.writeInt(executables.size());
            executables.add(callable == null ? each : callable);
            out.writeByte((Modifier.isStatic(each.getModifiers()) ? STATIC : 0)
                | (callable == null ? HIDDEN : 0));
            out.writeInt(each.getParameterCount());
            for (Class<?> parameter : each.getParameterTypes()) out.writeInt(number(parameter));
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

    private static boolean isOpen(Class<?> type) {
        return type.getModule().isOpen(type.getPackageName(), Bridge.class.getModule());
    }

    /** The declaration of a public method that can be called from here, or null. */
    private static Executable callable(Executable executable) {
        if (!Modifier.isPublic(executable.getModifiers())) return null;
        Class<?> owner = executable.getDeclaringClass();
        if (Modifier.isPublic(owner.getModifiers())
            && owner.getModule().isExported(owner.getPackageName(), Bridge.class.getModule())) {
            return executable;
        }
        if (executable instanceof Method method && !Modifier.isStatic(method.getModifiers())) {
            Executable above = inherited(owner, method);
            if (above != null) return above;
        }
        return executable.trySetAccessible() ? executable : null;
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
        } else {
            Integer known = objectNumbers.putIfAbsent(value, objects.size());
            if (known == null) {
                known = objects.size();
                objects.add(value);
            }
            out.writeByte('o');
            out.writeInt(known);
            out.writeInt(number(value.getClass()));
        }
    }

    @Override
    public void write(int unit) throws IOException {
        write(new byte[] {(byte) unit}, 0, 1);
    }

    @Override
    public void write(byte[] bytes, int from, int length) throws IOException {
        synchronized (pipe) {
            DataOutputStream frame = new DataOutputStream(pipe);
            frame.writeByte('P');
            frame.writeInt(length);
            frame.write(bytes, from, length);
            frame.flush();
        }
    }
}
