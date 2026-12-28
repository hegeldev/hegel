package dev.hegel;

import com.sun.jna.Callback;
import com.sun.jna.Library;
import com.sun.jna.Memory;
import com.sun.jna.Native;
import com.sun.jna.Pointer;
import com.sun.jna.Structure;
import com.sun.jna.ptr.ByteByReference;
import com.sun.jna.ptr.DoubleByReference;
import com.sun.jna.ptr.IntByReference;
import com.sun.jna.ptr.LongByReference;
import com.sun.jna.ptr.PointerByReference;
import dev.hegel.lowlevel.Abi;
import dev.hegel.lowlevel.Libhegel;
import java.lang.ref.Cleaner;
import java.lang.ref.Reference;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.time.Duration;
import java.time.Instant;
import java.time.LocalDate;
import java.time.LocalDateTime;
import java.time.LocalTime;
import java.util.List;
import java.util.Map;
import java.util.OptionalLong;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Consumer;

/**
 * The real libhegel binding, driving the C ABI over JNA (Java Native Access), for JVMs without the
 * Foreign Function and Memory API (Java 17+; the {@code hegel} artifact binds via FFM on 22+).
 *
 * <p>Every fallible call takes a {@code hegel_context_t*} as its first argument, on which libhegel
 * records the diagnostic of a failed call. A context must not be shared between threads, so each
 * thread lazily creates its own; {@link #lastErrorMessage()} reads the current thread's context,
 * which is what the failing call just wrote. A thread's context is freed when the thread releases
 * it with {@link #releaseThreadContext()} or, failing that, once the thread has ended and been
 * garbage-collected, so a thread that draws and exits never leaks it.
 */
final class JnaLibhegel implements Libhegel {
    // hegel_run_start registers the output callback with the engine until hegel_run_free, so a
    // strong reference is held per run (JNA frees the native thunk when the Callback is collected).
    private final Map<Long, OutputCallback> runCallbacks = new ConcurrentHashMap<>();

    // hegel_test_case_from_blob's callback must stay valid until the test case completes, so it is
    // held per handle until testCaseFree.
    private final Map<Long, OutputCallback> blobCaseCallbacks = new ConcurrentHashMap<>();

    // hegel_zone_source_set_loader keeps the loader callback until the engine drops the loader and
    // calls the release hook with the loader's key as user_data, so a strong reference is held per
    // loader until then (JNA frees the native thunk when the Callback is collected). The release
    // hook itself is one callback held for the life of the binding.
    private final Map<Long, LoaderCallback> loaders = new ConcurrentHashMap<>();
    private final AtomicLong loaderKeys = new AtomicLong();
    private final LoaderRelease releaseLoader = new LoaderRelease();

    // hegel_run_set_observability_callback keeps the run's record callback until it is replaced or
    // the run is freed, so a strong reference is held per run.
    private final Map<Long, OutputCallback> runObservers = new ConcurrentHashMap<>();

    // hegel_add_observability_callback keeps a listener until the engine drops the registration
    // and calls the release hook with the listener's key as user_data. Every registration shares
    // the two callbacks below, which are held for the life of the binding.
    private final Map<Long, ObserverState> observers = new ConcurrentHashMap<>();
    private final AtomicLong observerKeys = new AtomicLong();
    private final Observe observe = new Observe();
    private final ObserverRelease releaseObserver = new ObserverRelease();

    private record ObserverState(ObservationListener listener, Runnable release) {}

    private final HegelNative lib;
    private static final Cleaner CONTEXTS = Cleaner.create();

    private final ThreadLocal<ThreadContext> context;
    private final AtomicInteger liveContexts = new AtomicInteger();

    /** A thread's error context, and the registration that frees it once the thread is gone. */
    private record ThreadContext(Pointer ctx, Cleaner.Cleanable cleanable) {}

    JnaLibhegel(Path libraryPath) {
        try {
            // Every string crosses as an explicit hegel_string_t (UTF-8 bytes plus length), so no
            // JNA String conversion is involved.
            this.lib = Native.load(libraryPath.toString(), HegelNative.class);
        } catch (UnsatisfiedLinkError e) {
            throw new HegelException("Failed to open libhegel at " + libraryPath + ": " + e.getMessage());
        }
        this.context = new ThreadLocal<>();
    }

    interface HegelNative extends Library {
        Pointer hegel_context_new();

        int hegel_context_free(Pointer ctx);

        HegelString.ByValue hegel_context_last_error(Pointer ctx);

        int hegel_settings_new(Pointer ctx, PointerByReference out);

        int hegel_settings_free(Pointer ctx, Pointer s);

        int hegel_settings_new_for_profile(Pointer ctx, HegelString.ByValue name, PointerByReference out);

        int hegel_settings_register_profile(Pointer ctx, HegelString.ByValue name, Pointer s);

        int hegel_set_default_profile(Pointer ctx, HegelString.ByValue name);

        int hegel_settings_set_from_string(Pointer ctx, Pointer s, HegelString.ByValue key, HegelString.ByValue value);

        int hegel_settings_get_verbosity(Pointer ctx, Pointer s, IntByReference out);

        int hegel_settings_get_phases(Pointer ctx, Pointer s, IntByReference out);

        int hegel_settings_get_report_multiple_failures(Pointer ctx, Pointer s, ByteByReference out);

        int hegel_settings_get_seed(Pointer ctx, Pointer s, LongByReference outSeed, ByteByReference outHasSeed);

        int hegel_settings_get_derandomize(Pointer ctx, Pointer s, ByteByReference out);

        int hegel_settings_get_database(Pointer ctx, Pointer s, PointerByReference out);

        int hegel_settings_get_observability(Pointer ctx, Pointer s, PointerByReference out);

        int hegel_settings_get_observability_phases(Pointer ctx, Pointer s, IntByReference out);

        int hegel_settings_set_observability(Pointer ctx, Pointer s, HegelString observability);

        int hegel_settings_set_observability_phases(Pointer ctx, Pointer s, int mask);

        int hegel_run_set_observability_callback(Pointer ctx, Pointer run, OutputCallback callback, Pointer userData);

        int hegel_add_observability_callback(
                Pointer ctx,
                ObservabilityCallback callback,
                Pointer userData,
                byte allThreads,
                ObservabilityReleaseCallback release);

        int hegel_remove_observability_callback(Pointer ctx, ObservabilityCallback callback, Pointer userData);

        int hegel_settings_get_suppress_health_check(Pointer ctx, Pointer s, IntByReference out);

        int hegel_settings_get_stop_on_first_failure(Pointer ctx, Pointer s, ByteByReference out);

        int hegel_settings_get_show_statistics(Pointer ctx, Pointer s, ByteByReference out);

        int hegel_settings_get_unbounded_choices(Pointer ctx, Pointer s, ByteByReference out);

        int hegel_settings_get_backend(Pointer ctx, Pointer s, IntByReference out);

        int hegel_settings_set_stop_on_first_failure(Pointer ctx, Pointer s, byte yes);

        int hegel_settings_set_show_statistics(Pointer ctx, Pointer s, byte yes);

        int hegel_settings_set_unbounded_choices(Pointer ctx, Pointer s, byte yes);

        int hegel_settings_set_test_location(
                Pointer ctx,
                Pointer s,
                HegelString.ByValue file,
                int beginLine,
                HegelString.ByValue className,
                HegelString.ByValue function);

        int hegel_settings_set_backend(Pointer ctx, Pointer s, int backend);

        int hegel_settings_set_test_cases(Pointer ctx, Pointer s, long n);

        int hegel_settings_set_verbosity(Pointer ctx, Pointer s, int v);

        int hegel_settings_set_seed(Pointer ctx, Pointer s, long seed, byte hasSeed);

        int hegel_settings_set_derandomize(Pointer ctx, Pointer s, byte derandomize);

        int hegel_settings_set_report_multiple_failures(Pointer ctx, Pointer s, byte yes);

        // A Structure parameter crosses as a pointer to it (NULL for null): `const hegel_string_t *`.
        int hegel_settings_set_database(Pointer ctx, Pointer s, HegelString path);

        int hegel_settings_set_database_key(Pointer ctx, Pointer s, HegelString key);

        int hegel_settings_set_phases(Pointer ctx, Pointer s, int mask);

        int hegel_settings_set_suppress_health_check(Pointer ctx, Pointer s, int mask);

        int hegel_settings_set_print_blob(Pointer ctx, Pointer s, byte yes);

        int hegel_settings_get_test_cases(Pointer ctx, Pointer s, LongByReference out);

        int hegel_settings_get_print_blob(Pointer ctx, Pointer s, ByteByReference out);

        int hegel_settings_set_nondeterminism_strictness(Pointer ctx, Pointer s, int strictness);

        int hegel_settings_get_nondeterminism_strictness(Pointer ctx, Pointer s, IntByReference out);

        int hegel_run_start(
                Pointer ctx, Pointer settings, OutputCallback callback, Pointer userData, PointerByReference out);

        int hegel_run_start_blob(
                Pointer ctx,
                Pointer settings,
                HegelString.ByValue blob,
                OutputCallback callback,
                Pointer userData,
                PointerByReference out);

        int hegel_next_test_case(Pointer ctx, Pointer run, PointerByReference out);

        int hegel_run_result(Pointer ctx, Pointer run, PointerByReference out);

        int hegel_run_result_free(Pointer ctx, Pointer result);

        int hegel_run_free(Pointer ctx, Pointer run);

        int hegel_test_case_from_blob(
                Pointer ctx,
                Pointer settings,
                HegelString.ByValue blob,
                OutputCallback callback,
                Pointer userData,
                PointerByReference out);

        int hegel_test_case_free(Pointer ctx, Pointer tc);

        int hegel_test_case_wants_output(Pointer ctx, Pointer tc, ByteByReference out);

        int hegel_test_case_wants_detail(Pointer ctx, Pointer tc, ByteByReference out);

        int hegel_test_case_wants_observation(Pointer ctx, Pointer tc, ByteByReference out);

        int hegel_test_case_set_observation_data(Pointer ctx, Pointer tc, HegelString.ByValue arguments);

        int hegel_test_case_set_observation_metadata(Pointer ctx, Pointer tc, HegelString.ByValue metadata);

        OutputCallback hegel_output_stderr_callback();

        int hegel_test_case_clone(Pointer ctx, Pointer tc, PointerByReference out);

        int hegel_test_case_set_worker(Pointer ctx, Pointer tc, long workerIndex);

        int hegel_test_case_block(Pointer ctx, Pointer tc, long indent, PointerByReference out);

        int hegel_note(Pointer ctx, Pointer tc, HegelString.ByValue text);

        int hegel_test_case_printer(Pointer ctx, Pointer tc, Pointer options, PointerByReference out);

        int hegel_printer_new(Pointer ctx, Pointer options, PointerByReference out);

        int hegel_printer_free(Pointer ctx, Pointer printer);

        int hegel_printer_text(Pointer ctx, Pointer printer, HegelString.ByValue text);

        int hegel_printer_breakable(Pointer ctx, Pointer printer, HegelString.ByValue sep);

        int hegel_printer_hard_break(Pointer ctx, Pointer printer);

        int hegel_printer_begin_group(Pointer ctx, Pointer printer, long indent, HegelString.ByValue open);

        int hegel_printer_end_group(Pointer ctx, Pointer printer, HegelString.ByValue close);

        int hegel_printer_reflow(Pointer ctx, Pointer printer, Pointer options, HegelString.ByValue text);

        int hegel_printer_begin_speculative(Pointer ctx, Pointer printer);

        int hegel_printer_commit_speculative(Pointer ctx, Pointer printer);

        int hegel_printer_abort_speculative(Pointer ctx, Pointer printer);

        int hegel_printer_resolve(Pointer ctx, Pointer printer);

        int hegel_printer_value(Pointer ctx, Pointer printer, HegelString out);

        int hegel_printer_value_result_free(Pointer ctx, HegelString result);

        int hegel_printer_options_new(Pointer ctx, PointerByReference out);

        int hegel_printer_options_set_max_width(Pointer ctx, Pointer options, long maxWidth);

        int hegel_printer_options_free(Pointer ctx, Pointer options);

        int hegel_printer_if_break(Pointer ctx, Pointer printer, HegelString.ByValue text);

        int hegel_printer_comment(Pointer ctx, Pointer printer, HegelString.ByValue text);

        int hegel_printer_shift_indent(Pointer ctx, Pointer printer, long delta);

        int hegel_printer_deferred(Pointer ctx, Pointer printer, PointerByReference out);

        int hegel_printer_is_live(Pointer ctx, Pointer printer, ByteByReference out);

        int hegel_generate_boolean(Pointer ctx, Pointer tc, double p, byte forced, byte hasForced, ByteByReference out);

        int hegel_generate_integer(Pointer ctx, Pointer tc, long min, long max, LongByReference out);

        int hegel_generate_integer_big(
                Pointer ctx,
                Pointer tc,
                Pointer min,
                long minLen,
                Pointer max,
                long maxLen,
                Pointer out,
                long outCap,
                LongByReference outLen);

        int hegel_generate_float(
                Pointer ctx,
                Pointer tc,
                int width,
                double min,
                double max,
                byte allowNan,
                byte allowInfinity,
                byte excludeMin,
                byte excludeMax,
                double smallestNonzeroMagnitude,
                DoubleByReference out);

        int hegel_generate_bytes(Pointer ctx, Pointer tc, long minSize, long maxSize, HegelString out);

        int hegel_generate_bytes_result_free(Pointer ctx, HegelString result);

