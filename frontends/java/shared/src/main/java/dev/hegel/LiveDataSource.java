package dev.hegel;

import dev.hegel.lowlevel.Abi;
import dev.hegel.lowlevel.Libhegel;
import java.lang.ref.Reference;
import java.math.BigInteger;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import java.util.function.Function;
import java.util.function.IntFunction;

/**
 * A {@link DataSource} backed by the real engine for one in-flight test case.
 *
 * <p>Once the engine returns {@code STOP_TEST} (or an assumption is rejected) the source is marked
 * {@code aborted}: value-producing primitives short-circuit by re-raising {@link StopTest} without
 * touching libhegel, and {@link #stopSpan} becomes a no-op so span-closing {@code finally} blocks
 * during unwinding do not call into a case that is already being torn down.
 */
final class LiveDataSource implements DataSource {
    private final Libhegel lib;
    private final long tc;
    /** The pools created anywhere in this test-case family, shared by the root and its clones. */
    private final List<Long> pools;
    /**
     * Whether the choice stream has been concluded, shared by the source and the blocks opened on
     * it (they draw from the same stream); a clone draws from its own stream and has its own.
     */
    private final boolean[] aborted;
    /**
     * Whether a recursive generator's attempt outgrew its leaf budget and is unwinding back to the
     * generator, shared like {@link #aborted}. Spans are left open meanwhile: {@code
     * hegel_recursion_retry} closes the attempt's spans itself, as discarded.
     */
    private final boolean[] unwinding;

    private boolean released;

    LiveDataSource(Libhegel lib, long tc) {
        this(lib, tc, new ArrayList<>(), new boolean[1], new boolean[1]);
    }

    private LiveDataSource(Libhegel lib, long tc, List<Long> pools, boolean[] aborted, boolean[] unwinding) {
        this.lib = lib;
        this.tc = tc;
        this.pools = pools;
        this.aborted = aborted;
        this.unwinding = unwinding;
    }

    @Override
    public boolean isAborted() {
        return aborted[0];
    }

    private void translate(int rc, String op) {
        switch (rc) {
            case Abi.OK:
                return;
            case Abi.E_STOP_TEST:
                aborted[0] = true;
                throw new StopTest();
            case Abi.E_ASSUME:
                aborted[0] = true;
                throw new AssumeRejected();
            case Abi.E_INVALID_ARG:
                IllegalArgumentException error = EngineAccess.argumentError(lib);
                if (tc == 0) {
                    throw error;
                }
                throw new InvalidArgument(error.getMessage(), error.getCause());
            case Abi.E_CONCURRENT_USE:
                throw new HegelException("hegel_" + op
                        + ": the test-case handle was used from two threads at once. In a concurrent"
                        + " state machine, draw only through the TestCase handed to the rule and share"
                        + " generated values through a ConcurrentPool.");
            default:
                throw new HegelException(
                        "hegel_" + op + " failed (rc=" + rc + "): " + nullToEmpty(lib.lastErrorMessage()));
        }
    }

    private static String nullToEmpty(String s) {
        return s == null ? "" : s;
    }

    private void checkLive() {
        checkNotReleased();
        if (aborted[0]) {
            throw new StopTest();
        }
    }

    private void checkNotReleased() {
        if (released) {
            throw new InvalidArgument("This TestCase belonged to a stateful rule that has ended and can no longer be"
                    + " used: draw through the TestCase the current rule was given.");
        }
    }

    @Override
    public boolean generateBoolean(double p) {
        checkLive();
        boolean[] out = new boolean[1];
        translate(lib.generateBoolean(tc, p, out), "generate_boolean");
        return out[0];
    }

    @Override
    public long generateInteger(long min, long max) {
        checkLive();
        long[] out = new long[1];
        translate(lib.generateInteger(tc, min, max, out), "generate_integer");
        return out[0];
    }

