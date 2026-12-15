package dev.hegel;

import dev.hegel.generators.ArrayGenerator;
import dev.hegel.generators.BigIntegerGenerator;
import dev.hegel.generators.BinaryGenerator;
import dev.hegel.generators.BooleanGenerator;
import dev.hegel.generators.CompositeGenerator;
import dev.hegel.generators.ConstantGenerator;
import dev.hegel.generators.Deferred;
import dev.hegel.generators.Derive;
import dev.hegel.generators.DomainGenerator;
import dev.hegel.generators.DoubleGenerator;
import dev.hegel.generators.EmailGenerator;
import dev.hegel.generators.FloatGenerator;
import dev.hegel.generators.IntegerGenerator;
import dev.hegel.generators.IpAddressGenerator;
import dev.hegel.generators.LarkGenerator;
import dev.hegel.generators.ListGenerator;
import dev.hegel.generators.LongGenerator;
import dev.hegel.generators.MapGenerator;
import dev.hegel.generators.OneOfGenerator;
import dev.hegel.generators.OptionalGenerator;
import dev.hegel.generators.PermutationGenerator;
import dev.hegel.generators.RecordGenerator;
import dev.hegel.generators.RecursiveGenerator;
import dev.hegel.generators.RegexGenerator;
import dev.hegel.generators.SampleGenerator;
import dev.hegel.generators.SampledFromGenerator;
import dev.hegel.generators.SetGenerator;
import dev.hegel.generators.SubsequenceGenerator;
import dev.hegel.generators.TextGenerator;
import dev.hegel.generators.TupleGenerator;
import dev.hegel.generators.UrlGenerator;
import dev.hegel.generators.UuidGenerator;
import dev.hegel.generators.temporal.DateGenerator;
import dev.hegel.generators.temporal.DateTimeGenerator;
import dev.hegel.generators.temporal.DurationGenerator;
import dev.hegel.generators.temporal.InstantGenerator;
import dev.hegel.generators.temporal.OffsetGenerator;
import dev.hegel.generators.temporal.SpanGenerator;
import dev.hegel.generators.temporal.TimeGenerator;
import dev.hegel.generators.temporal.ZoneGenerator;
import dev.hegel.generators.temporal.ZoneSource;
import dev.hegel.generators.temporal.ZonedDateTimeGenerator;
import dev.hegel.lowlevel.Abi;
import java.math.BigInteger;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.time.Period;
import java.time.ZoneId;
import java.time.ZoneOffset;
import java.time.ZonedDateTime;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.OptionalDouble;
import java.util.OptionalInt;
import java.util.OptionalLong;
import java.util.UUID;
import java.util.function.Function;
import java.util.function.IntFunction;

/**
 * Factory methods for all built-in generators.
 *
 * <p>Static-import this class in test code: {@code import static dev.hegel.Generators.*;}
 */
public final class Generators {
    private Generators() {}

    // --- integers ---

    /**
     * Generates {@code int} values across the full {@code int} range.
     *
     * @return an integer generator
     */
    public static IntegerGenerator integers() {
        return new IntegerGenerator(Integer.MIN_VALUE, Integer.MAX_VALUE);
    }

    /**
     * Generates {@code long} values across the full {@code long} range.
     *
     * @return a long generator
     */
    public static LongGenerator longs() {
        return new LongGenerator(Long.MIN_VALUE, Long.MAX_VALUE);
    }

    /**
     * Generates {@link BigInteger} values, including ones far outside the range of {@code long}.
     * Narrow the range with the fluent methods on {@link BigIntegerGenerator}; the bounds may be of
     * any magnitude. With no bounds the values lie in {@code [-2^127, 2^127)}, and an unset bound
     * reaches {@code 2^127} values beyond the other bound, or beyond zero when that is further,
     * as in the other Hegel frontends.
     *
     * @return a big-integer generator
     */
    public static BigIntegerGenerator bigIntegers() {
        return new BigIntegerGenerator(null, null);
    }

    // --- floats & doubles ---

    /**
     * Generates 32-bit {@code float} values. Configure with the fluent methods on {@link
     * FloatGenerator}.
     *
     * @return a float generator
     */
    public static FloatGenerator floats() {
        return new FloatGenerator();
    }

    /**
     * Generates 64-bit {@code double} values. Configure with the fluent methods on {@link
     * DoubleGenerator}.
     *
     * @return a double generator
     */
    public static DoubleGenerator doubles() {
        return new DoubleGenerator();
    }

    // --- booleans ---

