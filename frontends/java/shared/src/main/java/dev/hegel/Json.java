package dev.hegel;

import java.lang.reflect.Array;
import java.lang.reflect.Method;
import java.lang.reflect.RecordComponent;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.util.ArrayList;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;

/**
 * A reader for the JSON the engine writes: an object is an unmodifiable {@link Map} in the
 * document's order, an array an unmodifiable {@link List}, a string a {@link String}, {@code true}
 * and {@code false} a {@link Boolean}, {@code null} is {@code null}, and a number is a {@link Long}
 * when it is an integer that fits one, a {@link BigInteger} when it is a larger integer, and a
 * {@link Double} otherwise.
 *
 * <p>{@link #write} is the writer for the values a test draws, which can be anything: see there.
 */
final class Json {
    private final String text;
    private int at;

    private Json(String text) {
        this.text = text;
    }

    /** JSON text that {@link #write} copies as it is. */
    record Raw(String json) {}

    /**
     * {@code value} as JSON text. A string, character, boolean or {@code null} is itself; an
     * integer, a {@link BigDecimal} or a finite floating-point number is a number; a {@link Map} is
     * an object keyed by its keys' strings, a record an object of its components, a collection or
     * array an array, an {@link Optional} its value or {@code null}, and an enum constant its name.
     * Anything else, a non-finite number included, is the string {@code String.valueOf} gives. A
     * container met again inside itself is written as {@code "[...]"}, or {@code "{...}"} for a map
     * or record.
     */
    static String write(Object value) {
        StringBuilder out = new StringBuilder();
        write(value, out, Collections.newSetFromMap(new IdentityHashMap<>()));
        return out.toString();
    }

    private static void write(Object value, StringBuilder out, Set<Object> ancestors) {
        if (value == null || value instanceof Boolean) {
            out.append(value);
        } else if (value instanceof Raw raw) {
            out.append(raw.json());
        } else if (value instanceof Double || value instanceof Float) {
            double number = ((Number) value).doubleValue();
            if (Double.isFinite(number)) {
                out.append(value);
            } else {
                quote(value.toString(), out);
            }
        } else if (value instanceof Long
                || value instanceof Integer
                || value instanceof Short
                || value instanceof Byte
                || value instanceof BigInteger
                || value instanceof BigDecimal) {
            out.append(value);
        } else if (value instanceof Optional<?> optional) {
            write(optional.orElse(null), out, ancestors);
        } else if (value instanceof Map<?, ?> || value instanceof Record) {
            if (ancestors.add(value)) {
                writeObject(value instanceof Map<?, ?> map ? map : components((Record) value), out, ancestors);
                ancestors.remove(value);
            } else {
                out.append("\"{...}\"");
            }
        } else if (value instanceof Iterable<?> || value.getClass().isArray()) {
            if (ancestors.add(value)) {
                writeArray(value instanceof Iterable<?> items ? items : elements(value), out, ancestors);
                ancestors.remove(value);
            } else {
                out.append("\"[...]\"");
            }
        } else if (value instanceof Enum<?> constant) {
            quote(constant.name(), out);
        } else {
            quote(String.valueOf(value), out);
        }
    }

    private static Map<String, Object> components(Record value) {
        Map<String, Object> out = new LinkedHashMap<>();
        for (RecordComponent component : value.getClass().getRecordComponents()) {
            try {
                Method accessor = component.getAccessor();
                accessor.setAccessible(true);
                out.put(component.getName(), accessor.invoke(value));
            } catch (ReflectiveOperationException | RuntimeException e) {
                return Map.of("value", String.valueOf(value));
            }
        }
        return out;
    }

    private static List<Object> elements(Object array) {
        List<Object> out = new ArrayList<>();
        for (int i = 0; i < Array.getLength(array); i++) {
            out.add(Array.get(array, i));
        }
        return out;
    }

    private static void writeObject(Map<?, ?> map, StringBuilder out, Set<Object> ancestors) {
        out.append('{');
        String separator = "";
        for (Map.Entry<?, ?> entry : map.entrySet()) {
            out.append(separator);
            quote(String.valueOf(entry.getKey()), out);
            out.append(':');
            write(entry.getValue(), out, ancestors);
            separator = ",";
        }
        out.append('}');
    }