        int hegel_generate_string(Pointer ctx, Pointer tc, Pointer generator, HegelString out);

        int hegel_owned_string_free(Pointer ctx, HegelString result);

        int hegel_generate_date(
                Pointer ctx, Pointer tc, HegelDate.ByValue min, HegelDate.ByValue max, Pointer options, HegelDate out);

        int hegel_generate_time(
                Pointer ctx, Pointer tc, HegelTime.ByValue min, HegelTime.ByValue max, int precision, HegelTime out);

        int hegel_generate_datetime(
                Pointer ctx,
                Pointer tc,
                HegelDatetime.ByValue min,
                HegelDatetime.ByValue max,
                int precision,
                HegelDatetime out);

        int hegel_generate_timestamp(
                Pointer ctx,
                Pointer tc,
                HegelTimestamp.ByValue min,
                HegelTimestamp.ByValue max,
                int precision,
                HegelTimestamp out);

        int hegel_generate_offset(
                Pointer ctx,
                Pointer tc,
                int minSeconds,
                int maxSeconds,
                int granularity,
                byte allowUnknown,
                HegelOffset out);

        int hegel_generate_duration(
                Pointer ctx,
                Pointer tc,
                HegelDuration.ByValue min,
                HegelDuration.ByValue max,
                int precision,
                HegelDuration out);

        int hegel_validate_date(Pointer ctx, HegelDate.ByValue min, HegelDate.ByValue max, Pointer options);

        int hegel_validate_time(Pointer ctx, HegelTime.ByValue min, HegelTime.ByValue max, int precision);

        int hegel_validate_datetime(Pointer ctx, HegelDatetime.ByValue min, HegelDatetime.ByValue max, int precision);

        int hegel_validate_timestamp(
                Pointer ctx, HegelTimestamp.ByValue min, HegelTimestamp.ByValue max, int precision);

        int hegel_validate_offset(Pointer ctx, int minSeconds, int maxSeconds, int granularity, byte allowUnknown);

        int hegel_validate_duration(Pointer ctx, HegelDuration.ByValue min, HegelDuration.ByValue max, int precision);

        int hegel_generate_timezone(Pointer ctx, Pointer tc, Pointer spec, HegelString out);

        int hegel_generate_zoned_datetime(
                Pointer ctx,
                Pointer tc,
                Pointer tzSpec,
                Pointer zonedSpec,
                HegelZonedDatetime out,
                HegelString outZone);

        int hegel_generate_zoned_datetime_for_zone(
                Pointer ctx,
                Pointer tc,
                Pointer source,
                HegelString.ByValue name,
                Pointer zonedSpec,
                HegelZonedDatetime out);

        int hegel_generate_span(Pointer ctx, Pointer tc, Pointer spec, Pointer out);

        int hegel_date_options_new(Pointer ctx, PointerByReference out);

        int hegel_date_options_free(Pointer ctx, Pointer options);

        int hegel_date_options_set_weekdays(Pointer ctx, Pointer options, int mask);

        int hegel_date_options_set_months(Pointer ctx, Pointer options, int mask);

        int hegel_timezone_spec_new(Pointer ctx, PointerByReference out);

        int hegel_timezone_spec_free(Pointer ctx, Pointer spec);

        int hegel_timezone_spec_set_names(Pointer ctx, Pointer spec, Pointer names, long len);

        int hegel_timezone_spec_set_links(Pointer ctx, Pointer spec, byte links);

        int hegel_timezone_spec_set_legacy(Pointer ctx, Pointer spec, byte legacy);

        int hegel_timezone_spec_validate(Pointer ctx, Pointer spec);

        int hegel_zoned_spec_new(Pointer ctx, PointerByReference out);

        int hegel_zoned_spec_free(Pointer ctx, Pointer spec);

        int hegel_zoned_spec_set_civil_bounds(
                Pointer ctx, Pointer spec, HegelDatetime.ByValue min, HegelDatetime.ByValue max);

        int hegel_zoned_spec_set_instant_bounds(
                Pointer ctx, Pointer spec, HegelTimestamp.ByValue min, HegelTimestamp.ByValue max);

        int hegel_zoned_spec_set_precision(Pointer ctx, Pointer spec, int precision);

        int hegel_zoned_spec_set_imaginary(Pointer ctx, Pointer spec, int imaginary);

        int hegel_zoned_spec_set_ambiguous(Pointer ctx, Pointer spec, int ambiguous);

        int hegel_zoned_spec_validate(Pointer ctx, Pointer spec);

        int hegel_span_spec_new(Pointer ctx, PointerByReference out);

        int hegel_span_spec_free(Pointer ctx, Pointer spec);

        int hegel_span_spec_set_unit_bounds(Pointer ctx, Pointer spec, int unit, long min, long max);

        int hegel_span_spec_set_sign(Pointer ctx, Pointer spec, int sign);

        int hegel_span_spec_validate(Pointer ctx, Pointer spec);

        int hegel_timezone_spec_set_source(Pointer ctx, Pointer spec, Pointer source);

        int hegel_timezone_info_in(Pointer ctx, Pointer source, HegelString.ByValue name, HegelTimezoneInfo out);

        int hegel_timezone_offset_at_in(
                Pointer ctx,
                Pointer source,
                HegelString.ByValue name,
                HegelTimestamp.ByValue timestamp,
                HegelTimezoneOffset out);

        int hegel_timezone_resolve_in(
                Pointer ctx,
                Pointer source,
                HegelString.ByValue name,
                HegelDatetime.ByValue civil,
                HegelTimezoneResolution out);

        int hegel_zone_source_new(Pointer ctx, PointerByReference out);

        int hegel_zone_source_bundled(Pointer ctx, PointerByReference out);

        int hegel_zone_source_free(Pointer ctx, Pointer source);

        int hegel_zone_source_add_tzif(Pointer ctx, Pointer source, HegelString.ByValue name, Pointer bytes, long len);

        int hegel_zone_source_add_zone(Pointer ctx, Pointer source, HegelString.ByValue name, HegelZoneData data);

        int hegel_zone_source_add_oracle(Pointer ctx, Pointer source, HegelString.ByValue name, HegelZoneOracle oracle);

        int hegel_zone_source_add_link(
                Pointer ctx, Pointer source, HegelString.ByValue name, HegelString.ByValue target);

        int hegel_zone_source_declare(Pointer ctx, Pointer source, Pointer names, long len);

        int hegel_zone_source_set_loader(
                Pointer ctx,
                Pointer source,
                ZoneLoaderCallback loader,
                Pointer userData,
                ZoneLoaderReleaseCallback release);

        int hegel_zone_source_set_version(Pointer ctx, Pointer source, HegelString.ByValue version);

        int hegel_zone_source_version(Pointer ctx, Pointer source, HegelString out);

        int hegel_set_default_zone_source(Pointer ctx, Pointer source);

        int hegel_context_set_error(Pointer ctx, HegelString.ByValue message);

        int hegel_tzdb_version(Pointer ctx, HegelString out);

        int hegel_generate_uuid(Pointer ctx, Pointer tc, byte version, byte hasVersion, Pointer out);

        int hegel_generate_ipv4(Pointer ctx, Pointer tc, Pointer out);

        int hegel_generate_ipv6(Pointer ctx, Pointer tc, Pointer out);

        int hegel_string_generator_text(
                Pointer ctx,
                long minSize,
                long maxSize,
                HegelString codec,
                int minCodepoint,
                int maxCodepoint,
                Pointer categories,
                long categoriesLen,
                Pointer excludeCategories,
                long excludeCategoriesLen,
                HegelString.ByValue includeCharacters,
                HegelString.ByValue excludeCharacters,
                PointerByReference out);

        int hegel_string_generator_regex(
                Pointer ctx, HegelString.ByValue pattern, byte fullmatch, Pointer alphabet, PointerByReference out);

        int hegel_string_generator_email(Pointer ctx, PointerByReference out);

        int hegel_string_generator_url(Pointer ctx, PointerByReference out);

        int hegel_string_generator_domain(Pointer ctx, long maxLength, PointerByReference out);

        int hegel_string_generator_free(Pointer ctx, Pointer generator);

        int hegel_grammar_builder_new(Pointer ctx, HegelString.ByValue text, PointerByReference out);

        int hegel_grammar_builder_file(Pointer ctx, Pointer builder, long index, HegelString outPath);

        int hegel_grammar_builder_provide(Pointer ctx, Pointer builder, long index, HegelString text);

        int hegel_grammar_builder_free(Pointer ctx, Pointer builder);

        int hegel_grammar_new(
                Pointer ctx,
                Pointer builder,
                HegelString start,
                long maxSize,
                int maxDepth,
                Pointer alphabet,
                Pointer explicitNames,
                long explicitLen,
                PointerByReference out);

        int hegel_grammar_free(Pointer ctx, Pointer grammar);

        int hegel_grammar_draw_new(Pointer ctx, Pointer grammar, long maxSize, PointerByReference out);

        int hegel_grammar_draw_next(Pointer ctx, Pointer tc, Pointer draw, LongByReference outTerminal);

        int hegel_grammar_draw_provide(Pointer ctx, Pointer draw, HegelString.ByValue value);

        int hegel_grammar_draw_result(Pointer ctx, Pointer draw, HegelString out);

        int hegel_grammar_draw_free(Pointer ctx, Pointer draw);

        int hegel_start_span(Pointer ctx, Pointer tc, long label);

        int hegel_stop_span(Pointer ctx, Pointer tc, byte discard);

        int hegel_new_collection(Pointer ctx, Pointer tc, long minSize, long maxSize, LongByReference out);

        int hegel_collection_more(Pointer ctx, Pointer tc, long id, ByteByReference out);

        int hegel_collection_reject(Pointer ctx, Pointer tc, long id, HegelString why);

        int hegel_collection_free(Pointer ctx, long id);

        int hegel_new_repeat(Pointer ctx, Pointer tc, LongByReference out);

        int hegel_repeat_more(Pointer ctx, Pointer tc, long id, ByteByReference out);

        int hegel_repeat_failed(Pointer ctx, Pointer tc, long id);

        int hegel_repeat_free(Pointer ctx, long id);

        int hegel_new_pool(Pointer ctx, Pointer tc, LongByReference out);

        int hegel_pool_add(Pointer ctx, Pointer tc, long poolId, LongByReference out);

        int hegel_pool_generate(Pointer ctx, Pointer tc, long poolId, byte consume, LongByReference out);

        int hegel_pool_restore(Pointer ctx, Pointer tc, long poolId, long variableId);

        int hegel_pool_free(Pointer ctx, long poolId);

        int hegel_new_recursion(Pointer ctx, Pointer tc, long maxDepth, long maxLeaves, LongByReference out);

        int hegel_recursion_branch(Pointer ctx, Pointer tc, long recursion, long depth, ByteByReference out);

        int hegel_recursion_leaf(Pointer ctx, Pointer tc, long recursion);

        int hegel_recursion_retry(Pointer ctx, Pointer tc, long recursion);

        int hegel_recursion_finish(Pointer ctx, Pointer tc, long recursion);

        int hegel_recursion_free(Pointer ctx, long recursion);

        // State-machine handles cross as raw addresses (long), like every other opaque handle.
        int hegel_new_state_machine(
                Pointer ctx,
                Pointer tc,
                long minConcurrency,
                long maxConcurrency,
                long stepCount,
                LongByReference outStateMachine);

        int hegel_state_machine_add_rule(
                Pointer ctx,
                Pointer tc,
                long stateMachineId,
                HegelString.ByValue name,
                double weight,
                Pointer groups,
                long numGroups);

        int hegel_state_machine_add_invariant(
                Pointer ctx, Pointer tc, long stateMachineId, HegelString.ByValue name, byte alwaysCheck);

        int hegel_state_machine_start(Pointer ctx, Pointer tc, long stateMachineId, LongByReference outConcurrency);

        int hegel_state_machine_next_group(
                Pointer ctx, Pointer tc, long stateMachineId, LongByReference out, LongByReference outConcurrency);

        int hegel_state_machine_next_rule(
                Pointer ctx, Pointer tc, long stateMachineId, long workerIndex, LongByReference out);

        int hegel_state_machine_rule_rejected(Pointer ctx, Pointer tc, long stateMachineId, long workerIndex);

        int hegel_state_machine_should_check_invariant(
                Pointer ctx, Pointer tc, long stateMachineId, long invariantIndex, ByteByReference out);

        int hegel_state_machine_free(Pointer ctx, long stateMachineId);

        int hegel_pause_faults(Pointer ctx, Pointer tc);

        int hegel_unpause_faults(Pointer ctx, Pointer tc);

        int hegel_antithesis_setup_complete(Pointer ctx);

        int hegel_target(Pointer ctx, Pointer tc, double value, HegelString.ByValue label);

        int hegel_event(Pointer ctx, Pointer tc, HegelString.ByValue label);

        int hegel_event_value(Pointer ctx, Pointer tc, double value, HegelString.ByValue label);

        int hegel_mark_complete(
                Pointer ctx, Pointer tc, int status, HegelString origin, HegelString summary, HegelString detail);

        int hegel_run_result_status(Pointer ctx, Pointer result, IntByReference out);

        int hegel_run_result_error(Pointer ctx, Pointer result, PointerByReference out);

        int hegel_run_result_error_kind(
                Pointer ctx, Pointer result, IntByReference outKind, IntByReference outHealthCheck);

        int hegel_label_from_name(Pointer ctx, HegelString.ByValue name, LongByReference out);

        int hegel_label_combine(Pointer ctx, long[] labels, long len, LongByReference out);