    /**
     * Generates {@code true} or {@code false} with equal probability.
     *
     * @return a boolean generator
     */
    public static PrintableGenerator<Boolean> booleans() {
        return new BooleanGenerator();
    }

    /**
     * Generates {@code true} with probability {@code p} and {@code false} otherwise, shrinking toward
     * {@code false}.
     *
     * @param p the probability of {@code true}, in {@code [0, 1]}
     * @return a boolean generator
     * @throws IllegalArgumentException if {@code p} is outside {@code [0, 1]}
     */
    public static PrintableGenerator<Boolean> weightedBooleans(double p) {
        return new BooleanGenerator(p);
    }

    /**
     * Generates {@code true} with probability p or {@code false} with probability 1-p.
     *
     * @return a boolean generator
     */
    public static PrintableGenerator<Boolean> booleans(double p) {
        return new BooleanGenerator(p);
    }

    // --- strings & bytes ---

    /**
     * Generates strings. Configure with the fluent methods on {@link TextGenerator}.
     *
     * @return a text generator
     */
    public static TextGenerator text() {
        return new TextGenerator(0, Abi.UNBOUNDED, null, null, null, null, null, null);
    }

    /**
     * Generates single-character strings.
     *
     * @return a one-character text generator
     */
    public static TextGenerator characters() {
        return text().minSize(1).maxSize(1);
    }

    /**
     * Generates byte arrays of any length.
     *
     * @return a binary generator
     */
    public static BinaryGenerator binary() {
        return new BinaryGenerator(0, Abi.UNBOUNDED);
    }

    // --- selection ---

    /**
     * Always generates the same value, ignoring the engine's choice.
     *
     * @param value the constant value
     * @param <T> the value type
     * @return a constant generator
     */
    public static <T> PrintableGenerator<T> just(T value) {
        return new ConstantGenerator<>(value);
    }

    /**
     * Always generates {@code null}, for example as one alternative of a {@link #oneOf}.
     *
     * @param <T> the value type
     * @return a generator of {@code null}
     */
    public static <T> PrintableGenerator<T> nulls() {
        return new ConstantGenerator<>(null);
    }

    /**
     * Picks one of the given values (the first is the simplest for shrinking).
     *
     * @param values the candidate values
     * @param <T> the value type
     * @return a sampling generator
     */
    @SafeVarargs
    public static <T> PrintableGenerator<T> sampledFrom(T... values) {
        return sampledFrom(List.of(values));
    }

    /**
     * Picks one of the given values (the first is the simplest for shrinking).
     *
     * @param values the candidate values
     * @param <T> the value type
     * @return a sampling generator
     */
    public static <T> PrintableGenerator<T> sampledFrom(List<T> values) {
        if (values.isEmpty()) {
            throw new IllegalArgumentException("sampledFrom requires a non-empty collection");
        }
        return new SampledFromGenerator<>(values);
    }

    /**
     * Chooses among alternative generators of a common type.
     *
     * @param options the alternative generators
     * @param <T> the value type
     * @return a one-of generator
     */
    @SafeVarargs
    @SuppressWarnings("unchecked")
    public static <T> PrintableGenerator<T> oneOf(Generator<? extends T>... options) {
        List<Generator<T>> list = new ArrayList<>(options.length);
        for (Generator<? extends T> g : options) {
            list.add((Generator<T>) g);
        }
        return new OneOfGenerator<>(list);
    }

    /**
     * Generates an {@link Optional} that is empty or wraps a value from {@code generator}.
     *
     * @param generator the value generator
     * @param <T> the value type
     * @return an optional generator
     */
    public static <T> PrintableGenerator<Optional<T>> optional(Generator<T> generator) {
        return new OptionalGenerator<>("Optional", generator, Optional::of, Optional.empty());
    }

    /**
     * Generates an {@link OptionalInt} that is empty or wraps a value from {@code generator}.
     *
     * @param generator the value generator
     * @return an optional-int generator
     */
    public static PrintableGenerator<OptionalInt> optionalInts(Generator<Integer> generator) {
        return new OptionalGenerator<>("OptionalInt", generator, OptionalInt::of, OptionalInt.empty());
    }

    /**
     * Generates an {@link OptionalLong} that is empty or wraps a value from {@code generator}.
     *
     * @param generator the value generator
     * @return an optional-long generator
     */
    public static PrintableGenerator<OptionalLong> optionalLongs(Generator<Long> generator) {
        return new OptionalGenerator<>("OptionalLong", generator, OptionalLong::of, OptionalLong.empty());
    }