    private static void writeArray(Iterable<?> items, StringBuilder out, Set<Object> ancestors) {
        out.append('[');
        String separator = "";
        for (Object item : items) {
            out.append(separator);
            write(item, out, ancestors);
            separator = ",";
        }
        out.append(']');
    }

    private static void quote(String text, StringBuilder out) {
        out.append('"');
        text.codePoints().forEach(c -> {
            if (c == '"' || c == '\\') {
                out.append('\\').append((char) c);
            } else if (c < ' ') {
                out.append(String.format("\\u%04x", c));
            } else if (c >= Character.MIN_SURROGATE && c <= Character.MAX_SURROGATE) {
                out.append('\ufffd');
            } else {
                out.appendCodePoint(c);
            }
        });
        out.append('"');
    }

    /**
     * The value {@code text} holds.
     *
     * @throws IllegalArgumentException if {@code text} is not one JSON value
     */
    static Object parse(String text) {
        Json json = new Json(text);
        try {
            Object value = json.value();
            json.skipSpace();
            if (json.at == text.length()) {
                return value;
            }
        } catch (RuntimeException e) {
            throw new IllegalArgumentException("malformed JSON at offset " + json.at + ": " + text, e);
        }
        throw new IllegalArgumentException("malformed JSON at offset " + json.at + ": " + text);
    }

    private void skipSpace() {
        while (at < text.length() && " \t\n\r".indexOf(text.charAt(at)) >= 0) {
            at++;
        }
    }

    private Object value() {
        skipSpace();
        switch (text.charAt(at)) {
            case '{':
                return object();
            case '[':
                return array();
            case '"':
                return string();
            case 't':
                return literal("true", Boolean.TRUE);
            case 'f':
                return literal("false", Boolean.FALSE);
            case 'n':
                return literal("null", null);
            default:
                return number();
        }
    }

    private Object literal(String word, Object value) {
        if (!text.startsWith(word, at)) {
            throw new IllegalStateException("expected " + word);
        }
        at += word.length();
        return value;
    }

    private Object number() {
        int start = at;
        while (at < text.length() && "+-0123456789.eE".indexOf(text.charAt(at)) >= 0) {
            at++;
        }
        String digits = text.substring(start, at);
        if (digits.chars().anyMatch(c -> c == '.' || c == 'e' || c == 'E')) {
            return Double.valueOf(digits);
        }
        BigInteger integer = new BigInteger(digits);
        return integer.bitLength() < Long.SIZE ? (Object) integer.longValue() : integer;
    }

    private String string() {
        StringBuilder out = new StringBuilder();
        at++;
        while (text.charAt(at) != '"') {
            char c = text.charAt(at++);
            out.append(c == '\\' ? escape() : c);
        }
        at++;
        return out.toString();
    }

    private char escape() {
        char c = text.charAt(at++);
        switch (c) {
            case 'b':
                return '\b';
            case 'f':
                return '\f';
            case 'n':
                return '\n';
            case 'r':
                return '\r';
            case 't':
                return '\t';
            case 'u':
                at += 4;
                return (char) Integer.parseInt(text.substring(at - 4, at), 16);
            default:
                return c;
        }
    }

    private Map<String, Object> object() {
        Map<String, Object> out = new LinkedHashMap<>();
        at++;
        skipSpace();
        if (text.charAt(at) == '}') {
            at++;
            return Collections.unmodifiableMap(out);
        }
        char next;
        do {
            skipSpace();
            String key = string();
            skipSpace();
            expect(':');
            out.put(key, value());
            skipSpace();
            next = text.charAt(at++);
        } while (next == ',');
        at--;
        expect('}');
        return Collections.unmodifiableMap(out);
    }

    private List<Object> array() {
        List<Object> out = new ArrayList<>();
        at++;
        skipSpace();
        if (text.charAt(at) == ']') {
            at++;
            return Collections.unmodifiableList(out);
        }
        char next;
        do {
            out.add(value());
            skipSpace();
            next = text.charAt(at++);
        } while (next == ',');
        at--;
        expect(']');
        return Collections.unmodifiableList(out);
    }

    private void expect(char c) {
        if (text.charAt(at) != c) {
            throw new IllegalStateException("expected " + c);
        }
        at++;
    }
}