        int hegel_run_result_failure_count(Pointer ctx, Pointer result, LongByReference out);

        int hegel_run_result_failure(Pointer ctx, Pointer result, long index, PointerByReference out);

        int hegel_failure_free(Pointer ctx, Pointer failure);

        int hegel_failure_reproduction_blob(Pointer ctx, Pointer failure, PointerByReference out);

        // A present string is written into the caller's hegel_string_t; an optional one (blob,
        // caveat) comes back as a `const hegel_string_t *` slot, NULL when absent.
        int hegel_failure_origin(Pointer ctx, Pointer failure, HegelString out);

        int hegel_failure_caveat(Pointer ctx, Pointer failure, PointerByReference out);

        int hegel_failure_output(Pointer ctx, Pointer failure, PointerByReference out);

        int hegel_failure_diagnostic(Pointer ctx, Pointer failure, PointerByReference out);

        int hegel_version(Pointer ctx, HegelString out);
    }

    /** {@code struct hegel_date_t { int32_t year; uint8_t month; uint8_t day; }} */
    @Structure.FieldOrder({"year", "month", "day"})
    public static class HegelDate extends Structure {
        public int year;
        public byte month;
        public byte day;

        public static class ByValue extends HegelDate implements Structure.ByValue {}
    }

    /** {@code struct hegel_time_t { uint8_t hour; uint8_t minute; uint8_t second; uint32_t nanosecond; }} */
    @Structure.FieldOrder({"hour", "minute", "second", "nanosecond"})
    public static class HegelTime extends Structure {
        public byte hour;
        public byte minute;
        public byte second;
        public int nanosecond;

        public static class ByValue extends HegelTime implements Structure.ByValue {}
    }

    /** {@code struct hegel_datetime_t { hegel_date_t date; hegel_time_t time; }} */
    @Structure.FieldOrder({"date", "time"})
    public static class HegelDatetime extends Structure {
        public HegelDate date;
        public HegelTime time;

        public static class ByValue extends HegelDatetime implements Structure.ByValue {}
    }

    /** {@code struct hegel_timestamp_t { int64_t second; uint32_t nanosecond; }} */
    @Structure.FieldOrder({"second", "nanosecond"})
    public static class HegelTimestamp extends Structure {
        public long second;
        public int nanosecond;

        public static class ByValue extends HegelTimestamp implements Structure.ByValue {}
    }

    /** {@code struct hegel_offset_t { int32_t seconds; bool known; }} */
    @Structure.FieldOrder({"seconds", "known"})
    public static class HegelOffset extends Structure {
        public int seconds;
        public byte known;
    }

    /** {@code struct hegel_duration_t { int64_t seconds; int32_t nanoseconds; }} */
    @Structure.FieldOrder({"seconds", "nanoseconds"})
    public static class HegelDuration extends Structure {
        public long seconds;
        public int nanoseconds;

        public static class ByValue extends HegelDuration implements Structure.ByValue {}
    }

    /**
     * {@code struct hegel_zoned_datetime_t { hegel_datetime_t civil; int32_t offset_seconds; bool
     * offset_known; bool fold; hegel_timezone_kind_t kind; int32_t offset_before; int32_t
     * offset_after; hegel_timestamp_t timestamp; }}
     */
    @Structure.FieldOrder({
        "civil",
        "offset_seconds",
        "offset_known",
        "fold",
        "kind",
        "offset_before",
        "offset_after",
        "timestamp"
    })
    public static class HegelZonedDatetime extends Structure {
        public HegelDatetime civil;
        public int offset_seconds;
        public byte offset_known;
        public byte fold;
        public int kind;
        public int offset_before;
        public int offset_after;
        public HegelTimestamp timestamp;
    }

    /**
     * {@code struct hegel_timezone_info_t { bool known; hegel_string_t primary_name; bool is_link;
     * uint16_t rank; uint32_t tags; }}
     */
    @Structure.FieldOrder({"known", "primary_name", "is_link", "rank", "tags"})
    public static class HegelTimezoneInfo extends Structure {
        public byte known;
        public HegelString primary_name;
        public byte is_link;
        public short rank;
        public int tags;
    }

    /**
     * {@code struct hegel_timezone_offset_t { int32_t offset_seconds; bool offset_known; bool
     * is_dst; hegel_string_t abbreviation; }}
     */
    @Structure.FieldOrder({"offset_seconds", "offset_known", "is_dst", "abbreviation"})
    public static class HegelTimezoneOffset extends Structure {
        public int offset_seconds;
        public byte offset_known;
        public byte is_dst;
        public HegelString abbreviation;
    }

    /**
     * {@code struct hegel_timezone_resolution_t { hegel_timezone_kind_t kind; int32_t
     * offset_before; int32_t offset_after; int32_t offset_seconds; bool offset_known;
     * hegel_timestamp_t timestamp; }}
     */
    @Structure.FieldOrder({"kind", "offset_before", "offset_after", "offset_seconds", "offset_known", "timestamp"})
    public static class HegelTimezoneResolution extends Structure {
        public int kind;
        public int offset_before;
        public int offset_after;
        public int offset_seconds;
        public byte offset_known;
        public HegelTimestamp timestamp;
    }

    /** {@code struct hegel_zone_type_t { int32_t utoff; bool is_dst; hegel_string_t abbreviation; }} */
    @Structure.FieldOrder({"utoff", "is_dst", "abbreviation"})
    public static class HegelZoneType extends Structure {
        public int utoff;
        public byte is_dst;
        public HegelString abbreviation;

        public HegelZoneType() {}

        HegelZoneType(Pointer p) {
            super(p);
        }
    }

    /** {@code struct hegel_zone_transition_t { int64_t instant; hegel_zone_type_t local_type; }} */
    @Structure.FieldOrder({"instant", "local_type"})
    public static class HegelZoneTransition extends Structure {
        public long instant;
        public HegelZoneType local_type;
    }

    /**
     * {@code struct hegel_zone_rule_date_t { uint32_t kind; uint16_t day; uint8_t month; uint8_t
     * week; uint8_t weekday; int32_t time; }}
     */
    @Structure.FieldOrder({"kind", "day", "month", "week", "weekday", "time"})
    public static class HegelZoneRuleDate extends Structure {
        public int kind;
        public short day;
        public byte month;
        public byte week;
        public byte weekday;
        public int time;
    }

    /**
     * {@code struct hegel_zone_data_t { hegel_zone_type_t initial; const hegel_zone_transition_t
     * *transitions; size_t transition_count; uint32_t after; hegel_zone_type_t standard; bool
     * has_dst; hegel_zone_type_t dst; hegel_zone_rule_date_t dst_start, dst_end; int32_t last_year; }}
     */
    @Structure.FieldOrder({
        "initial",
        "transitions",
        "transition_count",
        "after",
        "standard",
        "has_dst",
        "dst",
        "dst_start",
        "dst_end",
        "last_year"
    })
    public static class HegelZoneData extends Structure {
        public HegelZoneType initial;
        public Pointer transitions;
        public long transition_count;
        public int after;
        public HegelZoneType standard;
        public byte has_dst;
        public HegelZoneType dst;
        public HegelZoneRuleDate dst_start;
        public HegelZoneRuleDate dst_end;
        public int last_year;
    }

    /**
     * {@code struct hegel_zone_oracle_t { hegel_zone_offset_fn_t offset_at;
     * hegel_zone_next_transition_fn_t next_transition; void *user_data; int32_t first_year; int32_t
     * last_year; uint32_t after; }}
     */
    @Structure.FieldOrder({"offset_at", "next_transition", "user_data", "first_year", "last_year", "after"})
    public static class HegelZoneOracle extends Structure {
        public ZoneOffsetCallback offset_at;
        public ZoneNextTransitionCallback next_transition;
        public Pointer user_data;
        public int first_year;
        public int last_year;
        public int after;
    }

    /** {@code hegel_zone_loader_t}. */
    interface ZoneLoaderCallback extends Callback {
        int invoke(Pointer userData, Pointer ctx, Pointer source, HegelString.ByValue name);
    }

    /** {@code hegel_zone_loader_release_t}. */
    interface ZoneLoaderReleaseCallback extends Callback {
        void invoke(Pointer userData);
    }

    /** {@code hegel_zone_offset_fn_t}. */
    interface ZoneOffsetCallback extends Callback {
        int invoke(Pointer userData, Pointer ctx, long instant, Pointer outType);
    }

    /** {@code hegel_zone_next_transition_fn_t}. */
    interface ZoneNextTransitionCallback extends Callback {
        int invoke(Pointer userData, Pointer ctx, long after, Pointer outFound, Pointer outInstant);
    }

    /** Bridges a zone source's loader to its {@link ZoneLoader}, on the context libhegel passes. */
    final class LoaderCallback implements ZoneLoaderCallback {
        private final ZoneLoader loader;
        private final Runnable release;

        LoaderCallback(ZoneLoader loader, Runnable release) {
            this.loader = loader;
            this.release = release;
        }

        @Override
        public int invoke(Pointer userData, Pointer ctx, Pointer source, HegelString.ByValue name) {
            return callback(ctx, () -> loader.load(address(source), readString(name)));
        }
    }

    /**
     * Bridges an oracle's {@code offset_at} to its {@link ZoneOffsetOracle}. The abbreviation's
     * bytes must outlive the call, until the oracle is next called, so the last buffer is kept.
     */
    final class OffsetCallback implements ZoneOffsetCallback {
        private final ZoneOffsetOracle oracle;
        private HegelZoneType last;

        OffsetCallback(ZoneOffsetOracle oracle) {
            this.oracle = oracle;
        }

        @Override
        public int invoke(Pointer userData, Pointer ctx, long instant, Pointer outType) {
            return callback(ctx, () -> {
                HegelZoneType type = new HegelZoneType(outType);
                fillZoneType(type, oracle.typeAt(instant));
                type.write();
                last = type;
            });
        }
    }

    /** Bridges an oracle's {@code next_transition} to its {@link ZoneTransitionOracle}. */
    final class NextTransitionCallback implements ZoneNextTransitionCallback {
        private final ZoneTransitionOracle oracle;

        NextTransitionCallback(ZoneTransitionOracle oracle) {
            this.oracle = oracle;
        }

        @Override
        public int invoke(Pointer userData, Pointer ctx, long after, Pointer outFound, Pointer outInstant) {
            return callback(ctx, () -> {
                OptionalLong next = oracle.nextTransition(after);
                outFound.setByte(0, cbool(next.isPresent()));
                outInstant.setLong(0, next.orElse(0));
            });
        }
    }

    /**
     * {@code hegel_zone_loader_release_t}: the engine dropped the loader keyed by {@code userData},
     * so its callback is let go and its release hook run. Nothing may unwind into the engine.
     */
    final class LoaderRelease implements ZoneLoaderReleaseCallback {
        @Override
        public void invoke(Pointer userData) {
            try {
                LoaderCallback callback = loaders.remove(address(userData));
                if (callback.release != null) {
                    callback.release.run();
                }
            } catch (Throwable t) {
                // Deliberately dropped: a release hook must never unwind into the engine.
            }
        }
    }

    /** {@code hegel_observability_callback_t}. */
    interface ObservabilityCallback extends Callback {
        void invoke(Pointer userData, HegelString.ByValue record, long threadId);
    }

    /** {@code hegel_observability_release_t}. */
    interface ObservabilityReleaseCallback extends Callback {
        void invoke(Pointer userData);
    }

    /**
     * Hands one record to the listener keyed by {@code userData}. An exception escaping a native
     * callback must never unwind into the engine, so every throwable is swallowed here.
     */
    final class Observe implements ObservabilityCallback {
        @Override
        public void invoke(Pointer userData, HegelString.ByValue record, long threadId) {
            try {
                observers.get(address(userData)).listener().observe(readString(record), threadId);
            } catch (Throwable t) {
                // Deliberately dropped: a listener must never unwind into the engine.
            }
        }
    }

    /**
     * {@code hegel_observability_release_t}: the engine dropped the registration keyed by {@code
     * userData} and its last delivery has finished. Nothing may unwind into the engine.
     */
    final class ObserverRelease implements ObservabilityReleaseCallback {
        @Override
        public void invoke(Pointer userData) {
            try {
                ObserverState state = observers.remove(address(userData));
                if (state.release() != null) {
                    state.release().run();
                }
            } catch (Throwable t) {
                // Deliberately dropped: a release hook must never unwind into the engine.
            }
        }
    }

    /** How many observation listeners the engine still holds. */
    int liveObservers() {
        return observers.size();
    }

    /** How many loaders the engine still holds, each with a live callback. */
    int liveLoaders() {
        return loaders.size();
    }

    /**
     * Run a zone source callback's Java body on the context libhegel passed it: the binding's calls
     * made from the body report to that context, and a throwable becomes its error message.
     */
    private int callback(Pointer ctx, Runnable body) {
        ThreadContext saved = context.get();
        context.set(new ThreadContext(ctx, null));
        try {
            return ZoneCallbacks.guard(body, message -> lib.hegel_context_set_error(ctx, str(message)));
        } finally {
            context.set(saved);
        }
    }

    private static void fillZoneType(HegelZoneType value, ZoneType type) {
        value.utoff = type.utoff();
        value.is_dst = cbool(type.isDst());
        value.abbreviation = fillString(new HegelString(), type.abbreviation());
    }

    private static void fillRuleDate(HegelZoneRuleDate value, ZoneRuleDate date) {
        value.kind = date.kind();
        value.day = (short) date.day();
        value.month = (byte) date.month();
        value.week = (byte) date.week();
        value.weekday = (byte) date.weekday();
        value.time = date.time();
    }