    /**
     * Generates an {@link OptionalDouble} that is empty or wraps a value from {@code generator}.
     *
     * @param generator the value generator
     * @return an optional-double generator
     */
    public static PrintableGenerator<OptionalDouble> optionalDoubles(Generator<Double> generator) {
        return new OptionalGenerator<>("OptionalDouble", generator, OptionalDouble::of, OptionalDouble.empty());
    }

    // --- collections ---

    /**
     * Generates lists of any length with elements drawn from {@code element}.
     *
     * @param element the element generator
     * @param <T> the element type
     * @return a list generator
     */
    public static <T> ListGenerator<T> lists(Generator<T> element) {
        return new ListGenerator<>(element, 0, Abi.UNBOUNDED);
    }

    /**
     * Generates permutations of {@code elements}: each list holds every element, in an order the
     * engine chooses, shrinking toward the original order.
     *
     * @param elements the elements to permute
     * @param <T> the element type
     * @return a permutation generator
     */
    public static <T> PrintableGenerator<List<T>> permutations(List<T> elements) {
        return new PermutationGenerator<>(elements);
    }

    /**
     * Generates permutations of {@code elements}: each list holds every element, in an order the
     * engine chooses, shrinking toward the original order.
     *
     * @param elements the elements to permute
     * @param <T> the element type
     * @return a permutation generator
     */
    @SafeVarargs
    public static <T> PrintableGenerator<List<T>> permutations(T... elements) {
        return permutations(List.of(elements));
    }

    /**
     * Generates subsequences of {@code elements}: lists of some of the elements, each used at most
     * once, in their original order, shrinking toward fewer elements taken from earlier in the list.
     * Narrow the length with the fluent methods on {@link SubsequenceGenerator}; it is capped at the
     * number of elements.
     *
     * @param elements the elements to pick from
     * @param <T> the element type
     * @return a subsequence generator
     */
    public static <T> SubsequenceGenerator<T> subsequences(List<T> elements) {
        return new SubsequenceGenerator<>(elements, 0, Abi.UNBOUNDED);
    }

    /**
     * Generates subsequences of {@code elements}: lists of some of the elements, each used at most
     * once, in their original order, shrinking toward fewer elements taken from earlier in the list.
     * Narrow the length with the fluent methods on {@link SubsequenceGenerator}; it is capped at the
     * number of elements.
     *
     * @param elements the elements to pick from
     * @param <T> the element type
     * @return a subsequence generator
     */
    @SafeVarargs
    public static <T> SubsequenceGenerator<T> subsequences(T... elements) {
        return subsequences(List.of(elements));
    }

    /**
     * Generates samples of {@code elements}: lists of elements chosen from it, with replacement
     * unless {@link SampleGenerator#withoutReplacement()} is called, shrinking toward fewer elements
     * taken from earlier in the list. Narrow the length with the fluent methods on {@link
     * SampleGenerator}.
     *
     * @param elements the elements to sample from
     * @param <T> the element type
     * @return a sample generator
     */
    public static <T> SampleGenerator<T> samples(List<T> elements) {
        return new SampleGenerator<>(elements, 0, Abi.UNBOUNDED, true);
    }

    /**
     * Generates samples of {@code elements}: lists of elements chosen from it, with replacement
     * unless {@link SampleGenerator#withoutReplacement()} is called, shrinking toward fewer elements
     * taken from earlier in the list. Narrow the length with the fluent methods on {@link
     * SampleGenerator}.
     *
     * @param elements the elements to sample from
     * @param <T> the element type
     * @return a sample generator
     */
    @SafeVarargs
    public static <T> SampleGenerator<T> samples(T... elements) {
        return samples(List.of(elements));
    }

    /**
     * Generates arrays of exactly {@code length} elements drawn from {@code element}, such as
     * {@code arrays(integers(), 3, Integer[]::new)}.
     *
     * @param element the element generator
     * @param length the array length
     * @param newArray creates an array of the given length
     * @param <T> the element type
     * @return an array generator
     */
    public static <T> PrintableGenerator<T[]> arrays(Generator<T> element, int length, IntFunction<T[]> newArray) {
        return new ArrayGenerator<>(element, length, newArray);
    }

    /**
     * Generates sets of distinct elements.
     *
     * @param element the element generator
     * @param <T> the element type
     * @return a set generator
     */
    public static <T> SetGenerator<T> sets(Generator<T> element) {
        return new SetGenerator<>(element, 0, Abi.UNBOUNDED);
    }

    /**
     * Generates maps from {@code keys} to {@code values}.
     *
     * @param keys the key generator
     * @param values the value generator
     * @param <K> the key type
     * @param <V> the value type
     * @return a map generator
     */
    public static <K, V> MapGenerator<K, V> maps(Generator<K> keys, Generator<V> values) {
        return new MapGenerator<>(keys, values, 0, Abi.UNBOUNDED);
    }