    @Override
    public BigInteger generateIntegerBig(BigInteger min, BigInteger max) {
        if (min.bitLength() < 64 && max.bitLength() < 64) {
            return BigInteger.valueOf(generateInteger(min.longValueExact(), max.longValueExact()));
        }
        checkLive();
        byte[][] out = new byte[1][];
        translate(lib.generateIntegerBig(tc, littleEndian(min), littleEndian(max), out), "generate_integer_big");
        byte[] value = out[0];
        byte[] bigEndian = new byte[Math.max(value.length, 1)];
        for (int i = 0; i < value.length; i++) {
            bigEndian[bigEndian.length - 1 - i] = value[i];
        }
        return new BigInteger(bigEndian);
    }

    /** {@code value}'s minimal two's-complement encoding, least significant byte first. */
    private static byte[] littleEndian(BigInteger value) {
        byte[] bigEndian = value.toByteArray();
        byte[] out = new byte[bigEndian.length];
        for (int i = 0; i < bigEndian.length; i++) {
            out[i] = bigEndian[bigEndian.length - 1 - i];
        }
        return out;
    }

    @Override
    public double generateFloat(
            int width,
            double min,
            double max,
            boolean allowNan,
            boolean allowInfinity,
            boolean excludeMin,
            boolean excludeMax,
            double smallestNonzeroMagnitude) {
        checkLive();
        double[] out = new double[1];
        translate(
                lib.generateFloat(
                        tc,
                        width,
                        min,
                        max,
                        allowNan,
                        allowInfinity,
                        excludeMin,
                        excludeMax,
                        smallestNonzeroMagnitude,
                        out),
                "generate_float");
        return out[0];
    }

    @Override
    public byte[] generateBytes(long minSize, long maxSize) {
        checkLive();
        byte[][] out = new byte[1][];
        translate(lib.generateBytes(tc, minSize, maxSize, out), "generate_bytes");
        return out[0];
    }

    @Override
    public String generateString(StringGeneratorHandle generator) {
        checkLive();
        String[] out = new String[1];
        try {
            translate(lib.generateString(tc, generator.handle, out), "generate_string");
        } finally {
            Reference.reachabilityFence(generator);
        }
        return out[0];
    }

    @Override
    public LocalDate generateDate(LocalDate min, LocalDate max, SpecHandle options) {
        checkLive();
        LocalDate[] out = new LocalDate[1];
        int rc = lib.generateDate(tc, min, max, options == null ? 0 : options.handle, out);
        Reference.reachabilityFence(options);
        translate(rc, "generate_date");
        return out[0];
    }

    @Override
    public LocalTime generateTime(LocalTime min, LocalTime max, int precision) {
        checkLive();
        LocalTime[] out = new LocalTime[1];
        translate(lib.generateTime(tc, min, max, precision, out), "generate_time");
        return out[0];
    }

    @Override
    public LocalDateTime generateDatetime(LocalDateTime min, LocalDateTime max, int precision) {
        checkLive();
        LocalDateTime[] out = new LocalDateTime[1];
        translate(lib.generateDatetime(tc, min, max, precision, out), "generate_datetime");
        return out[0];
    }

    @Override
    public Instant generateTimestamp(Instant min, Instant max, int precision) {
        checkLive();
        Instant[] out = new Instant[1];
        translate(lib.generateTimestamp(tc, min, max, precision, out), "generate_timestamp");
        return out[0];
    }

    @Override
    public int generateOffset(int minSeconds, int maxSeconds, int granularity) {
        checkLive();
        int[] seconds = new int[1];
        boolean[] known = new boolean[1];
        translate(
                lib.generateOffset(tc, minSeconds, maxSeconds, granularity, false, seconds, known), "generate_offset");
        return seconds[0];
    }

    @Override
    public Duration generateDuration(Duration min, Duration max, int precision) {
        checkLive();
        Duration[] out = new Duration[1];
        translate(lib.generateDuration(tc, min, max, precision, out), "generate_duration");
        return out[0];
    }

    @Override
    public void validateDate(LocalDate min, LocalDate max, SpecHandle options) {
        int rc = lib.validateDate(min, max, options == null ? 0 : options.handle);
        Reference.reachabilityFence(options);
        translate(rc, "validate_date");
    }

    @Override
    public void validateTime(LocalTime min, LocalTime max, int precision) {
        translate(lib.validateTime(min, max, precision), "validate_time");
    }