    /** The number of {@code int64_t} units in a {@code hegel_span_t}. */
    private static final int SPAN_UNITS = 10;

    /**
     * {@code struct hegel_string_t { const char *data; size_t len; }} — the shape every string
     * crosses in since libhegel 0.46 (by value, or by pointer where absent is meaningful), shared
     * by {@code hegel_owned_string_t} and {@code hegel_generate_bytes_result_t}. {@code len} counts
     * UTF-8 bytes; inputs need no NUL terminator and a zero length accepts a NULL {@code data}.
     */
    @Structure.FieldOrder({"data", "len"})
    public static class HegelString extends Structure {
        public Pointer data;
        public long len;

        public HegelString() {}

        /** A view over an engine-owned struct at {@code p}, read on construction. */
        HegelString(Pointer p) {
            super(p);
            read();
        }

        public static class ByValue extends HegelString implements Structure.ByValue {}
    }

    private static final int STRING_SIZE = new HegelString().size();

    interface OutputCallback extends Callback {
        void invoke(Pointer userData, Pointer line, long len);
    }

    /**
     * Bridges engine output lines to the run's {@link Consumer}. A named class rather than a
     * lambda so JNA can reliably resolve the callback method reflectively.
     */
    static final class LineCallback implements OutputCallback {
        private final Consumer<String> output;

        LineCallback(Consumer<String> output) {
            this.output = output;
        }

        @Override
        public void invoke(Pointer userData, Pointer line, long len) {
            emitLine(output, line, len);
        }
    }

    /**
     * Bridge one line of engine output to the run's {@link Consumer}. An exception escaping a
     * native callback must never unwind into the engine, so every throwable is swallowed here.
     */
    static void emitLine(Consumer<String> output, Pointer line, long len) {
        try {
            byte[] bytes = line.getByteArray(0, (int) len);
            output.accept(new String(bytes, StandardCharsets.UTF_8));
        } catch (Throwable t) {
            // Deliberately dropped: output delivery must never unwind into the engine.
        }
    }

    /**
     * The {@code hegel_output_callback_t} for {@code output}: NULL (no destination) for {@code
     * null}, libhegel's {@code hegel_output_stderr} for {@link Libhegel#STDERR} (a callback JNA
     * got from native code crosses back as the original function pointer), and otherwise a {@link
     * LineCallback}.
     */
    private OutputCallback callback(Consumer<String> output) {
        if (output == null) {
            return null;
        }
        if (output == Libhegel.STDERR) {
            return lib.hegel_output_stderr_callback();
        }
        return new LineCallback(output);
    }

    private Pointer ctx() {
        ThreadContext c = context.get();
        if (c == null) {
            Pointer ctx = lib.hegel_context_new();
            liveContexts.incrementAndGet();
            c = new ThreadContext(ctx, CONTEXTS.register(Thread.currentThread(), () -> freeContext(ctx)));
            context.set(c);
        }
        return c.ctx();
    }

    private void freeContext(Pointer ctx) {
        lib.hegel_context_free(ctx);
        liveContexts.decrementAndGet();
    }

    /** How many threads' error contexts are currently allocated. */
    int liveContexts() {
        return liveContexts.get();
    }

    private static Pointer pointer(long handle) {
        return handle == 0 ? null : new Pointer(handle);
    }

    private static long address(Pointer p) {
        return Pointer.nativeValue(p);
    }

    private static byte cbool(boolean value) {
        return (byte) (value ? 1 : 0);
    }

    static boolean jbool(byte value) {
        return value != 0;
    }

    private void check(String op, int code) {
        if (code != Abi.OK) {
            throw new HegelException(
                    op + " failed (rc=" + code + "): " + java.util.Objects.toString(lastErrorMessage(), ""));
        }
    }

    /**
     * A by-value {@code hegel_string_t} of {@code s}'s UTF-8 bytes. {@code null} crosses as {@code
     * {NULL, 0}}, which the engine reads as an empty string. The struct holds its buffer, so the
     * bytes stay alive as long as the struct is referenced (the call's argument list does).
     */
    private static HegelString.ByValue str(String s) {
        return fillString(new HegelString.ByValue(), s);
    }

    private static <T extends HegelString> T fillString(T value, String s) {
        if (s != null) {
            byte[] bytes = s.getBytes(StandardCharsets.UTF_8);
            Memory buf = new Memory(Math.max(bytes.length, 1));
            buf.write(0, bytes, 0, bytes.length);
            value.data = buf;
            value.len = bytes.length;
        }
        return value;
    }

    /** A nullable {@code const hegel_string_t*}: {@code null} maps to NULL (absent), {@code ""} to present-and-empty. */
    private static HegelString strPtr(String s) {
        return s == null ? null : str(s);
    }

    /**
     * A NULL-distinct contiguous {@code hegel_string_t[]}: {@code null} maps to NULL, an empty list
     * to a valid pointer. The structs and the bytes they point at share one allocation, so the
     * block passed as the argument keeps everything alive for the call.
     */
    private static Pointer strArray(List<String> strings) {
        if (strings == null) {
            return null;
        }
        byte[][] encoded = new byte[strings.size()][];
        long total = (long) STRING_SIZE * strings.size();
        for (int i = 0; i < encoded.length; i++) {
            encoded[i] = strings.get(i).getBytes(StandardCharsets.UTF_8);
            total += encoded[i].length;
        }
        Memory block = new Memory(Math.max(total, 1));
        long offset = (long) STRING_SIZE * strings.size();
        for (int i = 0; i < encoded.length; i++) {
            long entry = (long) STRING_SIZE * i;
            // A zero-length string needs no bytes; NULL data is accepted with a zero length.
            block.setPointer(entry, encoded[i].length == 0 ? null : block.share(offset));
            block.setLong(entry + Native.POINTER_SIZE, encoded[i].length);
            block.write(offset, encoded[i], 0, encoded[i].length);
            offset += encoded[i].length;
        }
        return block;
    }

    /**
     * Read a {@code hegel_string_t} the engine filled in ({@code len} bytes of UTF-8, interior NULs
     * included). A NULL {@code data} pointer reads as {@code null}.
     */
    static String readString(HegelString string) {
        return string.data == null ? null : new String(copyBuffer(string), StandardCharsets.UTF_8);
    }

    /** Read through a {@code const hegel_string_t*}: NULL (absent) reads as {@code null}. */
    static String readStringAt(Pointer string) {
        return string == null ? null : readString(new HegelString(string));
    }

    // --- settings ---

    @Override
    public int settingsNew(long[] out) {
        // The reference starts out NULL and the engine writes it only on success, so a failed call
        // reports 0 without a branch of its own.
        PointerByReference handle = new PointerByReference();
        int code = lib.hegel_settings_new(ctx(), handle);
        out[0] = address(handle.getValue());
        return code;
    }

    @Override
    public void settingsFree(long s) {
        check("hegel_settings_free", lib.hegel_settings_free(ctx(), pointer(s)));
    }

    @Override
    public void settingsBackend(long s, int backend) {
        check("hegel_settings_set_backend", lib.hegel_settings_set_backend(ctx(), pointer(s), backend));
    }

    @Override
    public void settingsTestCases(long s, long n) {
        check("hegel_settings_set_test_cases", lib.hegel_settings_set_test_cases(ctx(), pointer(s), n));
    }

    @Override
    public void settingsVerbosity(long s, int v) {
        check("hegel_settings_set_verbosity", lib.hegel_settings_set_verbosity(ctx(), pointer(s), v));
    }

    @Override
    public void settingsSeed(long s, long seed, boolean hasSeed) {
        check("hegel_settings_set_seed", lib.hegel_settings_set_seed(ctx(), pointer(s), seed, cbool(hasSeed)));
    }

    @Override
    public void settingsDerandomize(long s, boolean derandomize) {
        check(
                "hegel_settings_set_derandomize",
                lib.hegel_settings_set_derandomize(ctx(), pointer(s), cbool(derandomize)));
    }

    @Override
    public void settingsReportMultipleFailures(long s, boolean yes) {
        check(
                "hegel_settings_set_report_multiple_failures",
                lib.hegel_settings_set_report_multiple_failures(ctx(), pointer(s), cbool(yes)));
    }

    @Override
    public void settingsDatabase(long s, String path) {
        check("hegel_settings_set_database", lib.hegel_settings_set_database(ctx(), pointer(s), strPtr(path)));
    }

    @Override
    public void settingsDatabaseKey(long s, String key) {
        check("hegel_settings_set_database_key", lib.hegel_settings_set_database_key(ctx(), pointer(s), strPtr(key)));
    }

    @Override
    public void settingsObservability(long s, String observability) {
        check(
                "hegel_settings_set_observability",
                lib.hegel_settings_set_observability(ctx(), pointer(s), strPtr(observability)));
    }

    @Override
    public void settingsObservabilityPhases(long s, int mask) {
        check(
                "hegel_settings_set_observability_phases",
                lib.hegel_settings_set_observability_phases(ctx(), pointer(s), mask));
    }

    @Override
    public void settingsPhases(long s, int mask) {
        check("hegel_settings_set_phases", lib.hegel_settings_set_phases(ctx(), pointer(s), mask));
    }

    @Override
    public void settingsSuppressHealthCheck(long s, int mask) {
        check(
                "hegel_settings_set_suppress_health_check",
                lib.hegel_settings_set_suppress_health_check(ctx(), pointer(s), mask));
    }

    @Override
    public void settingsPrintBlob(long s, boolean yes) {
        check("hegel_settings_set_print_blob", lib.hegel_settings_set_print_blob(ctx(), pointer(s), cbool(yes)));
    }

    @Override
    public long settingsGetTestCases(long s) {
        LongByReference out = new LongByReference();
        check("hegel_settings_get_test_cases", lib.hegel_settings_get_test_cases(ctx(), pointer(s), out));
        return out.getValue();
    }

    @Override
    public int settingsNewForProfile(String name, long[] out) {
        PointerByReference handle = new PointerByReference();
        int code = lib.hegel_settings_new_for_profile(ctx(), str(name), handle);
        out[0] = address(handle.getValue());
        return code;
    }

    @Override
    public int settingsRegisterProfile(String name, long s) {
        return lib.hegel_settings_register_profile(ctx(), str(name), pointer(s));
    }

    @Override
    public int setDefaultProfile(String name) {
        return lib.hegel_set_default_profile(ctx(), str(name));
    }

    @Override
    public int settingsGetVerbosity(long s) {
        IntByReference out = new IntByReference();
        check("hegel_settings_get_verbosity", lib.hegel_settings_get_verbosity(ctx(), pointer(s), out));
        return out.getValue();
    }

    @Override
    public int settingsGetPhases(long s) {
        IntByReference out = new IntByReference();
        check("hegel_settings_get_phases", lib.hegel_settings_get_phases(ctx(), pointer(s), out));
        return out.getValue();
    }

    @Override
    public boolean settingsGetReportMultipleFailures(long s) {
        ByteByReference out = new ByteByReference();
        check(
                "hegel_settings_get_report_multiple_failures",
                lib.hegel_settings_get_report_multiple_failures(ctx(), pointer(s), out));
        return out.getValue() != 0;
    }

    @Override
    public OptionalLong settingsGetSeed(long s) {
        LongByReference seed = new LongByReference();
        ByteByReference hasSeed = new ByteByReference();
        check("hegel_settings_get_seed", lib.hegel_settings_get_seed(ctx(), pointer(s), seed, hasSeed));
        return hasSeed.getValue() != 0 ? OptionalLong.of(seed.getValue()) : OptionalLong.empty();
    }

    @Override
    public boolean settingsGetDerandomize(long s) {
        ByteByReference out = new ByteByReference();
        check("hegel_settings_get_derandomize", lib.hegel_settings_get_derandomize(ctx(), pointer(s), out));
        return out.getValue() != 0;
    }

    @Override
    public String settingsGetDatabase(long s) {
        PointerByReference out = new PointerByReference();
        check("hegel_settings_get_database", lib.hegel_settings_get_database(ctx(), pointer(s), out));
        return readStringAt(out.getValue());
    }

    @Override
    public String settingsGetObservability(long s) {
        PointerByReference out = new PointerByReference();
        check("hegel_settings_get_observability", lib.hegel_settings_get_observability(ctx(), pointer(s), out));
        return readStringAt(out.getValue());
    }

    @Override
    public int settingsGetObservabilityPhases(long s) {
        IntByReference out = new IntByReference();
        check(
                "hegel_settings_get_observability_phases",
                lib.hegel_settings_get_observability_phases(ctx(), pointer(s), out));
        return out.getValue();
    }

    @Override
    public int settingsGetSuppressHealthCheck(long s) {
        IntByReference out = new IntByReference();
        check(
                "hegel_settings_get_suppress_health_check",
                lib.hegel_settings_get_suppress_health_check(ctx(), pointer(s), out));
        return out.getValue();
    }

    @Override
    public boolean settingsGetStopOnFirstFailure(long s) {
        ByteByReference out = new ByteByReference();
        check(
                "hegel_settings_get_stop_on_first_failure",
                lib.hegel_settings_get_stop_on_first_failure(ctx(), pointer(s), out));
        return out.getValue() != 0;
    }

    @Override
    public boolean settingsGetShowStatistics(long s) {
        ByteByReference out = new ByteByReference();
        check("hegel_settings_get_show_statistics", lib.hegel_settings_get_show_statistics(ctx(), pointer(s), out));
        return out.getValue() != 0;
    }