    /**
     * Generates a typed pair, drawing each element from its generator.
     *
     * @param a the first-element generator
     * @param b the second-element generator
     * @param <A> the first-element type
     * @param <B> the second-element type
     * @return a generator of {@link Tuple2}
     */
    @SuppressWarnings("unchecked")
    public static <A, B> PrintableGenerator<Tuple2<A, B>> tuples(Generator<A> a, Generator<B> b) {
        return new TupleGenerator<>("Tuple2", List.of(a, b), parts -> new Tuple2<>((A) parts.get(0), (B) parts.get(1)));
    }

    /**
     * Generates a typed triple, drawing each element from its generator.
     *
     * @param a the first-element generator
     * @param b the second-element generator
     * @param c the third-element generator
     * @param <A> the first-element type
     * @param <B> the second-element type
     * @param <C> the third-element type
     * @return a generator of {@link Tuple3}
     */
    @SuppressWarnings("unchecked")
    public static <A, B, C> PrintableGenerator<Tuple3<A, B, C>> tuples(Generator<A> a, Generator<B> b, Generator<C> c) {
        return new TupleGenerator<>(
                "Tuple3",
                List.of(a, b, c),
                parts -> new Tuple3<>((A) parts.get(0), (B) parts.get(1), (C) parts.get(2)));
    }

    /**
     * Generates a typed 4-tuple, drawing each element from its generator.
     *
     * @param a the first-element generator
     * @param b the second-element generator
     * @param c the third-element generator
     * @param d the fourth-element generator
     * @param <A> the first-element type
     * @param <B> the second-element type
     * @param <C> the third-element type
     * @param <D> the fourth-element type
     * @return a generator of {@link Tuple4}
     */
    @SuppressWarnings("unchecked")
    public static <A, B, C, D> PrintableGenerator<Tuple4<A, B, C, D>> tuples(
            Generator<A> a, Generator<B> b, Generator<C> c, Generator<D> d) {
        return new TupleGenerator<>(
                "Tuple4",
                List.of(a, b, c, d),
                parts -> new Tuple4<>((A) parts.get(0), (B) parts.get(1), (C) parts.get(2), (D) parts.get(3)));
    }

    /**
     * Generates a typed 5-tuple, drawing each element from its generator.
     *
     * @param a the first-element generator
     * @param b the second-element generator
     * @param c the third-element generator
     * @param d the fourth-element generator
     * @param e the fifth-element generator
     * @param <A> the first-element type
     * @param <B> the second-element type
     * @param <C> the third-element type
     * @param <D> the fourth-element type
     * @param <E> the fifth-element type
     * @return a generator of {@link Tuple5}
     */
    @SuppressWarnings("unchecked")
    public static <A, B, C, D, E> PrintableGenerator<Tuple5<A, B, C, D, E>> tuples(
            Generator<A> a, Generator<B> b, Generator<C> c, Generator<D> d, Generator<E> e) {
        return new TupleGenerator<>(
                "Tuple5",
                List.of(a, b, c, d, e),
                parts -> new Tuple5<>(
                        (A) parts.get(0), (B) parts.get(1), (C) parts.get(2), (D) parts.get(3), (E) parts.get(4)));
    }

    /**
     * Generates a typed 6-tuple, drawing each element from its generator.
     *
     * @param a the first-element generator
     * @param b the second-element generator
     * @param c the third-element generator
     * @param d the fourth-element generator
     * @param e the fifth-element generator
     * @param f the sixth-element generator
     * @param <A> the first-element type
     * @param <B> the second-element type
     * @param <C> the third-element type
     * @param <D> the fourth-element type
     * @param <E> the fifth-element type
     * @param <F> the sixth-element type
     * @return a generator of {@link Tuple6}
     */
    @SuppressWarnings("unchecked")
    public static <A, B, C, D, E, F> PrintableGenerator<Tuple6<A, B, C, D, E, F>> tuples(
            Generator<A> a, Generator<B> b, Generator<C> c, Generator<D> d, Generator<E> e, Generator<F> f) {
        return new TupleGenerator<>(
                "Tuple6",
                List.of(a, b, c, d, e, f),
                parts -> new Tuple6<>(
                        (A) parts.get(0), (B) parts.get(1), (C) parts.get(2), (D) parts.get(3), (E) parts.get(4), (F)
                                parts.get(5)));
    }