    @Override
    public void validateDatetime(LocalDateTime min, LocalDateTime max, int precision) {
        translate(lib.validateDatetime(min, max, precision), "validate_datetime");
    }

    @Override
    public void validateTimestamp(Instant min, Instant max, int precision) {
        translate(lib.validateTimestamp(min, max, precision), "validate_timestamp");
    }

    @Override
    public void validateOffset(int minSeconds, int maxSeconds, int granularity) {
        translate(lib.validateOffset(minSeconds, maxSeconds, granularity, false), "validate_offset");
    }

    @Override
    public void validateDuration(Duration min, Duration max, int precision) {
        translate(lib.validateDuration(min, max, precision), "validate_duration");
    }

    @Override
    public String generateTimezone(SpecHandle spec) {
        checkLive();
        String[] out = new String[1];
        int rc = lib.generateTimezone(tc, spec.handle, out);
        Reference.reachabilityFence(spec);
        translate(rc, "generate_timezone");
        return out[0];
    }

    @Override
    public Libhegel.ZonedDatetime generateZonedDatetime(SpecHandle tzSpec, SpecHandle zonedSpec) {
        checkLive();
        Libhegel.ZonedDatetime[] out = new Libhegel.ZonedDatetime[1];
        int rc = lib.generateZonedDatetime(tc, tzSpec.handle, zonedSpec.handle, out);
        Reference.reachabilityFence(tzSpec);
        Reference.reachabilityFence(zonedSpec);
        translate(rc, "generate_zoned_datetime");
        return out[0];
    }

    @Override
    public Libhegel.ZonedDatetime generateZonedDatetimeForZone(long source, String name, SpecHandle zonedSpec) {
        checkLive();
        Libhegel.ZonedDatetime[] out = new Libhegel.ZonedDatetime[1];
        int rc = lib.generateZonedDatetimeForZone(tc, source, name, zonedSpec.handle, out);
        Reference.reachabilityFence(zonedSpec);
        translate(rc, "generate_zoned_datetime_for_zone");
        return out[0];
    }

    @Override
    public long[] generateSpan(SpecHandle spec) {
        checkLive();
        long[] out = new long[10];
        int rc = lib.generateSpan(tc, spec.handle, out);
        Reference.reachabilityFence(spec);
        translate(rc, "generate_span");
        return out;
    }

    /** Report a failed setter or validation of a spec being built, then free the spec: freeing clears the message. */
    private void configure(long handle, SpecHandle.Freer freer, int rc, String op) {
        try {
            translate(rc, op);
        } catch (RuntimeException e) {
            freer.free(lib, handle);
            throw e;
        }
    }

    @Override
    public SpecHandle dateOptions(int weekdayMask, int monthMask) {
        checkLive();
        long[] out = new long[1];
        translate(lib.dateOptionsNew(out), "date_options_new");
        SpecHandle.Freer freer = Libhegel::dateOptionsFree;
        if (weekdayMask != 0) {
            configure(out[0], freer, lib.dateOptionsSetWeekdays(out[0], weekdayMask), "date_options_set_weekdays");
        }
        if (monthMask != 0) {
            configure(out[0], freer, lib.dateOptionsSetMonths(out[0], monthMask), "date_options_set_months");
        }
        return new SpecHandle(lib, out[0], freer);
    }

    @Override
    public SpecHandle timezoneSpec(List<String> names, boolean links, boolean legacy, long source) {
        checkLive();
        long[] out = new long[1];
        translate(lib.timezoneSpecNew(out), "timezone_spec_new");
        SpecHandle.Freer freer = Libhegel::timezoneSpecFree;
        configure(out[0], freer, lib.timezoneSpecSetSource(out[0], source), "timezone_spec_set_source");
        if (names != null) {
            configure(out[0], freer, lib.timezoneSpecSetNames(out[0], names), "timezone_spec_set_names");
        }
        lib.timezoneSpecSetLinks(out[0], links);
        lib.timezoneSpecSetLegacy(out[0], legacy);
        configure(out[0], freer, lib.timezoneSpecValidate(out[0]), "timezone_spec_validate");
        return new SpecHandle(lib, out[0], freer);
    }

