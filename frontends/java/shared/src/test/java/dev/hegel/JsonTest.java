package dev.hegel;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.math.BigInteger;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/** {@link Json} reads every shape of value the engine writes, and rejects what is not JSON. */
class JsonTest {
    @Test
    void scalarsAreReadAsTheirJavaValues() {
        assertEquals(Boolean.TRUE, Json.parse("true"));
        assertEquals(Boolean.FALSE, Json.parse(" false "));
        assertNull(Json.parse("null"));
        assertEquals(12L, Json.parse("12"));
        assertEquals(-7L, Json.parse("-7"));
        assertEquals(Long.MAX_VALUE, Json.parse("9223372036854775807"));
        assertEquals(new BigInteger("9223372036854775808"), Json.parse("9223372036854775808"));
        assertEquals(1.5, Json.parse("1.5"));
        assertEquals(1e3, Json.parse("1e3"));
        assertEquals(2500.0, Json.parse("25E+2"));
        assertEquals("", Json.parse("\"\""));
        assertEquals("plain", Json.parse("\"plain\""));
    }

    @Test
    void stringEscapesAreDecoded() {
        assertEquals(
                "\"\\/\b\f\n\r\t\u00e9\ud83d\ude00", Json.parse("\"\\\"\\\\\\/\\b\\f\\n\\r\\t\\u00e9\\ud83d\\ude00\""));
    }

    @Test
    void objectsAndArraysNestAndKeepTheirOrder() {
        Map<String, Object> expected = new LinkedHashMap<>();
        expected.put("b", List.of(1L, List.of(), Map.of()));
        expected.put("a", Arrays.asList(null, "x"));
        expected.put("c", Map.of("d", true));
        Object parsed = Json.parse("{ \"b\" : [1, [ ], { }] ,\n\t\"a\":[null,\"x\"],\r\"c\":{\"d\":true} }");
        assertEquals(expected, parsed);
        assertEquals(List.of("b", "a", "c"), List.copyOf(((Map<?, ?>) parsed).keySet()));
    }

    @Test
    void objectsAndArraysAreUnmodifiable() {
        @SuppressWarnings("unchecked")
        Map<String, Object> object = (Map<String, Object>) Json.parse("{\"a\":[1]}");
        assertThrows(UnsupportedOperationException.class, () -> object.put("b", 1));
        @SuppressWarnings("unchecked")
        List<Object> array = (List<Object>) object.get("a");
        assertThrows(UnsupportedOperationException.class, () -> array.add(2));
        @SuppressWarnings("unchecked")
        Map<String, Object> empty = (Map<String, Object>) Json.parse("{}");
        assertThrows(UnsupportedOperationException.class, () -> empty.put("b", 1));
        @SuppressWarnings("unchecked")
        List<Object> none = (List<Object>) Json.parse("[]");
        assertThrows(UnsupportedOperationException.class, () -> none.add(2));
    }

    @Test
    void malformedTextIsRejectedWithItsOffset() {
        for (String text : List.of(
                "",
                "tru",
                "nul",
                "falsy",
                "1 2",
                "{\"a\":1",
                "{\"a\" 1}",
                "{\"a\":1 \"b\":2}",
                "[1 2]",
                "[1,",
                "\"open",
                "\"\\u12\"",
                "\"\\uzzzz\"",
                "-",
                "1.2.3")) {
            IllegalArgumentException e = assertThrows(IllegalArgumentException.class, () -> Json.parse(text), text);
            assertTrue(e.getMessage().startsWith("malformed JSON at offset "), e.getMessage());
            assertTrue(e.getMessage().endsWith(text), e.getMessage());
        }
    }

    record Pair(String name, Object value) {}

    record Broken(int n) {
        public int n() {
            throw new IllegalStateException("no");
        }

        @Override
        public String toString() {
            return "Broken!";
        }
    }

    enum Colour {
        RED
    }

    @Test
    void javaValuesAreWrittenAsJson() {
        assertEquals("null", Json.write(null));
        assertEquals("true", Json.write(true));
        assertEquals("\"a\\\"b\\\\c\\u000a\\u0000é😀�\"", Json.write("a\"b\\c\n\u0000é😀\udc00"));
        assertEquals("\"c\"", Json.write('c'));
        assertEquals("1.5", Json.write(1.5));
        assertEquals("2.5", Json.write(2.5f));
        assertEquals("\"NaN\"", Json.write(Double.NaN));
        assertEquals("\"-Infinity\"", Json.write(Float.NEGATIVE_INFINITY));
        assertEquals("[1,2,3,4]", Json.write(List.of(1L, 2, (short) 3, (byte) 4)));
        assertEquals(
                "[18446744073709551616,1.50]",
                Json.write(List.of(BigInteger.TWO.pow(64), new java.math.BigDecimal("1.50"))));
        assertEquals("\"7\"", Json.write(new java.util.concurrent.atomic.AtomicInteger(7)));
        assertEquals("[null,\"x\"]", Json.write(List.of(java.util.Optional.empty(), java.util.Optional.of("x"))));
        assertEquals("\"RED\"", Json.write(Colour.RED));
        assertEquals("[]", Json.write(new int[0]));
        assertEquals("[1,2]", Json.write(new int[] {1, 2}));
        assertEquals("[\"a\",[true]]", Json.write(new Object[] {"a", new boolean[] {true}}));
        assertEquals("[\"a\"]", Json.write(java.util.Set.of("a")));
        assertEquals("{}", Json.write(Map.of()));
        Map<Object, Object> map = new LinkedHashMap<>();
        map.put(1, "one");
        map.put(null, null);
        assertEquals("{\"1\":\"one\",\"null\":null}", Json.write(map));
        assertEquals(
                "{\"name\":\"n\",\"value\":{\"name\":\"m\",\"value\":[1]}}",
                Json.write(new Pair("n", new Pair("m", List.of(1)))));
        assertEquals("{\"value\":\"Broken!\"}", Json.write(new Broken(1)));
        assertEquals("{\"a\":1}", Json.write(new Json.Raw("{\"a\":1}")));
        assertEquals("\"plain object\"", Json.write(new Object() {
            @Override
            public String toString() {
                return "plain object";
            }
        }));
    }

    @Test
    void aContainerInsideItselfIsWrittenAsAnEllipsis() {
        List<Object> list = new java.util.ArrayList<>();
        list.add(list);
        list.add(List.of());
        list.add(List.of());
        assertEquals("[\"[...]\",[],[]]", Json.write(list));
        Map<String, Object> map = new LinkedHashMap<>();
        map.put("self", List.of(map));
        assertEquals("{\"self\":[\"{...}\"]}", Json.write(map));
        Object[] array = new Object[1];
        array[0] = array;
        assertEquals("[\"[...]\"]", Json.write(array));
    }

    @Test
    void whatIsWrittenReadsBack() {
        Map<String, Object> value = new LinkedHashMap<>();
        value.put("text", "line\nbreak \"quoted\" \\ é😀");
        value.put("numbers", List.of(1L, -2L, 1.5, 1.0e-7));
        value.put("nothing", null);
        value.put("nested", Map.of("yes", true));
        assertEquals(value, Json.parse(Json.write(value)));
    }
}