    @Override
    public boolean settingsGetUnboundedChoices(long s) {
        ByteByReference out = new ByteByReference();
        check("hegel_settings_get_unbounded_choices", lib.hegel_settings_get_unbounded_choices(ctx(), pointer(s), out));
        return out.getValue() != 0;
    }

    @Override
    public int settingsGetBackend(long s) {
        IntByReference out = new IntByReference();
        check("hegel_settings_get_backend", lib.hegel_settings_get_backend(ctx(), pointer(s), out));
        return out.getValue();
    }

    @Override
    public void settingsStopOnFirstFailure(long s, boolean yes) {
        check(
                "hegel_settings_set_stop_on_first_failure",
                lib.hegel_settings_set_stop_on_first_failure(ctx(), pointer(s), cbool(yes)));
    }

    @Override
    public void settingsShowStatistics(long s, boolean yes) {
        check(
                "hegel_settings_set_show_statistics",
                lib.hegel_settings_set_show_statistics(ctx(), pointer(s), cbool(yes)));
    }

    @Override
    public void settingsUnboundedChoices(long s, boolean yes) {
        check(
                "hegel_settings_set_unbounded_choices",
                lib.hegel_settings_set_unbounded_choices(ctx(), pointer(s), cbool(yes)));
    }

    @Override
    public void settingsTestLocation(long s, String file, int beginLine, String className, String function) {
        check(
                "hegel_settings_set_test_location",
                lib.hegel_settings_set_test_location(
                        ctx(), pointer(s), str(file), beginLine, str(className), str(function)));
    }

    @Override
    public boolean settingsGetPrintBlob(long s) {
        ByteByReference out = new ByteByReference();
        check("hegel_settings_get_print_blob", lib.hegel_settings_get_print_blob(ctx(), pointer(s), out));
        return out.getValue() != 0;
    }

    @Override
    public int settingsFromString(long s, String key, String value) {
        return lib.hegel_settings_set_from_string(ctx(), pointer(s), str(key), str(value));
    }

    @Override
    public void settingsNondeterminismStrictness(long s, int strictness) {
        check(
                "hegel_settings_set_nondeterminism_strictness",
                lib.hegel_settings_set_nondeterminism_strictness(ctx(), pointer(s), strictness));
    }

    @Override
    public int settingsGetNondeterminismStrictness(long s) {
        IntByReference out = new IntByReference();
        check(
                "hegel_settings_get_nondeterminism_strictness",
                lib.hegel_settings_get_nondeterminism_strictness(ctx(), pointer(s), out));
        return out.getValue();
    }

    // --- run lifecycle ---

    @Override
    public long runStart(long settings, Consumer<String> output) {
        OutputCallback callback = callback(output);
        PointerByReference out = new PointerByReference();
        int code = lib.hegel_run_start(ctx(), pointer(settings), callback, null, out);
        if (code != Abi.OK) {
            throw new HegelException(
                    "hegel_run_start failed (rc=" + code + "): " + java.util.Objects.toString(lastErrorMessage(), ""));
        }
        long run = address(out.getValue());
        if (callback != null) {
            runCallbacks.put(run, callback);
        }
        return run;
    }

    @Override
    public long runStartBlob(long settings, String blob, Consumer<String> output) {
        OutputCallback callback = callback(output);
        PointerByReference out = new PointerByReference();
        int code = lib.hegel_run_start_blob(ctx(), pointer(settings), str(blob), callback, null, out);
        if (code != Abi.OK) {
            throw new HegelException("hegel_run_start_blob failed (rc="
                    + code
                    + "): "
                    + java.util.Objects.toString(lastErrorMessage(), ""));
        }
        long run = address(out.getValue());
        if (callback != null) {
            runCallbacks.put(run, callback);
        }
        return run;
    }

    @Override
    public long nextTestCase(long run) {
        PointerByReference out = new PointerByReference();
        check("hegel_next_test_case", lib.hegel_next_test_case(ctx(), pointer(run), out));
        return address(out.getValue());
    }

    @Override
    public long runResult(long run) {
        PointerByReference out = new PointerByReference();
        check("hegel_run_result", lib.hegel_run_result(ctx(), pointer(run), out));
        return address(out.getValue());
    }

    @Override
    public void runResultFree(long result) {
        check("hegel_run_result_free", lib.hegel_run_result_free(ctx(), pointer(result)));
    }

    @Override
    public void runFree(long run) {
        check("hegel_run_free", lib.hegel_run_free(ctx(), pointer(run)));
        runCallbacks.remove(run);
        runObservers.remove(run);
    }

    @Override
    public void runSetObservabilityCallback(long run, Consumer<String> callback) {
        OutputCallback records = callback(callback);
        check(
                "hegel_run_set_observability_callback",
                lib.hegel_run_set_observability_callback(ctx(), pointer(run), records, null));
        // Replaced only once the engine has let the previous callback go.
        if (records == null) {
            runObservers.remove(run);
        } else {
            runObservers.put(run, records);
        }
    }

    @Override
    public long addObservabilityCallback(ObservationListener listener, boolean allThreads, Runnable release) {
        long key = observerKeys.incrementAndGet();
        observers.put(key, new ObserverState(listener, release));
        check(
                "hegel_add_observability_callback",
                lib.hegel_add_observability_callback(
                        ctx(), observe, new Pointer(key), cbool(allThreads), releaseObserver));
        return key;
    }

    @Override
    public void removeObservabilityCallback(long registration) {
        check(
                "hegel_remove_observability_callback",
                lib.hegel_remove_observability_callback(ctx(), observe, new Pointer(registration)));
    }

    @Override
    public int testCaseFromBlob(long settings, String blob, Consumer<String> output, long[] out) {
        OutputCallback callback = callback(output);
        PointerByReference outRef = new PointerByReference();
        int code = lib.hegel_test_case_from_blob(ctx(), pointer(settings), str(blob), callback, null, outRef);
        if (code == Abi.OK) {
            out[0] = address(outRef.getValue());
            if (callback != null) {
                blobCaseCallbacks.put(out[0], callback);
            }
        }
        return code;
    }

    @Override
    public void testCaseFree(long tc) {
        check("hegel_test_case_free", lib.hegel_test_case_free(ctx(), pointer(tc)));
        blobCaseCallbacks.remove(tc);
    }

    @Override
    public boolean testCaseWantsOutput(long tc) {
        ByteByReference out = new ByteByReference();
        check("hegel_test_case_wants_output", lib.hegel_test_case_wants_output(ctx(), pointer(tc), out));
        return out.getValue() != 0;
    }

    @Override
    public boolean testCaseWantsDetail(long tc) {
        ByteByReference out = new ByteByReference();
        check("hegel_test_case_wants_detail", lib.hegel_test_case_wants_detail(ctx(), pointer(tc), out));
        return out.getValue() != 0;
    }

    @Override
    public boolean testCaseWantsObservation(long tc) {
        ByteByReference out = new ByteByReference();
        check("hegel_test_case_wants_observation", lib.hegel_test_case_wants_observation(ctx(), pointer(tc), out));
        return out.getValue() != 0;
    }

    @Override
    public void testCaseSetObservationData(long tc, String arguments) {
        check(
                "hegel_test_case_set_observation_data",
                lib.hegel_test_case_set_observation_data(ctx(), pointer(tc), str(arguments)));
    }

    @Override
    public void testCaseSetObservationMetadata(long tc, String metadata) {
        check(
                "hegel_test_case_set_observation_metadata",
                lib.hegel_test_case_set_observation_metadata(ctx(), pointer(tc), str(metadata)));
    }

    @Override
    public int testCaseClone(long tc, long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_test_case_clone(ctx(), pointer(tc), ref);
        if (code == Abi.OK) {
            out[0] = address(ref.getValue());
        }
        return code;
    }

    @Override
    public void testCaseSetWorker(long tc, long workerIndex) {
        check("hegel_test_case_set_worker", lib.hegel_test_case_set_worker(ctx(), pointer(tc), workerIndex));
    }

    @Override
    public int testCaseBlock(long tc, long indent, long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_test_case_block(ctx(), pointer(tc), indent, ref);
        if (code == Abi.OK) {
            out[0] = address(ref.getValue());
        }
        return code;
    }

    @Override
    public int note(long tc, String text) {
        return lib.hegel_note(ctx(), pointer(tc), str(text));
    }

    @Override
    public int testCasePrinter(long tc, long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_test_case_printer(ctx(), pointer(tc), null, ref);
        if (code == Abi.OK) {
            out[0] = address(ref.getValue());
        }
        return code;
    }

    @Override
    public long printerNew() {
        return printerNew(0);
    }

    @Override
    public long printerNew(long options) {
        PointerByReference ref = new PointerByReference();
        check("hegel_printer_new", lib.hegel_printer_new(ctx(), pointer(options), ref));
        return address(ref.getValue());
    }

    @Override
    public long printerOptionsNew() {
        PointerByReference ref = new PointerByReference();
        check("hegel_printer_options_new", lib.hegel_printer_options_new(ctx(), ref));
        return address(ref.getValue());
    }

    @Override
    public int printerOptionsSetMaxWidth(long options, long maxWidth) {
        return lib.hegel_printer_options_set_max_width(ctx(), pointer(options), maxWidth);
    }

    @Override
    public void printerOptionsFree(long options) {
        check("hegel_printer_options_free", lib.hegel_printer_options_free(ctx(), pointer(options)));
    }

    @Override
    public int printerIfBreak(long printer, String text) {
        return lib.hegel_printer_if_break(ctx(), pointer(printer), str(text));
    }

    @Override
    public int printerComment(long printer, String text) {
        return lib.hegel_printer_comment(ctx(), pointer(printer), str(text));
    }

    @Override
    public int printerShiftIndent(long printer, long delta) {
        return lib.hegel_printer_shift_indent(ctx(), pointer(printer), delta);
    }

    @Override
    public int printerDeferred(long printer, long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_printer_deferred(ctx(), pointer(printer), ref);
        if (code == Abi.OK) {
            out[0] = address(ref.getValue());
        }
        return code;
    }

    @Override
    public int printerIsLive(long printer, boolean[] out) {
        ByteByReference ref = new ByteByReference();
        int code = lib.hegel_printer_is_live(ctx(), pointer(printer), ref);
        if (code == Abi.OK) {
            out[0] = ref.getValue() != 0;
        }
        return code;
    }

    @Override
    public void printerFree(long printer) {
        check("hegel_printer_free", lib.hegel_printer_free(ctx(), pointer(printer)));
    }

    @Override
    public int printerText(long printer, String text) {
        return lib.hegel_printer_text(ctx(), pointer(printer), str(text));
    }

    @Override
    public int printerBreakable(long printer, String sep) {
        return lib.hegel_printer_breakable(ctx(), pointer(printer), str(sep));
    }

    @Override
    public int printerHardBreak(long printer) {
        return lib.hegel_printer_hard_break(ctx(), pointer(printer));
    }

    @Override
    public int printerBeginGroup(long printer, long indent, String open) {
        return lib.hegel_printer_begin_group(ctx(), pointer(printer), indent, str(open));
    }

    @Override
    public int printerEndGroup(long printer, String close) {
        return lib.hegel_printer_end_group(ctx(), pointer(printer), str(close));
    }

    @Override
    public int printerReflow(long printer, String text) {
        return lib.hegel_printer_reflow(ctx(), pointer(printer), null, str(text));
    }

    @Override
    public int printerBeginSpeculative(long printer) {
        return lib.hegel_printer_begin_speculative(ctx(), pointer(printer));
    }

    @Override
    public int printerCommitSpeculative(long printer) {
        return lib.hegel_printer_commit_speculative(ctx(), pointer(printer));
    }

    @Override
    public int printerAbortSpeculative(long printer) {
        return lib.hegel_printer_abort_speculative(ctx(), pointer(printer));
    }

    @Override
    public int printerResolve(long printer) {
        return lib.hegel_printer_resolve(ctx(), pointer(printer));
    }

    @Override
    public int printerValue(long printer, String[] out) {
        HegelString result = new HegelString();
        int code = lib.hegel_printer_value(ctx(), pointer(printer), result);
        if (code == Abi.OK) {
            out[0] = new String(copyBuffer(result), StandardCharsets.UTF_8);
            check("hegel_printer_value_result_free", lib.hegel_printer_value_result_free(ctx(), result));
        }
        return code;
    }

    // --- draws ---

    @Override
    public int generateBoolean(long tc, double p, boolean[] out) {
        ByteByReference ref = new ByteByReference();
        int code = lib.hegel_generate_boolean(ctx(), pointer(tc), p, cbool(false), cbool(false), ref);
        if (code == Abi.OK) {
            out[0] = ref.getValue() != 0;
        }
        return code;
    }