    @Override
    public SpecHandle zonedSpec(
            LocalDateTime civilMin,
            LocalDateTime civilMax,
            Instant instantMin,
            Instant instantMax,
            int precision,
            int imaginary,
            int ambiguous) {
        checkLive();
        long[] out = new long[1];
        translate(lib.zonedSpecNew(out), "zoned_spec_new");
        long spec = out[0];
        SpecHandle.Freer freer = Libhegel::zonedSpecFree;
        configure(spec, freer, lib.zonedSpecSetPrecision(spec, precision), "zoned_spec_set_precision");
        if (civilMin != null) {
            configure(
                    spec, freer, lib.zonedSpecSetCivilBounds(spec, civilMin, civilMax), "zoned_spec_set_civil_bounds");
        }
        if (instantMin != null) {
            configure(
                    spec,
                    freer,
                    lib.zonedSpecSetInstantBounds(spec, instantMin, instantMax),
                    "zoned_spec_set_instant_bounds");
        }
        configure(spec, freer, lib.zonedSpecSetImaginary(spec, imaginary), "zoned_spec_set_imaginary");
        configure(spec, freer, lib.zonedSpecSetAmbiguous(spec, ambiguous), "zoned_spec_set_ambiguous");
        configure(spec, freer, lib.zonedSpecValidate(spec), "zoned_spec_validate");
        return new SpecHandle(lib, spec, freer);
    }

    @Override
    public SpecHandle spanSpec(int[] units, long[] mins, long[] maxs, int sign) {
        checkLive();
        long[] out = new long[1];
        translate(lib.spanSpecNew(out), "span_spec_new");
        long spec = out[0];
        SpecHandle.Freer freer = Libhegel::spanSpecFree;
        configure(spec, freer, lib.spanSpecSetSign(spec, sign), "span_spec_set_sign");
        for (int i = 0; i < units.length; i++) {
            configure(
                    spec,
                    freer,
                    lib.spanSpecSetUnitBounds(spec, units[i], mins[i], maxs[i]),
                    "span_spec_set_unit_bounds");
        }
        configure(spec, freer, lib.spanSpecValidate(spec), "span_spec_validate");
        return new SpecHandle(lib, spec, freer);
    }

    @Override
    public boolean ownsSpec(SpecHandle spec) {
        return spec.lib == lib;
    }

    @Override
    public Libhegel.TimezoneInfo timezoneInfo(long source, String name) {
        Libhegel.TimezoneInfo[] out = new Libhegel.TimezoneInfo[1];
        translate(lib.timezoneInfo(source, name, out), "timezone_info_in");
        return out[0];
    }

    @Override
    public Libhegel binding() {
        return lib;
    }

    @Override
    public UUID generateUuid(Integer version) {
        checkLive();
        byte[] bytes = new byte[16];
        translate(lib.generateUuid(tc, version == null ? 0 : version, version != null, bytes), "generate_uuid");
        long msb = 0;
        long lsb = 0;
        for (int i = 0; i < 8; i++) {
            msb = (msb << 8) | (bytes[i] & 0xffL);
            lsb = (lsb << 8) | (bytes[i + 8] & 0xffL);
        }
        return new UUID(msb, lsb);
    }

    @Override
    public byte[] generateIpv4() {
        checkLive();
        byte[] bytes = new byte[4];
        translate(lib.generateIpv4(tc, bytes), "generate_ipv4");
        return bytes;
    }

    @Override
    public byte[] generateIpv6() {
        checkLive();
        byte[] bytes = new byte[16];
        translate(lib.generateIpv6(tc, bytes), "generate_ipv6");
        return bytes;
    }

    @Override
    public StringGeneratorHandle textGenerator(
            long minSize,
            long maxSize,
            String codec,
            long minCodepoint,
            long maxCodepoint,
            List<String> categories,
            List<String> excludeCategories,
            String includeCharacters,
            String excludeCharacters) {
        checkLive();
        long[] out = new long[1];
        translate(
                lib.stringGeneratorText(
                        minSize,
                        maxSize,
                        codec,
                        minCodepoint,
                        maxCodepoint,
                        categories,
                        excludeCategories,
                        includeCharacters,
                        excludeCharacters,
                        out),
                "string_generator_text");
        return new StringGeneratorHandle(lib, out[0]);
    }