    /**
     * Generates a typed 7-tuple, drawing each element from its generator.
     *
     * @param a the first-element generator
     * @param b the second-element generator
     * @param c the third-element generator
     * @param d the fourth-element generator
     * @param e the fifth-element generator
     * @param f the sixth-element generator
     * @param g the seventh-element generator
     * @param <A> the first-element type
     * @param <B> the second-element type
     * @param <C> the third-element type
     * @param <D> the fourth-element type
     * @param <E> the fifth-element type
     * @param <F> the sixth-element type
     * @param <G> the seventh-element type
     * @return a generator of {@link Tuple7}
     */
    @SuppressWarnings("unchecked")
    public static <A, B, C, D, E, F, G> PrintableGenerator<Tuple7<A, B, C, D, E, F, G>> tuples(
            Generator<A> a,
            Generator<B> b,
            Generator<C> c,
            Generator<D> d,
            Generator<E> e,
            Generator<F> f,
            Generator<G> g) {
        return new TupleGenerator<>(
                "Tuple7",
                List.of(a, b, c, d, e, f, g),
                parts -> new Tuple7<>(
                        (A) parts.get(0),
                        (B) parts.get(1),
                        (C) parts.get(2),
                        (D) parts.get(3),
                        (E) parts.get(4),
                        (F) parts.get(5),
                        (G) parts.get(6)));
    }

    /**
     * Generates a typed 8-tuple, drawing each element from its generator.
     *
     * @param a the first-element generator
     * @param b the second-element generator
     * @param c the third-element generator
     * @param d the fourth-element generator
     * @param e the fifth-element generator
     * @param f the sixth-element generator
     * @param g the seventh-element generator
     * @param h the eighth-element generator
     * @param <A> the first-element type
     * @param <B> the second-element type
     * @param <C> the third-element type
     * @param <D> the fourth-element type
     * @param <E> the fifth-element type
     * @param <F> the sixth-element type
     * @param <G> the seventh-element type
     * @param <H> the eighth-element type
     * @return a generator of {@link Tuple8}
     */
    @SuppressWarnings("unchecked")
    public static <A, B, C, D, E, F, G, H> PrintableGenerator<Tuple8<A, B, C, D, E, F, G, H>> tuples(
            Generator<A> a,
            Generator<B> b,
            Generator<C> c,
            Generator<D> d,
            Generator<E> e,
            Generator<F> f,
            Generator<G> g,
            Generator<H> h) {
        return new TupleGenerator<>(
                "Tuple8",
                List.of(a, b, c, d, e, f, g, h),
                parts -> new Tuple8<>(
                        (A) parts.get(0),
                        (B) parts.get(1),
                        (C) parts.get(2),
                        (D) parts.get(3),
                        (E) parts.get(4),
                        (F) parts.get(5),
                        (G) parts.get(6),
                        (H) parts.get(7)));
    }

    /**
     * Generates fixed-length heterogeneous tuples as {@code List<Object>}. This variadic form is the
     * fallback for arities above {@link Tuple8 eight}; for two to eight elements prefer the typed
     * {@code tuples} overloads, which return a {@code TupleN} record with statically-typed accessors.
     *
     * @param generators one generator per position
     * @return a tuple generator
     */
    public static PrintableGenerator<List<Object>> tuples(Generator<?>... generators) {
        return new TupleGenerator<>(List.of(generators), parts -> parts);
    }

    // --- imperative composition ---

    /**
     * Builds a value imperatively from multiple draws on the test case. It prints the value {@code
     * body} returns with {@link PrettyPrinter#repr}; the draws inside it are not printed.
     *
     * @param body draws from the test case and returns a value
     * @param <T> the value type
     * @return a composite generator
     */
    public static <T> PrintableGenerator<T> composite(Function<TestCase, T> body) {
        return new CompositeGenerator<>(body);
    }

    /**
     * Creates a forward reference for building self-recursive or mutually recursive generators. Pass
     * the returned {@link Deferred} into other generators, then call {@link Deferred#set} once with
     * the real implementation.
     *
     * @param <T> the value type
     * @return a deferred generator reference
     */
    public static <T> Deferred<T> deferred() {
        return new Deferred<>();
    }