    @Override
    public int generateInteger(long tc, long min, long max, long[] out) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_generate_integer(ctx(), pointer(tc), min, max, ref);
        if (code == Abi.OK) {
            out[0] = ref.getValue();
        }
        return code;
    }

    @Override
    public int generateIntegerBig(long tc, byte[] min, byte[] max, byte[][] out) {
        int cap = Math.max(min.length, max.length);
        Memory value = new Memory(Math.max(cap, 1));
        LongByReference len = new LongByReference();
        int code = lib.hegel_generate_integer_big(
                ctx(), pointer(tc), bytes(min), min.length, bytes(max), max.length, value, cap, len);
        if (code == Abi.OK) {
            out[0] = value.getByteArray(0, (int) len.getValue());
        }
        return code;
    }

    /** A native copy of {@code data}, at least one byte long so it is never NULL. */
    private static Memory bytes(byte[] data) {
        Memory m = new Memory(Math.max(data.length, 1));
        m.write(0, data, 0, data.length);
        return m;
    }

    @Override
    public int generateFloat(
            long tc,
            int width,
            double min,
            double max,
            boolean allowNan,
            boolean allowInfinity,
            boolean excludeMin,
            boolean excludeMax,
            double smallestNonzeroMagnitude,
            double[] out) {
        DoubleByReference ref = new DoubleByReference();
        int code = lib.hegel_generate_float(
                ctx(),
                pointer(tc),
                width,
                min,
                max,
                cbool(allowNan),
                cbool(allowInfinity),
                cbool(excludeMin),
                cbool(excludeMax),
                smallestNonzeroMagnitude,
                ref);
        if (code == Abi.OK) {
            out[0] = ref.getValue();
        }
        return code;
    }

    @Override
    public int generateBytes(long tc, long minSize, long maxSize, byte[][] out) {
        HegelString result = new HegelString();
        int code = lib.hegel_generate_bytes(ctx(), pointer(tc), minSize, maxSize, result);
        if (code == Abi.OK) {
            out[0] = copyBuffer(result);
            check("hegel_generate_bytes_result_free", lib.hegel_generate_bytes_result_free(ctx(), result));
        }
        return code;
    }

    @Override
    public int generateString(long tc, long generator, String[] out) {
        // An owned string: {data, len} plus a NUL the length excludes, released with
        // hegel_owned_string_free once copied out.
        HegelString result = new HegelString();
        int code = lib.hegel_generate_string(ctx(), pointer(tc), pointer(generator), result);
        if (code == Abi.OK) {
            out[0] = takeOwnedString(result);
        }
        return code;
    }

    /** Copy the {@code len} bytes an engine-filled {@code {data, len}} struct points at. */
    private static byte[] copyBuffer(HegelString result) {
        return result.data.getByteArray(0, (int) result.len);
    }

    @Override
    public int generateDate(long tc, LocalDate min, LocalDate max, long options, LocalDate[] out) {
        HegelDate result = new HegelDate();
        int code =
                lib.hegel_generate_date(ctx(), pointer(tc), dateValue(min), dateValue(max), pointer(options), result);
        if (code == Abi.OK) {
            out[0] = readDate(result);
        }
        return code;
    }

    @Override
    public int generateTime(long tc, LocalTime min, LocalTime max, int precision, LocalTime[] out) {
        HegelTime result = new HegelTime();
        int code = lib.hegel_generate_time(ctx(), pointer(tc), timeValue(min), timeValue(max), precision, result);
        if (code == Abi.OK) {
            out[0] = readTime(result);
        }
        return code;
    }

    @Override
    public int generateDatetime(long tc, LocalDateTime min, LocalDateTime max, int precision, LocalDateTime[] out) {
        HegelDatetime result = new HegelDatetime();
        int code = lib.hegel_generate_datetime(
                ctx(), pointer(tc), datetimeValue(min), datetimeValue(max), precision, result);
        if (code == Abi.OK) {
            out[0] = readDatetime(result);
        }
        return code;
    }

    @Override
    public int generateTimestamp(long tc, Instant min, Instant max, int precision, Instant[] out) {
        HegelTimestamp result = new HegelTimestamp();
        int code = lib.hegel_generate_timestamp(
                ctx(), pointer(tc), timestampValue(min), timestampValue(max), precision, result);
        if (code == Abi.OK) {
            out[0] = readTimestamp(result);
        }
        return code;
    }

    @Override
    public int generateOffset(
            long tc,
            int minSeconds,
            int maxSeconds,
            int granularity,
            boolean allowUnknown,
            int[] outSeconds,
            boolean[] outKnown) {
        HegelOffset result = new HegelOffset();
        int code = lib.hegel_generate_offset(
                ctx(), pointer(tc), minSeconds, maxSeconds, granularity, cbool(allowUnknown), result);
        if (code == Abi.OK) {
            outSeconds[0] = result.seconds;
            outKnown[0] = jbool(result.known);
        }
        return code;
    }

    @Override
    public int generateDuration(long tc, Duration min, Duration max, int precision, Duration[] out) {
        HegelDuration result = new HegelDuration();
        int code = lib.hegel_generate_duration(
                ctx(), pointer(tc), durationValue(min), durationValue(max), precision, result);
        if (code == Abi.OK) {
            out[0] = Duration.ofSeconds(result.seconds, result.nanoseconds);
        }
        return code;
    }

    @Override
    public int validateDate(LocalDate min, LocalDate max, long options) {
        return lib.hegel_validate_date(ctx(), dateValue(min), dateValue(max), pointer(options));
    }

    @Override
    public int validateTime(LocalTime min, LocalTime max, int precision) {
        return lib.hegel_validate_time(ctx(), timeValue(min), timeValue(max), precision);
    }

    @Override
    public int validateDatetime(LocalDateTime min, LocalDateTime max, int precision) {
        return lib.hegel_validate_datetime(ctx(), datetimeValue(min), datetimeValue(max), precision);
    }

    @Override
    public int validateTimestamp(Instant min, Instant max, int precision) {
        return lib.hegel_validate_timestamp(ctx(), timestampValue(min), timestampValue(max), precision);
    }

    @Override
    public int validateOffset(int minSeconds, int maxSeconds, int granularity, boolean allowUnknown) {
        return lib.hegel_validate_offset(ctx(), minSeconds, maxSeconds, granularity, cbool(allowUnknown));
    }

    @Override
    public int validateDuration(Duration min, Duration max, int precision) {
        return lib.hegel_validate_duration(ctx(), durationValue(min), durationValue(max), precision);
    }

    @Override
    public int generateTimezone(long tc, long spec, String[] out) {
        HegelString result = new HegelString();
        int code = lib.hegel_generate_timezone(ctx(), pointer(tc), pointer(spec), result);
        if (code == Abi.OK) {
            out[0] = takeOwnedString(result);
        }
        return code;
    }

    /** Copy an owned string out and release it with {@code hegel_owned_string_free}. */
    private String takeOwnedString(HegelString result) {
        String value = new String(copyBuffer(result), StandardCharsets.UTF_8);
        check("hegel_owned_string_free", lib.hegel_owned_string_free(ctx(), result));
        return value;
    }

    @Override
    public int generateZonedDatetime(long tc, long tzSpec, long zonedSpec, ZonedDatetime[] out) {
        HegelZonedDatetime value = new HegelZonedDatetime();
        HegelString zone = new HegelString();
        int code =
                lib.hegel_generate_zoned_datetime(ctx(), pointer(tc), pointer(tzSpec), pointer(zonedSpec), value, zone);
        if (code == Abi.OK) {
            out[0] = readZoned(takeOwnedString(zone), value);
        }
        return code;
    }

    @Override
    public int generateZonedDatetimeForZone(long tc, long source, String name, long zonedSpec, ZonedDatetime[] out) {
        HegelZonedDatetime value = new HegelZonedDatetime();
        int code = lib.hegel_generate_zoned_datetime_for_zone(
                ctx(), pointer(tc), pointer(source), str(name), pointer(zonedSpec), value);
        if (code == Abi.OK) {
            out[0] = readZoned(name, value);
        }
        return code;
    }

    private static ZonedDatetime readZoned(String zone, HegelZonedDatetime value) {
        return new ZonedDatetime(
                zone,
                readDatetime(value.civil),
                value.offset_seconds,
                jbool(value.offset_known),
                jbool(value.fold),
                value.kind,
                value.offset_before,
                value.offset_after,
                readTimestamp(value.timestamp));
    }

    @Override
    public int generateSpan(long tc, long spec, long[] out10) {
        Memory buf = new Memory((long) SPAN_UNITS * Long.BYTES);
        int code = lib.hegel_generate_span(ctx(), pointer(tc), pointer(spec), buf);
        if (code == Abi.OK) {
            buf.read(0, out10, 0, SPAN_UNITS);
        }
        return code;
    }

    // --- date options, time zone specs, zoned specs and span specs ---

    @Override
    public int dateOptionsNew(long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_date_options_new(ctx(), ref);
        out[0] = address(ref.getValue());
        return code;
    }

    @Override
    public void dateOptionsFree(long options) {
        check("hegel_date_options_free", lib.hegel_date_options_free(ctx(), pointer(options)));
    }

    @Override
    public int dateOptionsSetWeekdays(long options, int mask) {
        return lib.hegel_date_options_set_weekdays(ctx(), pointer(options), mask);
    }

    @Override
    public int dateOptionsSetMonths(long options, int mask) {
        return lib.hegel_date_options_set_months(ctx(), pointer(options), mask);
    }

    @Override
    public int timezoneSpecNew(long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_timezone_spec_new(ctx(), ref);
        out[0] = address(ref.getValue());
        return code;
    }

    @Override
    public void timezoneSpecFree(long spec) {
        check("hegel_timezone_spec_free", lib.hegel_timezone_spec_free(ctx(), pointer(spec)));
    }

    @Override
    public int timezoneSpecSetNames(long spec, List<String> names) {
        return lib.hegel_timezone_spec_set_names(ctx(), pointer(spec), strArray(names), names.size());
    }

    @Override
    public void timezoneSpecSetLinks(long spec, boolean links) {
        check("hegel_timezone_spec_set_links", lib.hegel_timezone_spec_set_links(ctx(), pointer(spec), cbool(links)));
    }

    @Override
    public void timezoneSpecSetLegacy(long spec, boolean legacy) {
        check(
                "hegel_timezone_spec_set_legacy",
                lib.hegel_timezone_spec_set_legacy(ctx(), pointer(spec), cbool(legacy)));
    }

    @Override
    public int timezoneSpecValidate(long spec) {
        return lib.hegel_timezone_spec_validate(ctx(), pointer(spec));
    }

    @Override
    public int zonedSpecNew(long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_zoned_spec_new(ctx(), ref);
        out[0] = address(ref.getValue());
        return code;
    }

    @Override
    public void zonedSpecFree(long spec) {
        check("hegel_zoned_spec_free", lib.hegel_zoned_spec_free(ctx(), pointer(spec)));
    }

    @Override
    public int zonedSpecSetCivilBounds(long spec, LocalDateTime min, LocalDateTime max) {
        return lib.hegel_zoned_spec_set_civil_bounds(ctx(), pointer(spec), datetimeValue(min), datetimeValue(max));
    }

    @Override
    public int zonedSpecSetInstantBounds(long spec, Instant min, Instant max) {
        return lib.hegel_zoned_spec_set_instant_bounds(ctx(), pointer(spec), timestampValue(min), timestampValue(max));
    }

    @Override
    public int zonedSpecSetPrecision(long spec, int precision) {
        return lib.hegel_zoned_spec_set_precision(ctx(), pointer(spec), precision);
    }

    @Override
    public int zonedSpecSetImaginary(long spec, int imaginary) {
        return lib.hegel_zoned_spec_set_imaginary(ctx(), pointer(spec), imaginary);
    }

    @Override
    public int zonedSpecSetAmbiguous(long spec, int ambiguous) {
        return lib.hegel_zoned_spec_set_ambiguous(ctx(), pointer(spec), ambiguous);
    }

    @Override
    public int zonedSpecValidate(long spec) {
        return lib.hegel_zoned_spec_validate(ctx(), pointer(spec));
    }

    @Override
    public int spanSpecNew(long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_span_spec_new(ctx(), ref);
        out[0] = address(ref.getValue());
        return code;
    }

    @Override
    public void spanSpecFree(long spec) {
        check("hegel_span_spec_free", lib.hegel_span_spec_free(ctx(), pointer(spec)));
    }

    @Override
    public int spanSpecSetUnitBounds(long spec, int unit, long min, long max) {
        return lib.hegel_span_spec_set_unit_bounds(ctx(), pointer(spec), unit, min, max);
    }

    @Override
    public int spanSpecSetSign(long spec, int sign) {
        return lib.hegel_span_spec_set_sign(ctx(), pointer(spec), sign);
    }

    @Override
    public int spanSpecValidate(long spec) {
        return lib.hegel_span_spec_validate(ctx(), pointer(spec));
    }

    @Override
    public int timezoneSpecSetSource(long spec, long source) {
        return lib.hegel_timezone_spec_set_source(ctx(), pointer(spec), pointer(source));
    }

    @Override
    public int timezoneInfo(long source, String name, TimezoneInfo[] out) {
        HegelTimezoneInfo info = new HegelTimezoneInfo();
        int code = lib.hegel_timezone_info_in(ctx(), pointer(source), str(name), info);
        if (code == Abi.OK) {
            String primary = readString(info.primary_name);
            out[0] = new TimezoneInfo(
                    jbool(info.known),
                    primary == null ? "" : primary,
                    jbool(info.is_link),
                    Short.toUnsignedInt(info.rank),
                    info.tags);
        }
        return code;
    }

    @Override
    public int timezoneOffsetAt(long source, String name, Instant instant, TimezoneOffset[] out) {
        HegelTimezoneOffset offset = new HegelTimezoneOffset();
        int code = lib.hegel_timezone_offset_at_in(ctx(), pointer(source), str(name), timestampValue(instant), offset);
        if (code == Abi.OK) {
            out[0] = new TimezoneOffset(
                    offset.offset_seconds,
                    jbool(offset.offset_known),
                    jbool(offset.is_dst),
                    readString(offset.abbreviation));
        }
        return code;
    }

    @Override
    public int timezoneResolve(long source, String name, LocalDateTime civil, TimezoneResolution[] out) {
        HegelTimezoneResolution resolution = new HegelTimezoneResolution();
        int code = lib.hegel_timezone_resolve_in(ctx(), pointer(source), str(name), datetimeValue(civil), resolution);
        if (code == Abi.OK) {
            out[0] = new TimezoneResolution(
                    resolution.kind,
                    resolution.offset_before,
                    resolution.offset_after,
                    resolution.offset_seconds,
                    jbool(resolution.offset_known),
                    readTimestamp(resolution.timestamp));
        }
        return code;
    }

    // --- zone sources ---

    @Override
    public int zoneSourceNew(long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_zone_source_new(ctx(), ref);
        out[0] = address(ref.getValue());
        return code;
    }

    @Override
    public int zoneSourceBundled(long[] out) {
        PointerByReference ref = new PointerByReference();
        int code = lib.hegel_zone_source_bundled(ctx(), ref);
        out[0] = address(ref.getValue());
        return code;
    }

    @Override
    public void zoneSourceFree(long source) {
        check("hegel_zone_source_free", lib.hegel_zone_source_free(ctx(), pointer(source)));
    }

    @Override
    public int zoneSourceAddTzif(long source, String name, byte[] tzif) {
        Memory bytes = new Memory(Math.max(tzif.length, 1));
        bytes.write(0, tzif, 0, tzif.length);
        return lib.hegel_zone_source_add_tzif(ctx(), pointer(source), str(name), bytes, tzif.length);
    }

    @Override
    public int zoneSourceAddZone(long source, String name, ZoneData data) {
        List<ZoneTransition> transitions = data.transitions();
        HegelZoneTransition[] array =
                (HegelZoneTransition[]) new HegelZoneTransition().toArray(Math.max(transitions.size(), 1));
        for (int i = 0; i < transitions.size(); i++) {
            array[i].instant = transitions.get(i).instant();
            array[i].local_type = new HegelZoneType();
            fillZoneType(array[i].local_type, transitions.get(i).type());
            array[i].write();
        }
        HegelZoneData value = new HegelZoneData();
        value.initial = new HegelZoneType();
        fillZoneType(value.initial, data.initial());
        value.transitions = array[0].getPointer();
        value.transition_count = transitions.size();
        value.after = data.after();
        value.standard = new HegelZoneType();
        fillZoneType(value.standard, data.standard());
        value.has_dst = cbool(data.hasDst());
        value.dst = new HegelZoneType();
        fillZoneType(value.dst, data.dst());
        value.dst_start = new HegelZoneRuleDate();
        fillRuleDate(value.dst_start, data.dstStart());
        value.dst_end = new HegelZoneRuleDate();
        fillRuleDate(value.dst_end, data.dstEnd());
        value.last_year = data.lastYear();
        int code = lib.hegel_zone_source_add_zone(ctx(), pointer(source), str(name), value);
        Reference.reachabilityFence(array);
        return code;
    }

    @Override
    public int zoneSourceAddOracle(
            long source,
            String name,
            ZoneOffsetOracle typeAt,
            ZoneTransitionOracle nextTransition,
            int firstYear,
            int lastYear,
            int after) {
        HegelZoneOracle oracle = new HegelZoneOracle();
        oracle.offset_at = new OffsetCallback(typeAt);
        oracle.next_transition = nextTransition == null ? null : new NextTransitionCallback(nextTransition);
        oracle.first_year = firstYear;
        oracle.last_year = lastYear;
        oracle.after = after;
        return lib.hegel_zone_source_add_oracle(ctx(), pointer(source), str(name), oracle);
    }

    @Override
    public int zoneSourceAddLink(long source, String name, String target) {
        return lib.hegel_zone_source_add_link(ctx(), pointer(source), str(name), str(target));
    }

    @Override
    public int zoneSourceDeclare(long source, List<String> names) {
        return lib.hegel_zone_source_declare(ctx(), pointer(source), strArray(names), names.size());
    }

    @Override
    public int zoneSourceSetLoader(long source, ZoneLoader loader, Runnable release) {
        if (loader == null) {
            return lib.hegel_zone_source_set_loader(ctx(), pointer(source), null, null, null);
        }
        long key = loaderKeys.incrementAndGet();
        LoaderCallback callback = new LoaderCallback(loader, release);
        loaders.put(key, callback);
        return lib.hegel_zone_source_set_loader(ctx(), pointer(source), callback, new Pointer(key), releaseLoader);
    }

    @Override
    public int zoneSourceSetVersion(long source, String version) {
        return lib.hegel_zone_source_set_version(ctx(), pointer(source), str(version));
    }

    @Override
    public String zoneSourceVersion(long source) {
        HegelString out = new HegelString();
        check("hegel_zone_source_version", lib.hegel_zone_source_version(ctx(), pointer(source), out));
        return readString(out);
    }

    @Override
    public void setDefaultZoneSource(long source) {
        check("hegel_set_default_zone_source", lib.hegel_set_default_zone_source(ctx(), pointer(source)));
    }

    private static HegelDate.ByValue dateValue(LocalDate date) {
        HegelDate.ByValue value = new HegelDate.ByValue();
        fillDate(value, date);
        return value;
    }

    private static HegelTime.ByValue timeValue(LocalTime time) {
        HegelTime.ByValue value = new HegelTime.ByValue();
        fillTime(value, time);
        return value;
    }

    private static HegelDatetime.ByValue datetimeValue(LocalDateTime dt) {
        HegelDatetime.ByValue value = new HegelDatetime.ByValue();
        value.date = new HegelDate();
        value.time = new HegelTime();
        fillDate(value.date, dt.toLocalDate());
        fillTime(value.time, dt.toLocalTime());
        return value;
    }

    private static void fillDate(HegelDate value, LocalDate date) {
        value.year = date.getYear();
        value.month = (byte) date.getMonthValue();
        value.day = (byte) date.getDayOfMonth();
    }

    private static LocalDate readDate(HegelDate value) {
        return LocalDate.of(value.year, value.month, value.day);
    }

    private static void fillTime(HegelTime value, LocalTime time) {
        value.hour = (byte) time.getHour();
        value.minute = (byte) time.getMinute();
        value.second = (byte) time.getSecond();
        value.nanosecond = time.getNano();
    }

    private static LocalTime readTime(HegelTime value) {
        return LocalTime.of(value.hour, value.minute, value.second, value.nanosecond);
    }

    private static LocalDateTime readDatetime(HegelDatetime value) {
        return LocalDateTime.of(readDate(value.date), readTime(value.time));
    }

    private static HegelTimestamp.ByValue timestampValue(Instant instant) {
        HegelTimestamp.ByValue value = new HegelTimestamp.ByValue();
        value.second = instant.getEpochSecond();
        value.nanosecond = instant.getNano();
        return value;
    }

    private static Instant readTimestamp(HegelTimestamp value) {
        return Instant.ofEpochSecond(value.second, value.nanosecond);
    }

    /**
     * A {@code hegel_duration_t}: a {@link Duration} carries a non-negative nanosecond adjustment
     * on a floored second count, where the engine's seconds and nanoseconds share a sign.
     */
    private static HegelDuration.ByValue durationValue(Duration duration) {
        HegelDuration.ByValue value = new HegelDuration.ByValue();
        long seconds = duration.getSeconds();
        int nanos = duration.getNano();
        if (seconds < 0 && nanos > 0) {
            seconds += 1;
            nanos -= 1_000_000_000;
        }
        value.seconds = seconds;
        value.nanoseconds = nanos;
        return value;
    }

    @Override
    public int generateUuid(long tc, int version, boolean hasVersion, byte[] out16) {
        return fixedBytesDraw(
                buf -> lib.hegel_generate_uuid(ctx(), pointer(tc), (byte) version, cbool(hasVersion), buf), out16);
    }

    @Override
    public int generateIpv4(long tc, byte[] out4) {
        return fixedBytesDraw(buf -> lib.hegel_generate_ipv4(ctx(), pointer(tc), buf), out4);
    }

    @Override
    public int generateIpv6(long tc, byte[] out16) {
        return fixedBytesDraw(buf -> lib.hegel_generate_ipv6(ctx(), pointer(tc), buf), out16);
    }

    @FunctionalInterface
    private interface BytesDraw {
        int run(Pointer out);
    }

    /** Run a draw writing into a fixed-size byte buffer, copying it out on success. */
    private static int fixedBytesDraw(BytesDraw draw, byte[] out) {
        Memory buf = new Memory(out.length);
        int code = draw.run(buf);
        if (code == Abi.OK) {
            buf.read(0, out, 0, out.length);
        }
        return code;
    }

    // --- string-generator handles ---

    @Override
    public int stringGeneratorText(
            long minSize,
            long maxSize,
            String codec,
            long minCodepoint,
            long maxCodepoint,
            List<String> categories,
            List<String> excludeCategories,
            String includeCharacters,
            String excludeCharacters,
            long[] out) {
        PointerByReference outRef = new PointerByReference();
        int code = lib.hegel_string_generator_text(
                ctx(),
                minSize,
                maxSize,
                strPtr(codec),
                (int) minCodepoint,
                (int) maxCodepoint,
                strArray(categories),
                categories == null ? 0L : categories.size(),
                strArray(excludeCategories),
                excludeCategories == null ? 0L : excludeCategories.size(),
                str(includeCharacters),
                str(excludeCharacters),
                outRef);
        // Read the (null-initialised) out slot unconditionally: callers check the return code
        // before using it.
        out[0] = address(outRef.getValue());
        return code;
    }

    @Override
    public int stringGeneratorRegex(String pattern, boolean fullmatch, long alphabet, long[] out) {
        // The pattern crosses as a length-delimited string, so it may contain NUL, which Python's
        // `re` accepts.
        PointerByReference outRef = new PointerByReference();
        int code = lib.hegel_string_generator_regex(ctx(), str(pattern), cbool(fullmatch), pointer(alphabet), outRef);
        out[0] = address(outRef.getValue());
        return code;
    }

    @Override
    public int stringGeneratorEmail(long[] out) {
        PointerByReference outRef = new PointerByReference();
        int code = lib.hegel_string_generator_email(ctx(), outRef);
        out[0] = address(outRef.getValue());
        return code;
    }

    @Override
    public int stringGeneratorUrl(long[] out) {
        PointerByReference outRef = new PointerByReference();
        int code = lib.hegel_string_generator_url(ctx(), outRef);
        out[0] = address(outRef.getValue());
        return code;
    }

    @Override
    public int stringGeneratorDomain(long maxLength, long[] out) {
        PointerByReference outRef = new PointerByReference();
        int code = lib.hegel_string_generator_domain(ctx(), maxLength, outRef);
        out[0] = address(outRef.getValue());
        return code;
    }

    @Override
    public void stringGeneratorFree(long generator) {
        check("hegel_string_generator_free", lib.hegel_string_generator_free(ctx(), pointer(generator)));
    }

    @Override
    public int grammarBuilderNew(String text, long[] out) {
        PointerByReference outRef = new PointerByReference();
        int code = lib.hegel_grammar_builder_new(ctx(), str(text), outRef);
        out[0] = address(outRef.getValue());
        return code;
    }

    @Override
    public int grammarBuilderFile(long builder, long index, String[] outPath) {
        HegelString path = new HegelString();
        int code = lib.hegel_grammar_builder_file(ctx(), pointer(builder), index, path);
        outPath[0] = readString(path);
        return code;
    }

    @Override
    public int grammarBuilderProvide(long builder, long index, String text) {
        return lib.hegel_grammar_builder_provide(ctx(), pointer(builder), index, strPtr(text));
    }

    @Override
    public void grammarBuilderFree(long builder) {
        check("hegel_grammar_builder_free", lib.hegel_grammar_builder_free(ctx(), pointer(builder)));
    }

    @Override
    public int grammarNew(
            long builder,
            String start,
            long maxSize,
            int maxDepth,
            long alphabet,
            List<String> explicitNames,
            long[] out) {
        PointerByReference outRef = new PointerByReference();
        int code = lib.hegel_grammar_new(
                ctx(),
                pointer(builder),
                strPtr(start),
                maxSize,
                maxDepth,
                pointer(alphabet),
                strArray(explicitNames),
                explicitNames.size(),
                outRef);
        out[0] = address(outRef.getValue());
        return code;
    }

    @Override
    public void grammarFree(long grammar) {
        check("hegel_grammar_free", lib.hegel_grammar_free(ctx(), pointer(grammar)));
    }

    @Override
    public long grammarDrawNew(long grammar, long maxSize) {
        PointerByReference outRef = new PointerByReference();
        check("hegel_grammar_draw_new", lib.hegel_grammar_draw_new(ctx(), pointer(grammar), maxSize, outRef));
        return address(outRef.getValue());
    }

    @Override
    public int grammarDrawNext(long tc, long draw, long[] outTerminal) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_grammar_draw_next(ctx(), pointer(tc), pointer(draw), ref);
        outTerminal[0] = ref.getValue();
        return code;
    }

    @Override
    public int grammarDrawProvide(long draw, String value) {
        return lib.hegel_grammar_draw_provide(ctx(), pointer(draw), str(value));
    }

    @Override
    public int grammarDrawResult(long draw, String[] out) {
        HegelString result = new HegelString();
        int code = lib.hegel_grammar_draw_result(ctx(), pointer(draw), result);
        if (code == Abi.OK) {
            out[0] = new String(copyBuffer(result), StandardCharsets.UTF_8);
            check("hegel_owned_string_free", lib.hegel_owned_string_free(ctx(), result));
        }
        return code;
    }

    @Override
    public void grammarDrawFree(long draw) {
        check("hegel_grammar_draw_free", lib.hegel_grammar_draw_free(ctx(), pointer(draw)));
    }

    // --- structure ---

    @Override
    public int startSpan(long tc, long label) {
        return lib.hegel_start_span(ctx(), pointer(tc), label);
    }

    @Override
    public int stopSpan(long tc, boolean discard) {
        return lib.hegel_stop_span(ctx(), pointer(tc), cbool(discard));
    }

    @Override
    public int newCollection(long tc, long minSize, long maxSize, long[] outId) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_new_collection(ctx(), pointer(tc), minSize, maxSize, ref);
        outId[0] = ref.getValue();
        return code;
    }

    @Override
    public int collectionMore(long tc, long id, boolean[] outMore) {
        ByteByReference ref = new ByteByReference();
        int code = lib.hegel_collection_more(ctx(), pointer(tc), id, ref);
        if (code == Abi.OK) {
            outMore[0] = ref.getValue() != 0;
        }
        return code;
    }

    @Override
    public int collectionReject(long tc, long id, String why) {
        return lib.hegel_collection_reject(ctx(), pointer(tc), id, strPtr(why));
    }

    @Override
    public void collectionFree(long id) {
        check("hegel_collection_free", lib.hegel_collection_free(ctx(), id));
    }

    @Override
    public int newRepeat(long tc, long[] outId) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_new_repeat(ctx(), pointer(tc), ref);
        outId[0] = ref.getValue();
        return code;
    }

    @Override
    public int repeatMore(long tc, long id, boolean[] outMore) {
        ByteByReference ref = new ByteByReference();
        int code = lib.hegel_repeat_more(ctx(), pointer(tc), id, ref);
        if (code == Abi.OK) {
            outMore[0] = ref.getValue() != 0;
        }
        return code;
    }

    @Override
    public int repeatFailed(long tc, long id) {
        return lib.hegel_repeat_failed(ctx(), pointer(tc), id);
    }

    @Override
    public void repeatFree(long id) {
        check("hegel_repeat_free", lib.hegel_repeat_free(ctx(), id));
    }

    @Override
    public int newPool(long tc, long[] outId) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_new_pool(ctx(), pointer(tc), ref);
        outId[0] = ref.getValue();
        return code;
    }

    @Override
    public int poolAdd(long tc, long poolId, long[] outVariableId) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_pool_add(ctx(), pointer(tc), poolId, ref);
        outVariableId[0] = ref.getValue();
        return code;
    }

    @Override
    public int poolGenerate(long tc, long poolId, boolean consume, long[] outVariableId) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_pool_generate(ctx(), pointer(tc), poolId, cbool(consume), ref);
        outVariableId[0] = ref.getValue();
        return code;
    }

    @Override
    public int poolRestore(long tc, long poolId, long variableId) {
        return lib.hegel_pool_restore(ctx(), pointer(tc), poolId, variableId);
    }

    @Override
    public void poolFree(long poolId) {
        check("hegel_pool_free", lib.hegel_pool_free(ctx(), poolId));
    }

    @Override
    public int newRecursion(long tc, long maxDepth, long maxLeaves, long[] out) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_new_recursion(ctx(), pointer(tc), maxDepth, maxLeaves, ref);
        out[0] = ref.getValue();
        return code;
    }

    @Override
    public int recursionBranch(long tc, long recursion, long depth, boolean[] outBranch) {
        ByteByReference ref = new ByteByReference();
        int code = lib.hegel_recursion_branch(ctx(), pointer(tc), recursion, depth, ref);
        if (code == Abi.OK) {
            outBranch[0] = ref.getValue() != 0;
        }
        return code;
    }

    @Override
    public int recursionLeaf(long tc, long recursion) {
        return lib.hegel_recursion_leaf(ctx(), pointer(tc), recursion);
    }

    @Override
    public int recursionRetry(long tc, long recursion) {
        return lib.hegel_recursion_retry(ctx(), pointer(tc), recursion);
    }

    @Override
    public int recursionFinish(long tc, long recursion) {
        return lib.hegel_recursion_finish(ctx(), pointer(tc), recursion);
    }

    @Override
    public void recursionFree(long recursion) {
        check("hegel_recursion_free", lib.hegel_recursion_free(ctx(), recursion));
    }

    @Override
    public int newStateMachine(long tc, long minConcurrency, long maxConcurrency, long stepCount, long[] outId) {
        LongByReference id = new LongByReference();
        int code = lib.hegel_new_state_machine(ctx(), pointer(tc), minConcurrency, maxConcurrency, stepCount, id);
        if (code == Abi.OK) {
            outId[0] = id.getValue();
        }
        return code;
    }

    @Override
    public int stateMachineAddRule(long tc, long stateMachineId, String name, double weight, long[] groups) {
        Memory ids = new Memory(8L * Math.max(groups.length, 1));
        ids.write(0, groups, 0, groups.length);
        return lib.hegel_state_machine_add_rule(
                ctx(), pointer(tc), stateMachineId, str(name), weight, ids, groups.length);
    }

    @Override
    public int stateMachineAddInvariant(long tc, long stateMachineId, String name, boolean alwaysCheck) {
        return lib.hegel_state_machine_add_invariant(ctx(), pointer(tc), stateMachineId, str(name), cbool(alwaysCheck));
    }

    @Override
    public int stateMachineStart(long tc, long stateMachineId, long[] outConcurrency) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_state_machine_start(ctx(), pointer(tc), stateMachineId, ref);
        if (code == Abi.OK) {
            outConcurrency[0] = ref.getValue();
        }
        return code;
    }

    @Override
    public int stateMachineNextGroup(long tc, long stateMachineId, long[] outGroupId, long[] outConcurrency) {
        LongByReference ref = new LongByReference();
        LongByReference concurrency = new LongByReference();
        int code = lib.hegel_state_machine_next_group(ctx(), pointer(tc), stateMachineId, ref, concurrency);
        if (code == Abi.OK) {
            outGroupId[0] = ref.getValue();
            outConcurrency[0] = concurrency.getValue();
        }
        return code;
    }

    @Override
    public int stateMachineNextRule(long tc, long stateMachineId, long workerIndex, long[] outRuleIndex) {
        LongByReference ref = new LongByReference();
        int code = lib.hegel_state_machine_next_rule(ctx(), pointer(tc), stateMachineId, workerIndex, ref);
        if (code == Abi.OK) {
            outRuleIndex[0] = ref.getValue();
        }
        return code;
    }

    @Override
    public int stateMachineRuleRejected(long tc, long stateMachineId, long workerIndex) {
        return lib.hegel_state_machine_rule_rejected(ctx(), pointer(tc), stateMachineId, workerIndex);
    }

    @Override
    public int stateMachineShouldCheckInvariant(
            long tc, long stateMachineId, long invariantIndex, boolean[] outShouldCheck) {
        ByteByReference ref = new ByteByReference();
        int code =
                lib.hegel_state_machine_should_check_invariant(ctx(), pointer(tc), stateMachineId, invariantIndex, ref);
        if (code == Abi.OK) {
            outShouldCheck[0] = ref.getValue() != 0;
        }
        return code;
    }

    @Override
    public void stateMachineFree(long stateMachineId) {
        check("hegel_state_machine_free", lib.hegel_state_machine_free(ctx(), stateMachineId));
    }

    @Override
    public int pauseFaults(long tc) {
        return lib.hegel_pause_faults(ctx(), pointer(tc));
    }

    @Override
    public int unpauseFaults(long tc) {
        return lib.hegel_unpause_faults(ctx(), pointer(tc));
    }

    @Override
    public void antithesisSetupComplete() {
        check("hegel_antithesis_setup_complete", lib.hegel_antithesis_setup_complete(ctx()));
    }

    @Override
    public int target(long tc, double value, String label) {
        return lib.hegel_target(ctx(), pointer(tc), value, str(label));
    }

    @Override
    public int event(long tc, String label) {
        return lib.hegel_event(ctx(), pointer(tc), str(label));
    }

    @Override
    public int eventValue(long tc, double value, String label) {
        return lib.hegel_event_value(ctx(), pointer(tc), value, str(label));
    }

    @Override
    public int markComplete(long tc, int status, String origin, String summary, String detail) {
        return lib.hegel_mark_complete(ctx(), pointer(tc), status, strPtr(origin), strPtr(summary), strPtr(detail));
    }

    // --- results ---

    @Override
    public int runResultStatus(long result) {
        IntByReference ref = new IntByReference();
        check("hegel_run_result_status", lib.hegel_run_result_status(ctx(), pointer(result), ref));
        return ref.getValue();
    }

    @Override
    public String runResultError(long result) {
        PointerByReference ref = new PointerByReference();
        check("hegel_run_result_error", lib.hegel_run_result_error(ctx(), pointer(result), ref));
        return readStringAt(ref.getValue());
    }

    @Override
    public int runResultErrorKind(long result, int[] outHealthCheck) {
        IntByReference kind = new IntByReference();
        IntByReference check = new IntByReference();
        check("hegel_run_result_error_kind", lib.hegel_run_result_error_kind(ctx(), pointer(result), kind, check));
        outHealthCheck[0] = check.getValue();
        return kind.getValue();
    }

    @Override
    public long labelFromName(String name) {
        LongByReference out = new LongByReference();
        check("hegel_label_from_name", lib.hegel_label_from_name(ctx(), str(name), out));
        return out.getValue();
    }

    @Override
    public long labelCombine(long[] labels) {
        LongByReference out = new LongByReference();
        check("hegel_label_combine", lib.hegel_label_combine(ctx(), labels, labels.length, out));
        return out.getValue();
    }

    @Override
    public long runResultFailureCount(long result) {
        LongByReference ref = new LongByReference();
        check("hegel_run_result_failure_count", lib.hegel_run_result_failure_count(ctx(), pointer(result), ref));
        return ref.getValue();
    }

    @Override
    public String failureBlob(long result, long index) {
        PointerByReference failureOut = new PointerByReference();
        check("hegel_run_result_failure", lib.hegel_run_result_failure(ctx(), pointer(result), index, failureOut));
        Pointer failure = failureOut.getValue();
        PointerByReference blobOut = new PointerByReference();
        check("hegel_failure_reproduction_blob", lib.hegel_failure_reproduction_blob(ctx(), failure, blobOut));
        String blob = readStringAt(blobOut.getValue());
        check("hegel_failure_free", lib.hegel_failure_free(ctx(), failure));
        return blob;
    }

    @Override
    public String failureOrigin(long result, long index) {
        PointerByReference failureOut = new PointerByReference();
        check("hegel_run_result_failure", lib.hegel_run_result_failure(ctx(), pointer(result), index, failureOut));
        Pointer failure = failureOut.getValue();
        HegelString originOut = new HegelString();
        check("hegel_failure_origin", lib.hegel_failure_origin(ctx(), failure, originOut));
        String origin = readString(originOut);
        check("hegel_failure_free", lib.hegel_failure_free(ctx(), failure));
        return origin;
    }

    @Override
    public String failureCaveat(long result, long index) {
        PointerByReference failureOut = new PointerByReference();
        check("hegel_run_result_failure", lib.hegel_run_result_failure(ctx(), pointer(result), index, failureOut));
        Pointer failure = failureOut.getValue();
        PointerByReference caveatOut = new PointerByReference();
        check("hegel_failure_caveat", lib.hegel_failure_caveat(ctx(), failure, caveatOut));
        String caveat = readStringAt(caveatOut.getValue());
        check("hegel_failure_free", lib.hegel_failure_free(ctx(), failure));
        return caveat;
    }

    @Override
    public String failureOutput(long result, long index) {
        PointerByReference failureOut = new PointerByReference();
        check("hegel_run_result_failure", lib.hegel_run_result_failure(ctx(), pointer(result), index, failureOut));
        Pointer failure = failureOut.getValue();
        PointerByReference outputOut = new PointerByReference();
        check("hegel_failure_output", lib.hegel_failure_output(ctx(), failure, outputOut));
        String output = readStringAt(outputOut.getValue());
        check("hegel_failure_free", lib.hegel_failure_free(ctx(), failure));
        return output;
    }

    @Override
    public String failureDiagnostic(long result, long index) {
        PointerByReference failureOut = new PointerByReference();
        check("hegel_run_result_failure", lib.hegel_run_result_failure(ctx(), pointer(result), index, failureOut));
        Pointer failure = failureOut.getValue();
        PointerByReference diagnosticOut = new PointerByReference();
        check("hegel_failure_diagnostic", lib.hegel_failure_diagnostic(ctx(), failure, diagnosticOut));
        String diagnostic = readStringAt(diagnosticOut.getValue());
        check("hegel_failure_free", lib.hegel_failure_free(ctx(), failure));
        return diagnostic;
    }

    // --- diagnostics ---

    @Override
    public String lastErrorMessage() {
        // Returned by value; the bytes borrow the context's buffer and are copied out here.
        return readString(lib.hegel_context_last_error(ctx()));
    }

    @Override
    public void releaseThreadContext() {
        ThreadContext c = context.get();
        if (c != null) {
            context.remove();
            c.cleanable().clean();
        }
    }

    @Override
    public String version() {
        HegelString out = new HegelString();
        check("hegel_version", lib.hegel_version(ctx(), out));
        return readString(out);
    }

    @Override
    public String tzdbVersion() {
        HegelString out = new HegelString();
        check("hegel_tzdb_version", lib.hegel_tzdb_version(ctx(), out));
        return readString(out);
    }
}