    @Override
    public StringGeneratorHandle regexGenerator(String pattern, boolean fullmatch, StringGeneratorHandle alphabet) {
        checkLive();
        long[] out = new long[1];
        try {
            translate(
                    lib.stringGeneratorRegex(pattern, fullmatch, alphabet == null ? 0 : alphabet.handle, out),
                    "string_generator_regex");
        } finally {
            Reference.reachabilityFence(alphabet);
        }
        return new StringGeneratorHandle(lib, out[0]);
    }

    @Override
    public StringGeneratorHandle emailGenerator() {
        checkLive();
        long[] out = new long[1];
        translate(lib.stringGeneratorEmail(out), "string_generator_email");
        return new StringGeneratorHandle(lib, out[0]);
    }

    @Override
    public StringGeneratorHandle urlGenerator() {
        checkLive();
        long[] out = new long[1];
        translate(lib.stringGeneratorUrl(out), "string_generator_url");
        return new StringGeneratorHandle(lib, out[0]);
    }

    @Override
    public StringGeneratorHandle domainGenerator(long maxLength) {
        checkLive();
        long[] out = new long[1];
        translate(lib.stringGeneratorDomain(maxLength, out), "string_generator_domain");
        return new StringGeneratorHandle(lib, out[0]);
    }

    @Override
    public boolean ownsStringGenerator(StringGeneratorHandle generator) {
        return generator.lib == lib;
    }

    @Override
    public GrammarHandle grammar(
            String text,
            String start,
            long maxSize,
            int maxDepth,
            StringGeneratorHandle alphabet,
            List<String> explicitNames,
            Function<String, String> files) {
        checkLive();
        long[] builder = new long[1];
        translate(lib.grammarBuilderNew(text, builder), "grammar_builder_new");
        try {
            String[] path = new String[1];
            for (long index = 0; ; index++) {
                int rc = lib.grammarBuilderFile(builder[0], index, path);
                if (rc == Abi.E_NOT_FOUND) {
                    break;
                }
                translate(rc, "grammar_builder_file");
                translate(
                        lib.grammarBuilderProvide(builder[0], index, files.apply(path[0])), "grammar_builder_provide");
            }
            long[] grammar = new long[1];
            translate(
                    lib.grammarNew(
                            builder[0],
                            start,
                            maxSize,
                            maxDepth,
                            alphabet == null ? 0 : alphabet.handle,
                            explicitNames,
                            grammar),
                    "grammar_new");
            return new GrammarHandle(lib, grammar[0]);
        } finally {
            lib.grammarBuilderFree(builder[0]);
            Reference.reachabilityFence(alphabet);
        }
    }

    @Override
    public String generateGrammar(GrammarHandle grammar, IntFunction<String> terminal) {
        checkLive();
        long draw = lib.grammarDrawNew(grammar.handle, 0);
        try {
            long[] index = new long[1];
            int rc;
            while ((rc = lib.grammarDrawNext(tc, draw, index)) == Abi.OK) {
                String value = terminal.apply((int) index[0]);
                translate(lib.grammarDrawProvide(draw, value), "grammar_draw_provide");
            }
            translate(rc == Abi.E_NOT_FOUND ? Abi.OK : rc, "grammar_draw_next");
            String[] out = new String[1];
            translate(lib.grammarDrawResult(draw, out), "grammar_draw_result");
            return out[0];
        } finally {
            lib.grammarDrawFree(draw);
            Reference.reachabilityFence(grammar);
        }
    }

    @Override
    public boolean ownsGrammar(GrammarHandle grammar) {
        return grammar.lib == lib;
    }

    @Override
    public void startSpan(long label) {
        checkLive();
        translate(lib.startSpan(tc, label), "start_span");
    }

    @Override
    public void stopSpan(boolean discard) {
        if (aborted[0] || unwinding[0]) {
            return;
        }
        translate(lib.stopSpan(tc, discard), "stop_span");
    }