    /**
     * Generates recursively defined data, such as trees or JSON documents. {@code base} generates
     * the leaves; {@code extend} builds one level of structure: given a generator of sub-values of
     * the same type, it returns a generator that combines some number of them into a compound
     * value. It is called afresh for each branch.
     *
     * <pre>{@code
     * Generator<Tree> trees = recursive(
     *         integers().map(Leaf::new),
     *         subtrees -> lists(subtrees).maxSize(3).map(Node::new));
     * }</pre>
     *
     * <p>Sizes range from a single leaf up to the limits set by {@link RecursiveGenerator#maxDepth}
     * and {@link RecursiveGenerator#maxLeaves}. For mutually recursive generators, use {@link
     * #deferred()}.
     *
     * @param base the leaf generator
     * @param extend builds a branch from a generator of sub-values
     * @param <T> the value type
     * @return a recursive generator
     */
    public static <T> RecursiveGenerator<T> recursive(
            Generator<T> base, Function<Generator<T>, ? extends Generator<T>> extend) {
        return new RecursiveGenerator<>(
                base, extend, RecursiveGenerator.DEFAULT_MAX_DEPTH, RecursiveGenerator.DEFAULT_MAX_LEAVES);
    }

    // --- type-directed derivation ---

    /**
     * Derive a generator for {@code type} by reflection.
     *
     * <p>Supports scalar types ({@code int}, {@code long}, {@code boolean}, {@code float}, {@code
     * double}, {@code String}, {@code byte[]}, {@link UUID}, {@link java.math.BigInteger}, and
     * their wrappers), {@link OptionalInt}, {@link OptionalLong}, {@link OptionalDouble}, the
     * {@code java.time} types {@code Duration}, {@code LocalDate}, {@code LocalTime}, {@code
     * LocalDateTime}, {@code OffsetDateTime}, {@code ZonedDateTime}, {@code ZoneOffset} and {@code
     * ZoneId}, enums, records (recursively), and {@code List}, {@code Set}, {@code Optional} and
     * {@code Map} of supported element types.
     *
     * @param type the type to derive a generator for
     * @param <T> the type
     * @return a generator producing instances of {@code type}
     */
    @SuppressWarnings("unchecked")
    public static <T> PrintableGenerator<T> forType(Class<T> type) {
        return (PrintableGenerator<T>) Derive.fromType(type);
    }

    /**
     * Begin deriving a generator for a record type, allowing per-component overrides via {@link
     * RecordGenerator#with}.
     *
     * @param type the record type
     * @param <T> the record type
     * @return a record generator
     */
    public static <T> RecordGenerator<T> records(Class<T> type) {
        return new RecordGenerator<>(type, java.util.Map.of());
    }

    // --- string-format generators ---

    /**
     * @return a generator of syntactically valid email addresses
     */
    public static PrintableGenerator<String> emails() {
        return new EmailGenerator();
    }

    /**
     * @return a generator of syntactically valid URLs
     */
    public static PrintableGenerator<String> urls() {
        return new UrlGenerator();
    }

    /**
     * @return a generator of syntactically valid domain names; see {@link DomainGenerator} for
     *     configuration capabilities
     */
    public static DomainGenerator domains() {
        return new DomainGenerator();
    }

    /**
     * @return a generator of IP address strings (a mix of IPv4 and IPv6 by default; restrict with
     *     {@link IpAddressGenerator#v4()} / {@link IpAddressGenerator#v6()})
     */
    public static IpAddressGenerator ipAddresses() {
        return new IpAddressGenerator(null);
    }

    /**
     * Generates {@link UUID} values; see {@link UuidGenerator} for configuration capabilities.
     *
     * @return a UUID generator
     */
    public static UuidGenerator uuids() {
        return new UuidGenerator();
    }

    /**
     * Generates {@link LocalDate} values.
     *
     * @return a date generator
     * @deprecated use {@link Temporals#dates()}
     */
    @Deprecated
    public static DateGenerator dates() {
        return Temporals.dates();
    }

    /**
     * Generates {@link LocalTime} values.
     *
     * @return a time generator
     * @deprecated use {@link Temporals#times()}
     */
    @Deprecated
    public static TimeGenerator times() {
        return Temporals.times();
    }

    /**
     * Generates {@link LocalDateTime} values.
     *
     * @return a datetime generator
     * @deprecated use {@link Temporals#datetimes()}
     */
    @Deprecated
    public static DateTimeGenerator datetimes() {
        return Temporals.datetimes();
    }

    /**
     * Generates {@link ZoneOffset} values.
     *
     * @return an offset generator
     * @deprecated use {@link Temporals#offsets()}
     */
    @Deprecated
    public static OffsetGenerator zoneOffsets() {
        return Temporals.offsets();
    }

    /**
     * Generates region {@link ZoneId} values.
     *
     * @return a zone generator
     * @deprecated use {@link Temporals#zones()}
     */
    @Deprecated
    public static ZoneGenerator zoneIds() {
        return Temporals.zones();
    }