    @Override
    public long newCollection(long minSize, long maxSize) {
        checkLive();
        long[] id = new long[1];
        translate(lib.newCollection(tc, minSize, maxSize, id), "new_collection");
        return id[0];
    }

    @Override
    public boolean collectionMore(long id) {
        checkLive();
        boolean[] more = new boolean[1];
        translate(lib.collectionMore(tc, id, more), "collection_more");
        return more[0];
    }

    @Override
    public void collectionReject(long id, String why) {
        checkLive();
        translate(lib.collectionReject(tc, id, why), "collection_reject");
    }

    @Override
    public void collectionFree(long id) {
        lib.collectionFree(id);
    }

    @Override
    public long newRepeat() {
        checkLive();
        long[] id = new long[1];
        translate(lib.newRepeat(tc, id), "new_repeat");
        return id[0];
    }

    @Override
    public boolean repeatMore(long id) {
        checkLive();
        boolean[] more = new boolean[1];
        translate(lib.repeatMore(tc, id, more), "repeat_more");
        return more[0];
    }

    @Override
    public void repeatFailed(long id) {
        checkLive();
        translate(lib.repeatFailed(tc, id), "repeat_failed");
    }

    @Override
    public void repeatFree(long id) {
        lib.repeatFree(id);
    }

    @Override
    public long newPool() {
        checkLive();
        long[] id = new long[1];
        translate(lib.newPool(tc, id), "new_pool");
        synchronized (pools) {
            pools.add(id[0]);
        }
        return id[0];
    }

    @Override
    public void releasePools() {
        synchronized (pools) {
            for (long pool : pools) {
                lib.poolFree(pool);
            }
            pools.clear();
        }
    }

    @Override
    public void releaseThreadContext() {
        lib.releaseThreadContext();
    }

    @Override
    public long poolAdd(long poolId) {
        checkLive();
        long[] id = new long[1];
        translate(lib.poolAdd(tc, poolId, id), "pool_add");
        return id[0];
    }

    @Override
    public long poolGenerate(long poolId, boolean consume) {
        checkLive();
        long[] id = new long[1];
        translate(lib.poolGenerate(tc, poolId, consume, id), "pool_generate");
        return id[0];
    }

    @Override
    public void poolRestore(long poolId, long variableId) {
        if (aborted[0]) {
            return;
        }
        translate(lib.poolRestore(tc, poolId, variableId), "pool_restore");
    }

    @Override
    public long newRecursion(long maxDepth, long maxLeaves) {
        checkLive();
        long[] recursion = new long[1];
        translate(lib.newRecursion(tc, maxDepth, maxLeaves, recursion), "new_recursion");
        return recursion[0];
    }

    @Override
    public boolean recursionBranch(long recursion, long depth) {
        checkLive();
        boolean[] branch = new boolean[1];
        translate(lib.recursionBranch(tc, recursion, depth, branch), "recursion_branch");
        return branch[0];
    }

    @Override
    public boolean recursionLeaf(long recursion) {
        checkLive();
        int rc = lib.recursionLeaf(tc, recursion);
        if (rc == Abi.E_RETRY) {
            unwinding[0] = true;
            return false;
        }
        translate(rc, "recursion_leaf");
        return true;
    }

    @Override
    public void recursionRetry(long recursion) {
        unwinding[0] = false;
        checkLive();
        translate(lib.recursionRetry(tc, recursion), "recursion_retry");
    }

    @Override
    public boolean recursionFinish(long recursion) {
        checkLive();
        int rc = lib.recursionFinish(tc, recursion);
        if (rc == Abi.E_RETRY) {
            return false;
        }
        translate(rc, "recursion_finish");
        return true;
    }

    @Override
    public void recursionFree(long recursion) {
        lib.recursionFree(recursion);
    }

    @Override
    public long newStateMachine(long minConcurrency, long maxConcurrency, int stepCount) {
        checkLive();
        long[] id = new long[1];
        translate(lib.newStateMachine(tc, minConcurrency, maxConcurrency, stepCount, id), "new_state_machine");
        return id[0];
    }

    @Override
    public void stateMachineAddRule(long stateMachineId, String name, double weight, long[] groups) {
        checkLive();
        translate(lib.stateMachineAddRule(tc, stateMachineId, name, weight, groups), "state_machine_add_rule");
    }

    @Override
    public void stateMachineAddInvariant(long stateMachineId, String name, boolean alwaysCheck) {
        checkLive();
        translate(lib.stateMachineAddInvariant(tc, stateMachineId, name, alwaysCheck), "state_machine_add_invariant");
    }

    @Override
    public int stateMachineStart(long stateMachineId) {
        checkLive();
        long[] concurrency = new long[1];
        translate(lib.stateMachineStart(tc, stateMachineId, concurrency), "state_machine_start");
        return (int) concurrency[0];
    }

    @Override
    public long stateMachineNextGroup(long stateMachineId, long[] outConcurrency) {
        checkLive();
        long[] group = new long[1];
        translate(lib.stateMachineNextGroup(tc, stateMachineId, group, outConcurrency), "state_machine_next_group");
        return group[0];
    }

    @Override
    public long stateMachineNextRule(long stateMachineId, long workerIndex) {
        checkLive();
        long[] index = new long[1];
        translate(lib.stateMachineNextRule(tc, stateMachineId, workerIndex, index), "state_machine_next_rule");
        return index[0];
    }

    @Override
    public void stateMachineRuleRejected(long stateMachineId, long workerIndex) {
        checkLive();
        translate(lib.stateMachineRuleRejected(tc, stateMachineId, workerIndex), "state_machine_rule_rejected");
    }

    @Override
    public DataSource clone() {
        checkLive();
        // Cloning consumes a choice position, so it is a draw: on a replay of a shorter sequence
        // it reports STOP_TEST like any other draw, and the case is an overrun.
        long[] clone = new long[1];
        translate(lib.testCaseClone(tc, clone), "test_case_clone");
        return new LiveDataSource(lib, clone[0], pools, new boolean[1], new boolean[1]);
    }

    @Override
    public void setWorker(long workerIndex) {
        checkNotReleased();
        lib.testCaseSetWorker(tc, workerIndex);
    }

    @Override
    public DataSource block(long indent) {
        long[] block = new long[1];
        translate(lib.testCaseBlock(tc, indent, block), "test_case_block");
        return new LiveDataSource(lib, block[0], pools, aborted, unwinding);
    }

    @Override
    public void note(String message) {
        checkNotReleased();
        int rc = lib.note(tc, message);
        if (rc != Abi.E_INVALID_HANDLE) {
            translate(rc, "note");
        }
    }

    @Override
    public PrettyPrinter printer(PrettyPrinter.Regions regions) {
        checkNotReleased();
        long[] printer = new long[1];
        translate(lib.testCasePrinter(tc, printer), "test_case_printer");
        return new PrettyPrinter(lib, printer[0], regions);
    }

    @Override
    public void release() {
        released = true;
        lib.testCaseFree(tc);
    }

    @Override
    public boolean stateMachineShouldCheckInvariant(long stateMachineId, long invariantIndex) {
        checkLive();
        boolean[] check = new boolean[1];
        translate(
                lib.stateMachineShouldCheckInvariant(tc, stateMachineId, invariantIndex, check),
                "state_machine_should_check_invariant");
        return check[0];
    }

    @Override
    public void stateMachineFree(long stateMachineId) {
        // Not gated on `aborted`: the handle outlives the case and must be released exactly once.
        lib.stateMachineFree(stateMachineId);
    }

    @Override
    public void pauseFaults() {
        checkLive();
        translate(lib.pauseFaults(tc), "pause_faults");
    }

    @Override
    public void unpauseFaults() {
        if (aborted[0]) {
            return;
        }
        translate(lib.unpauseFaults(tc), "unpause_faults");
    }

    @Override
    public void target(double value, String label) {
        checkLive();
        translate(lib.target(tc, value, label), "target");
    }

    @Override
    public void event(String label) {
        checkLive();
        translate(lib.event(tc, label), "event");
    }

    @Override
    public void eventValue(String label, double value) {
        checkLive();
        translate(lib.eventValue(tc, value, label), "event_value");
    }
}