    /**
     * Generates non-negative {@link Duration} values of up to {@code Long.MAX_VALUE} nanoseconds
     * (about 292 years), the range this method has always drawn from.
     *
     * @return a duration generator
     * @deprecated use {@link Temporals#durations()}, which draws from the whole signed range of
     *     {@link Duration} unless bounded
     */
    @Deprecated
    public static DurationGenerator durations() {
        return Temporals.durations().min(Duration.ZERO).max(Duration.ofNanos(Long.MAX_VALUE));
    }

    /**
     * Generates strings matching a (Python-compatible) regular expression. By default the entire
     * string matches the pattern; use {@link RegexGenerator#fullmatch(boolean) fullmatch(false)}
     * to generate strings that merely contain a match.
     *
     * @param pattern the regex pattern
     * @return a regex generator
     */
    public static RegexGenerator fromRegex(String pattern) {
        return new RegexGenerator(pattern, true);
    }

    /**
     * Generates strings matching a grammar written in the syntax of the <a
     * href="https://lark-parser.readthedocs.io/en/stable/grammar.html">Lark</a> parsing library,
     * starting from its {@code start} rule.
     *
     * <p>The whole grammar language is supported: rules, terminals with string and regex patterns
     * and priorities, {@code %import} (including Lark's bundled {@code common}, {@code python},
     * {@code unicode} and {@code lark} grammars), {@code %ignore}, {@code %declare}, {@code
     * %override}, {@code %extend} and templates. Generated strings are ones Lark's Earley parser
     * accepts for the grammar, with {@code %ignore}d terminals such as whitespace and comments
     * inserted wherever a lexer would skip them. A draw that cannot produce such a string after
     * several attempts rejects the test case, as a failed {@link TestCase#assume(boolean) assume}
     * does.
     *
     * <p>Strings range up to 8192 characters by default, biased toward the larger end; use {@link
     * LarkGenerator#maxSize(int)} and {@link LarkGenerator#maxDepth(int)} to keep them smaller.
     *
     * <pre>{@code
     * String grammar = """
     *     ?start: sum
     *     ?sum: product | sum "+" product
     *     ?product: atom | product "*" atom
     *     ?atom: NUMBER | "(" sum ")"
     *     %import common.NUMBER
     *     %import common.WS
     *     %ignore WS
     *     """;
     * String expression = tc.draw(fromLark(grammar).maxSize(200));
     * }</pre>
     *
     * @param grammar the grammar, in Lark's syntax
     * @return a grammar generator
     */
    public static LarkGenerator fromLark(String grammar) {
        return new LarkGenerator(grammar);
    }

    /**
     * Factory methods for the date and time generators, whose classes live in {@link
     * dev.hegel.generators.temporal}.
     *
     * <p>With {@code import static dev.hegel.Generators.*;} in scope, write {@code Temporals.dates()},
     * {@code Temporals.zonedDatetimes()} and so on. The generators of dates ({@link #dates()}, {@link
     * #datetimes()}, {@link #zonedDatetimes()} and {@link #instants()}) share one default range, the
     * years 1 to 9999.
     *
     * <p>The fluent methods of these generators can be called in any order: the same calls make the
     * same generator however they are ordered. A method throws an {@link IllegalArgumentException}
     * for an argument that is wrong by itself, and for the settings given so far when nothing set
     * afterwards could make them work together, such as a {@code min} after the {@code max} or a
     * zone name the given zone source lacks. A setting that was not given counts as its default
     * only at the generator's first draw: what conflicts with nothing but a default, such as a
     * {@code min} beyond the year 9999 with no {@code max}, fails that draw with an {@link
     * IllegalArgumentException} thrown in the test.
     */
    public static final class Temporals {
        private Temporals() {}

        /**
         * Generates {@link LocalDate} values spanning years 1 to 9999 by default, shrinking toward
         * 2000-01-01. Narrow the range with {@link DateGenerator#min} / {@link DateGenerator#max},
         * and restrict it to some days of the week or months with {@link DateGenerator#weekdays} /
         * {@link DateGenerator#months}.
         *
         * @return a date generator
         */
        public static DateGenerator dates() {
            return new DateGenerator();
        }

        /**
         * Generates {@link LocalTime} values across the whole day by default, at nanosecond
         * resolution, shrinking toward the lower bound. Narrow the range with {@link
         * TimeGenerator#min} / {@link TimeGenerator#max} and the resolution with {@link
         * TimeGenerator#precision}.
         *
         * @return a time generator
         */
        public static TimeGenerator times() {
            return new TimeGenerator();
        }

        /**
         * Generates {@link LocalDateTime} values spanning years 1 to 9999 by default, at nanosecond
         * resolution, shrinking toward 2000-01-01T00:00:00. Narrow the range with {@link
         * DateTimeGenerator#min} / {@link DateTimeGenerator#max} and the resolution with {@link
         * DateTimeGenerator#precision}. Call
         * {@link DateTimeGenerator#zones} to produce zone-aware {@link ZonedDateTime} values or
         * {@link DateTimeGenerator#offsets} for offset-aware {@link java.time.OffsetDateTime} values
         * instead.
         *
         * @return a datetime generator
         */
        public static DateTimeGenerator datetimes() {
            return new DateTimeGenerator();
        }

        /**
         * Generates {@link ZonedDateTime} values: a zone from {@link #zones()} and a wall-clock time
         * in it, in the years 1 to 9999 by default, with the daylight-saving transitions of the
         * zone targeted deliberately. Configure the zones and the {@link ZoneSource} they are drawn
         * from, the bounds (on the wall clock or the instant), the precision and what a repeated
         * wall time means with the fluent methods on {@link ZonedDateTimeGenerator}. The default
         * zone source is read when this method is called.
         *
         * @return a zoned-datetime generator
         */
        public static ZonedDateTimeGenerator zonedDatetimes() {
            return new ZonedDateTimeGenerator();
        }

        /**
         * Generates {@link Instant} values spanning years 1 to 9999 by default, at nanosecond
         * resolution, shrinking toward 2000-01-01T00:00:00Z. Set the range with {@link
         * InstantGenerator#min} / {@link InstantGenerator#max}, anywhere in the engine's range of
         * years {@code [-999999, 999999]}, and the resolution with {@link
         * InstantGenerator#precision}.
         *
         * @return an instant generator
         */
        public static InstantGenerator instants() {
            return new InstantGenerator();
        }

        /**
         * Generates {@link ZoneOffset} values (fixed UTC offsets), shrinking toward {@link
         * ZoneOffset#UTC}. Configure with the fluent methods on {@link OffsetGenerator}. Pair with
         * {@link DateTimeGenerator#offsets} to build offset-aware datetimes.
         *
         * @return an offset generator
         */
        public static OffsetGenerator offsets() {
            return new OffsetGenerator();
        }

        /**
         * Generates region {@link ZoneId} values: every zone of the default {@link ZoneSource} that
         * this JVM knows, shrinking toward {@code UTC}. The default source is {@link
         * ZoneSource#javaTime()}, this JVM's own zone rules; {@link
         * ZoneSource#setDefault(ZoneSource)} replaces it for the generators created afterwards
         * (with {@link ZoneSource#bundled()}, the engine's pinned IANA release, a saved failure
         * replays the same on every JVM), and {@link ZoneGenerator#source(ZoneSource)} for one
         * generator. The default is read when this method is called. Configure with the fluent
         * methods on {@link ZoneGenerator}. Pair with {@link #zonedDatetimes()} or {@link
         * DateTimeGenerator#zones} to build DST-aware datetimes.
         *
         * @return a zone generator
         */
        public static ZoneGenerator zones() {
            return new ZoneGenerator();
        }

        /**
         * Generates {@link Duration} values across the whole signed range {@link Duration}
         * represents, at nanosecond resolution, shrinking toward {@link Duration#ZERO}. Most of
         * that range is beyond what {@link Duration#toNanos()} and {@link Duration#toMillis()} can
         * return, so bound it when the code under test converts. Configure with the fluent methods
         * on {@link DurationGenerator}.
         *
         * @return a duration generator
         */
        public static DurationGenerator durations() {
            return new DurationGenerator();
        }

        /**
         * Generates {@link Period} values, calendar spans with years, months and days each anywhere
         * in the {@code int} range by default, shrinking toward {@link Period#ZERO}. Most such
         * periods overflow a date they are added to, so bound the units when they will be.
         * Configure with the fluent methods on {@link SpanGenerator}.
         *
         * @return a span generator
         */
        public static SpanGenerator spans() {
            return new SpanGenerator();
        }

        /**
         * The IANA release of the time zone database bundled in the engine, such as {@code
         * "2026a"}: the release {@link ZoneSource#bundled()} holds. It is not the release draws
         * use by default, which is this JVM's ({@link ZoneSource#javaTime()}); {@link
         * ZoneSource#version()} reports a source's own.
         *
         * @return the engine's time zone database version
         */
        public static String tzdbVersion() {
            return Engine.get().tzdbVersion();
        }
    }
}
