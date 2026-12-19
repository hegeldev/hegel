package dev.hegel;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_BOOLEAN;
import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_DOUBLE;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;
import static java.lang.foreign.ValueLayout.JAVA_SHORT;

import dev.hegel.lowlevel.Abi;
import dev.hegel.lowlevel.Libhegel;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemoryLayout;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.StructLayout;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import java.lang.ref.Cleaner;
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
 * The real libhegel binding, driving the C ABI over the Foreign Function and Memory API.
 *
 * <p>Resolves every C symbol once and caches the resulting {@link MethodHandle}s, which are
 * immutable after construction and safe to share across threads. Every call routes through {@link
 * #invoke} so error translation and the one-place FFI try/catch live in a single method.
 *
 * <p>Every fallible call takes a {@code hegel_context_t*} as its first argument, on which libhegel
 * records the diagnostic of a failed call. A context must not be shared between threads, so each
 * thread lazily creates its own; {@link #lastErrorMessage()} reads the current thread's context,
 * which is what the failing call just wrote. A thread's context is freed when the thread releases
 * it with {@link #releaseThreadContext()} or, failing that, once the thread has ended and been
 * garbage-collected, so a thread that draws and exits never leaks it.
 */
final class FfmLibhegel implements Libhegel {
    private final Arena libArena;
    private final Linker linker;

    // hegel_run_start registers the output-callback upcall stub with the engine until
    // hegel_run_free, so each run gets a confined arena owning its stub (and out-slot), closed in
    // runFree. Runs are started and freed on the same thread (the Runner's), matching confinement.
    private final Map<Long, Arena> runArenas = new ConcurrentHashMap<>();

    private static final Cleaner CONTEXTS = Cleaner.create();

    private final ThreadLocal<ThreadContext> context;
    private final AtomicInteger liveContexts = new AtomicInteger();

    /** A thread's error context, and the registration that frees it once the thread is gone. */
    private record ThreadContext(MemorySegment ctx, Cleaner.Cleanable cleanable) {}
    // hegel_zone_source_set_loader keeps the loader's upcall stub until the engine drops the
    // loader and calls the release hook with the loader's key as user_data, so each loader gets a
    // shared arena owning its stub, closed by releaseLoader on whichever thread the engine is on.
    private final Map<Long, LoaderState> loaders = new ConcurrentHashMap<>();
    private final AtomicLong loaderKeys = new AtomicLong();
    private final MemorySegment releaseLoaderStub;

    private record LoaderState(Arena arena, Runnable release) {}

    // hegel_add_observability_callback keeps a listener until the engine drops the registration
    // and calls the release hook with the listener's key as user_data. Every registration shares
    // the two upcall stubs below, which live as long as the binding.
    private final Map<Long, ObserverState> observers = new ConcurrentHashMap<>();
    private final AtomicLong observerKeys = new AtomicLong();
    private final MemorySegment observeStub;
    private final MemorySegment releaseObserverStub;

    private record ObserverState(ObservationListener listener, Runnable release) {}

    // hegel_test_case_from_blob's callback must stay valid until the test case completes, so the
    // stub's arena is kept per handle and closed in testCaseFree. Shared: the handle may be freed
    // on another thread than the one that created it.
    private final Map<Long, Arena> blobCaseArenas = new ConcurrentHashMap<>();

    // struct hegel_date_t { int32_t year; uint8_t month; uint8_t day; }
    private static final StructLayout DATE_LAYOUT = MemoryLayout.structLayout(
            JAVA_INT.withName("year"),
            JAVA_BYTE.withName("month"),
            JAVA_BYTE.withName("day"),
            MemoryLayout.paddingLayout(2));

    // struct hegel_time_t { uint8_t hour; uint8_t minute; uint8_t second; uint32_t nanosecond; }
    private static final StructLayout TIME_LAYOUT = MemoryLayout.structLayout(
            JAVA_BYTE.withName("hour"),
            JAVA_BYTE.withName("minute"),
            JAVA_BYTE.withName("second"),
            MemoryLayout.paddingLayout(1),
            JAVA_INT.withName("nanosecond"));

    // struct hegel_datetime_t { hegel_date_t date; hegel_time_t time; }
    private static final StructLayout DATETIME_LAYOUT =
            MemoryLayout.structLayout(DATE_LAYOUT.withName("date"), TIME_LAYOUT.withName("time"));

    // struct hegel_timestamp_t { int64_t second; uint32_t nanosecond; }
    private static final StructLayout TIMESTAMP_LAYOUT = MemoryLayout.structLayout(
            JAVA_LONG.withName("second"), JAVA_INT.withName("nanosecond"), MemoryLayout.paddingLayout(4));

    // struct hegel_offset_t { int32_t seconds; bool known; }
    private static final StructLayout OFFSET_LAYOUT = MemoryLayout.structLayout(
            JAVA_INT.withName("seconds"), JAVA_BOOLEAN.withName("known"), MemoryLayout.paddingLayout(3));

    // struct hegel_duration_t { int64_t seconds; int32_t nanoseconds; }
    private static final StructLayout DURATION_LAYOUT = MemoryLayout.structLayout(
            JAVA_LONG.withName("seconds"), JAVA_INT.withName("nanoseconds"), MemoryLayout.paddingLayout(4));

    // struct hegel_span_t { int64_t years; ... int64_t nanoseconds; } — ten units.
    private static final int SPAN_UNITS = 10;
    private static final StructLayout SPAN_LAYOUT = MemoryLayout.structLayout(
            MemoryLayout.sequenceLayout(SPAN_UNITS, JAVA_LONG).withName("units"));

    // struct hegel_zoned_datetime_t { hegel_datetime_t civil; int32_t offset_seconds; bool offset_known;
    //     bool fold; hegel_timezone_kind_t kind; int32_t offset_before; int32_t offset_after;
    //     hegel_timestamp_t timestamp; }
    private static final StructLayout ZONED_LAYOUT = MemoryLayout.structLayout(
            DATETIME_LAYOUT.withName("civil"),
            JAVA_INT.withName("offset_seconds"),
            JAVA_BOOLEAN.withName("offset_known"),
            JAVA_BOOLEAN.withName("fold"),
            MemoryLayout.paddingLayout(2),
            JAVA_INT.withName("kind"),
            JAVA_INT.withName("offset_before"),
            JAVA_INT.withName("offset_after"),
            MemoryLayout.paddingLayout(4),
            TIMESTAMP_LAYOUT.withName("timestamp"));
    private static final long ZONED_OFFSET_SECONDS = DATETIME_LAYOUT.byteSize();
    private static final long ZONED_OFFSET_KNOWN = ZONED_OFFSET_SECONDS + 4;
    private static final long ZONED_FOLD = ZONED_OFFSET_KNOWN + 1;
    private static final long ZONED_KIND = ZONED_FOLD + 3;
    private static final long ZONED_OFFSET_BEFORE = ZONED_KIND + 4;
    private static final long ZONED_OFFSET_AFTER = ZONED_OFFSET_BEFORE + 4;
    private static final long ZONED_TIMESTAMP = ZONED_OFFSET_AFTER + 8;

    // struct hegel_string_t { const char *data; size_t len; } — the shape every string crosses in
    // since libhegel 0.46 (by value, or by nullable pointer where absent is meaningful), shared by
    // hegel_owned_string_t and hegel_generate_bytes_result_t.
    private static final StructLayout STRING_LAYOUT =
            MemoryLayout.structLayout(ADDRESS.withName("data"), JAVA_LONG.withName("len"));
    private static final long LEN_OFFSET = ADDRESS.byteSize();

    // struct hegel_timezone_info_t { bool known; hegel_string_t primary_name; bool is_link;
    //     uint16_t rank; uint32_t tags; }
    private static final StructLayout TIMEZONE_INFO_LAYOUT = MemoryLayout.structLayout(
            JAVA_BOOLEAN.withName("known"),
            MemoryLayout.paddingLayout(7),
            STRING_LAYOUT.withName("primary_name"),
            JAVA_BOOLEAN.withName("is_link"),
            MemoryLayout.paddingLayout(1),
            JAVA_SHORT.withName("rank"),
            JAVA_INT.withName("tags"));
    private static final long INFO_PRIMARY_NAME = 8;
    private static final long INFO_IS_LINK = INFO_PRIMARY_NAME + STRING_LAYOUT.byteSize();
    private static final long INFO_RANK = INFO_IS_LINK + 2;
    private static final long INFO_TAGS = INFO_RANK + 2;

    // struct hegel_timezone_offset_t { int32_t offset_seconds; bool offset_known; bool is_dst;
    //     hegel_string_t abbreviation; }
    private static final StructLayout TIMEZONE_OFFSET_LAYOUT = MemoryLayout.structLayout(
            JAVA_INT.withName("offset_seconds"),
            JAVA_BOOLEAN.withName("offset_known"),
            JAVA_BOOLEAN.withName("is_dst"),
            MemoryLayout.paddingLayout(2),
            STRING_LAYOUT.withName("abbreviation"));

    // struct hegel_timezone_resolution_t { hegel_timezone_kind_t kind; int32_t offset_before;
    //     int32_t offset_after; int32_t offset_seconds; bool offset_known; hegel_timestamp_t timestamp; }
    private static final StructLayout RESOLUTION_LAYOUT = MemoryLayout.structLayout(
            JAVA_INT.withName("kind"),
            JAVA_INT.withName("offset_before"),
            JAVA_INT.withName("offset_after"),
            JAVA_INT.withName("offset_seconds"),
            JAVA_BOOLEAN.withName("offset_known"),
            MemoryLayout.paddingLayout(7),
            TIMESTAMP_LAYOUT.withName("timestamp"));

    // struct hegel_zone_type_t { int32_t utoff; bool is_dst; hegel_string_t abbreviation; }
    private static final StructLayout ZONE_TYPE_LAYOUT = MemoryLayout.structLayout(
            JAVA_INT.withName("utoff"),
            JAVA_BOOLEAN.withName("is_dst"),
            MemoryLayout.paddingLayout(3),
            STRING_LAYOUT.withName("abbreviation"));

    // struct hegel_zone_transition_t { int64_t instant; hegel_zone_type_t local_type; }
    private static final StructLayout ZONE_TRANSITION_LAYOUT =
            MemoryLayout.structLayout(JAVA_LONG.withName("instant"), ZONE_TYPE_LAYOUT.withName("local_type"));

    // struct hegel_zone_rule_date_t { uint32_t kind; uint16_t day; uint8_t month; uint8_t week;
    //     uint8_t weekday; int32_t time; }
    private static final StructLayout RULE_DATE_LAYOUT = MemoryLayout.structLayout(
            JAVA_INT.withName("kind"),
            JAVA_SHORT.withName("day"),
            JAVA_BYTE.withName("month"),
            JAVA_BYTE.withName("week"),
            JAVA_BYTE.withName("weekday"),
            MemoryLayout.paddingLayout(3),
            JAVA_INT.withName("time"));

    // struct hegel_zone_data_t { hegel_zone_type_t initial; const hegel_zone_transition_t *transitions;
    //     size_t transition_count; uint32_t after; hegel_zone_type_t standard; bool has_dst;
    //     hegel_zone_type_t dst; hegel_zone_rule_date_t dst_start, dst_end; int32_t last_year; }
    private static final StructLayout ZONE_DATA_LAYOUT = MemoryLayout.structLayout(
            ZONE_TYPE_LAYOUT.withName("initial"),
            ADDRESS.withName("transitions"),
            JAVA_LONG.withName("transition_count"),
            JAVA_INT.withName("after"),
            MemoryLayout.paddingLayout(4),
            ZONE_TYPE_LAYOUT.withName("standard"),
            JAVA_BOOLEAN.withName("has_dst"),
            MemoryLayout.paddingLayout(7),
            ZONE_TYPE_LAYOUT.withName("dst"),
            RULE_DATE_LAYOUT.withName("dst_start"),
            RULE_DATE_LAYOUT.withName("dst_end"),
            JAVA_INT.withName("last_year"),
            MemoryLayout.paddingLayout(4));
    private static final long DATA_TRANSITIONS = ZONE_TYPE_LAYOUT.byteSize();
    private static final long DATA_COUNT = DATA_TRANSITIONS + 8;
    private static final long DATA_AFTER = DATA_COUNT + 8;
    private static final long DATA_STANDARD = DATA_AFTER + 8;
    private static final long DATA_HAS_DST = DATA_STANDARD + ZONE_TYPE_LAYOUT.byteSize();
    private static final long DATA_DST = DATA_HAS_DST + 8;
    private static final long DATA_DST_START = DATA_DST + ZONE_TYPE_LAYOUT.byteSize();
    private static final long DATA_DST_END = DATA_DST_START + RULE_DATE_LAYOUT.byteSize();
    private static final long DATA_LAST_YEAR = DATA_DST_END + RULE_DATE_LAYOUT.byteSize();

    // struct hegel_zone_oracle_t { hegel_zone_offset_fn_t offset_at; hegel_zone_next_transition_fn_t
    //     next_transition; void *user_data; int32_t first_year; int32_t last_year; uint32_t after; }
    private static final StructLayout ORACLE_LAYOUT = MemoryLayout.structLayout(
            ADDRESS.withName("offset_at"),
            ADDRESS.withName("next_transition"),
            ADDRESS.withName("user_data"),
            JAVA_INT.withName("first_year"),
            JAVA_INT.withName("last_year"),
            JAVA_INT.withName("after"),
            MemoryLayout.paddingLayout(4));

    private static final FunctionDescriptor OUTPUT_CALLBACK_DESC =
            FunctionDescriptor.ofVoid(ADDRESS, ADDRESS, JAVA_LONG);
    private static final FunctionDescriptor LOADER_DESC =
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, STRING_LAYOUT);
    private static final FunctionDescriptor LOADER_RELEASE_DESC = FunctionDescriptor.ofVoid(ADDRESS);
    private static final FunctionDescriptor OBSERVE_DESC = FunctionDescriptor.ofVoid(ADDRESS, STRING_LAYOUT, JAVA_LONG);
    private static final FunctionDescriptor OFFSET_FN_DESC =
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS);
    private static final FunctionDescriptor NEXT_TRANSITION_FN_DESC =
            FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, ADDRESS);

    private static final MethodHandle EMIT_LINE = findBridge(
            "emitLine",
            MethodType.methodType(void.class, Consumer.class, MemorySegment.class, MemorySegment.class, long.class));
    private static final MethodHandle LOAD_ZONE = findBridge(
            "loadZone",
            MethodType.methodType(
                    int.class,
                    FfmLibhegel.class,
                    ZoneLoader.class,
                    MemorySegment.class,
                    MemorySegment.class,
                    MemorySegment.class,
                    MemorySegment.class));
    private static final MethodHandle RELEASE_LOADER =
            findBridge("releaseLoader", MethodType.methodType(void.class, FfmLibhegel.class, MemorySegment.class));
    private static final MethodHandle OBSERVE = findBridge(
            "observe",
            MethodType.methodType(void.class, FfmLibhegel.class, MemorySegment.class, MemorySegment.class, long.class));
    private static final MethodHandle RELEASE_OBSERVER =
            findBridge("releaseObserver", MethodType.methodType(void.class, FfmLibhegel.class, MemorySegment.class));
    private static final MethodHandle ZONE_TYPE_AT = findBridge(
            "zoneTypeAt",
            MethodType.methodType(
                    int.class,
                    FfmLibhegel.class,
                    ZoneOffsetOracle.class,
                    Arena.class,
                    MemorySegment.class,
                    MemorySegment.class,
                    long.class,
                    MemorySegment.class));
    private static final MethodHandle NEXT_ZONE_TRANSITION = findBridge(
            "nextZoneTransition",
            MethodType.methodType(
                    int.class,
                    FfmLibhegel.class,
                    ZoneTransitionOracle.class,
                    MemorySegment.class,
                    MemorySegment.class,
                    long.class,
                    MemorySegment.class,
                    MemorySegment.class));

    @Generated // MethodHandles cannot fail to find a static method of this class.
    private static MethodHandle findBridge(String name, MethodType type) {
        try {
            return MethodHandles.lookup().findStatic(FfmLibhegel.class, name, type);
        } catch (ReflectiveOperationException e) {
            throw new HegelException("failed to resolve the callback bridge " + name, e);
        }
    }

    private final MethodHandle contextNew;
    private final MethodHandle contextFree;
    private final MethodHandle contextLastError;
    private final MethodHandle settingsNew;
    private final MethodHandle settingsNewForProfile;
    private final MethodHandle settingsRegisterProfile;
    private final MethodHandle settingsSetFromString;
    private final MethodHandle setDefaultProfile;
    private final MethodHandle settingsGetVerbosity;
    private final MethodHandle settingsGetPhases;
    private final MethodHandle settingsGetReportMultipleFailures;
    private final MethodHandle settingsGetSeed;
    private final MethodHandle settingsGetDerandomize;
    private final MethodHandle settingsGetDatabase;
    private final MethodHandle settingsGetObservability;
    private final MethodHandle settingsGetObservabilityPhases;
    private final MethodHandle settingsSetObservability;
    private final MethodHandle settingsSetObservabilityPhases;
    private final MethodHandle runSetObservabilityCallback;
    private final MethodHandle addObservabilityCallback;
    private final MethodHandle removeObservabilityCallback;
    private final MethodHandle settingsGetSuppressHealthCheck;
    private final MethodHandle settingsGetStopOnFirstFailure;
    private final MethodHandle settingsGetShowStatistics;
    private final MethodHandle settingsGetUnboundedChoices;
    private final MethodHandle settingsGetBackend;
    private final MethodHandle settingsSetStopOnFirstFailure;
    private final MethodHandle settingsSetShowStatistics;
    private final MethodHandle settingsSetUnboundedChoices;
    private final MethodHandle settingsSetTestLocation;
    private final MethodHandle settingsFree;
    private final MethodHandle settingsSetBackend;
    private final MethodHandle settingsSetTestCases;
    private final MethodHandle settingsSetVerbosity;
    private final MethodHandle settingsSetSeed;
    private final MethodHandle settingsSetDerandomize;
    private final MethodHandle settingsSetReportMultipleFailures;
    private final MethodHandle settingsSetDatabase;
    private final MethodHandle settingsSetDatabaseKey;
    private final MethodHandle settingsSetPhases;
    private final MethodHandle settingsSetSuppressHealthCheck;
    private final MethodHandle settingsSetPrintBlob;
    private final MethodHandle settingsGetTestCases;
    private final MethodHandle settingsGetPrintBlob;
    private final MethodHandle settingsSetNondeterminismStrictness;
    private final MethodHandle settingsGetNondeterminismStrictness;
    private final MethodHandle runStart;
    private final MethodHandle runStartBlob;
    private final MethodHandle nextTestCase;
    private final MethodHandle runResult;
    private final MethodHandle runResultFree;
    private final MethodHandle runFree;
    private final MethodHandle testCaseFromBlob;
    private final MethodHandle testCaseFree;
    private final MethodHandle testCaseWantsOutput;
    private final MethodHandle testCaseWantsDetail;
    private final MethodHandle testCaseWantsObservation;
    private final MethodHandle testCaseSetObservationData;
    private final MethodHandle testCaseSetObservationMetadata;
    private final MemorySegment outputStderr;
    private final MethodHandle testCaseClone;
    private final MethodHandle testCaseSetWorker;
    private final MethodHandle testCaseBlock;
    private final MethodHandle note;
    private final MethodHandle testCasePrinter;
    private final MethodHandle printerNew;
    private final MethodHandle printerFree;
    private final MethodHandle printerText;
    private final MethodHandle printerBreakable;
    private final MethodHandle printerHardBreak;
    private final MethodHandle printerBeginGroup;
    private final MethodHandle printerEndGroup;
    private final MethodHandle printerReflow;
    private final MethodHandle printerBeginSpeculative;
    private final MethodHandle printerCommitSpeculative;
    private final MethodHandle printerAbortSpeculative;
    private final MethodHandle printerResolve;
    private final MethodHandle printerValue;
    private final MethodHandle printerValueResultFree;
    private final MethodHandle printerOptionsNew;
    private final MethodHandle printerOptionsSetMaxWidth;
    private final MethodHandle printerOptionsFree;
    private final MethodHandle printerIfBreak;
    private final MethodHandle printerComment;
    private final MethodHandle printerShiftIndent;
    private final MethodHandle printerDeferred;
    private final MethodHandle printerIsLive;
    private final MethodHandle generateBoolean;
    private final MethodHandle generateInteger;
    private final MethodHandle generateIntegerBig;
    private final MethodHandle generateFloat;
    private final MethodHandle generateBytes;
    private final MethodHandle generateBytesResultFree;
    private final MethodHandle generateString;
    private final MethodHandle ownedStringFree;
    private final MethodHandle generateDate;
    private final MethodHandle generateTime;
    private final MethodHandle generateDatetime;
    private final MethodHandle generateTimestamp;
    private final MethodHandle generateOffset;
    private final MethodHandle generateDuration;
    private final MethodHandle validateDate;
    private final MethodHandle validateTime;
    private final MethodHandle validateDatetime;
    private final MethodHandle validateTimestamp;
    private final MethodHandle validateOffset;
    private final MethodHandle validateDuration;
    private final MethodHandle generateTimezone;
    private final MethodHandle generateZonedDatetime;
    private final MethodHandle generateZonedDatetimeForZone;
    private final MethodHandle generateSpan;
    private final MethodHandle dateOptionsNew;
    private final MethodHandle dateOptionsFree;
    private final MethodHandle dateOptionsSetWeekdays;
    private final MethodHandle dateOptionsSetMonths;
    private final MethodHandle timezoneSpecNew;
    private final MethodHandle timezoneSpecFree;
    private final MethodHandle timezoneSpecSetNames;
    private final MethodHandle timezoneSpecSetLinks;
    private final MethodHandle timezoneSpecSetLegacy;
    private final MethodHandle timezoneSpecValidate;
    private final MethodHandle zonedSpecNew;
    private final MethodHandle zonedSpecFree;
    private final MethodHandle zonedSpecSetCivilBounds;
    private final MethodHandle zonedSpecSetInstantBounds;
    private final MethodHandle zonedSpecSetPrecision;
    private final MethodHandle zonedSpecSetImaginary;
    private final MethodHandle zonedSpecSetAmbiguous;
    private final MethodHandle zonedSpecValidate;
    private final MethodHandle spanSpecNew;
    private final MethodHandle spanSpecFree;
    private final MethodHandle spanSpecSetUnitBounds;
    private final MethodHandle spanSpecSetSign;
    private final MethodHandle spanSpecValidate;
    private final MethodHandle timezoneSpecSetSource;
    private final MethodHandle timezoneInfo;
    private final MethodHandle timezoneOffsetAt;
    private final MethodHandle timezoneResolve;
    private final MethodHandle zoneSourceNew;
    private final MethodHandle zoneSourceBundled;
    private final MethodHandle zoneSourceFree;
    private final MethodHandle zoneSourceAddTzif;
    private final MethodHandle zoneSourceAddZone;
    private final MethodHandle zoneSourceAddOracle;
    private final MethodHandle zoneSourceAddLink;
    private final MethodHandle zoneSourceDeclare;
    private final MethodHandle zoneSourceSetLoader;
    private final MethodHandle zoneSourceSetVersion;
    private final MethodHandle zoneSourceVersion;
    private final MethodHandle setDefaultZoneSource;
    private final MethodHandle contextSetError;
    private final MethodHandle tzdbVersion;
    private final MethodHandle generateUuid;
    private final MethodHandle generateIpv4;
    private final MethodHandle generateIpv6;
    private final MethodHandle stringGeneratorText;
    private final MethodHandle stringGeneratorRegex;
    private final MethodHandle stringGeneratorEmail;
    private final MethodHandle stringGeneratorUrl;
    private final MethodHandle stringGeneratorDomain;
    private final MethodHandle stringGeneratorFree;
    private final MethodHandle grammarBuilderNew;
    private final MethodHandle grammarBuilderFile;
    private final MethodHandle grammarBuilderProvide;
    private final MethodHandle grammarBuilderFree;
    private final MethodHandle grammarNew;
    private final MethodHandle grammarFree;
    private final MethodHandle grammarDrawNew;
    private final MethodHandle grammarDrawNext;
    private final MethodHandle grammarDrawProvide;
    private final MethodHandle grammarDrawResult;
    private final MethodHandle grammarDrawFree;
    private final MethodHandle startSpan;
    private final MethodHandle stopSpan;
    private final MethodHandle newCollection;
    private final MethodHandle collectionMore;
    private final MethodHandle collectionReject;
    private final MethodHandle collectionFree;
    private final MethodHandle newRepeat;
    private final MethodHandle repeatMore;
    private final MethodHandle repeatFailed;
    private final MethodHandle repeatFree;
    private final MethodHandle newPool;
    private final MethodHandle poolAdd;
    private final MethodHandle poolGenerate;
    private final MethodHandle poolRestore;
    private final MethodHandle poolFree;
    private final MethodHandle newRecursion;
    private final MethodHandle recursionBranch;
    private final MethodHandle recursionLeaf;
    private final MethodHandle recursionRetry;
    private final MethodHandle recursionFinish;
    private final MethodHandle recursionFree;
    private final MethodHandle newStateMachine;
    private final MethodHandle stateMachineAddRule;
    private final MethodHandle stateMachineAddInvariant;
    private final MethodHandle stateMachineStart;
    private final MethodHandle stateMachineNextGroup;
    private final MethodHandle stateMachineNextRule;
    private final MethodHandle stateMachineRuleRejected;
    private final MethodHandle stateMachineShouldCheckInvariant;
    private final MethodHandle stateMachineFree;
    private final MethodHandle pauseFaults;
    private final MethodHandle unpauseFaults;
    private final MethodHandle antithesisSetupComplete;
    private final MethodHandle target;
    private final MethodHandle event;
    private final MethodHandle eventValue;
    private final MethodHandle markComplete;
    private final MethodHandle runResultStatus;
    private final MethodHandle runResultError;
    private final MethodHandle runResultErrorKind;
    private final MethodHandle labelFromName;
    private final MethodHandle labelCombine;
    private final MethodHandle runResultFailureCount;
    private final MethodHandle runResultFailure;
    private final MethodHandle failureFree;
    private final MethodHandle failureReproductionBlob;
    private final MethodHandle failureOrigin;
    private final MethodHandle failureCaveat;
    private final MethodHandle failureOutput;
    private final MethodHandle failureDiagnostic;
    private final MethodHandle version;

    FfmLibhegel(Path libraryPath) {
        this.libArena = Arena.ofShared();
        this.linker = Linker.nativeLinker();
        SymbolLookup lookup;
        try {
            lookup = SymbolLookup.libraryLookup(libraryPath, libArena);
        } catch (IllegalArgumentException e) {
            libArena.close();
            throw new HegelException("Failed to open libhegel at " + libraryPath + ": " + e.getMessage());
        }

        // rc(ctx, args...) descriptors; the leading JAVA_INT is the hegel_result_t return.
        this.contextNew = h(linker, lookup, "hegel_context_new", FunctionDescriptor.of(ADDRESS));
        this.contextFree = h(linker, lookup, "hegel_context_free", FunctionDescriptor.of(JAVA_INT, ADDRESS));
        // Returns a hegel_string_t by value, so the downcall takes a SegmentAllocator first.
        this.contextLastError =
                h(linker, lookup, "hegel_context_last_error", FunctionDescriptor.of(STRING_LAYOUT, ADDRESS));
        this.settingsNew = h(linker, lookup, "hegel_settings_new", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.settingsFree = h(linker, lookup, "hegel_settings_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.settingsNewForProfile = h(
                linker,
                lookup,
                "hegel_settings_new_for_profile",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, STRING_LAYOUT, ADDRESS));
        this.settingsRegisterProfile = h(
                linker,
                lookup,
                "hegel_settings_register_profile",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, STRING_LAYOUT, ADDRESS));
        this.settingsSetFromString = h(
                linker,
                lookup,
                "hegel_settings_set_from_string",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, STRING_LAYOUT));
        this.setDefaultProfile =
                h(linker, lookup, "hegel_set_default_profile", FunctionDescriptor.of(JAVA_INT, ADDRESS, STRING_LAYOUT));
        this.settingsGetVerbosity = h(
                linker,
                lookup,
                "hegel_settings_get_verbosity",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetPhases = h(
                linker,
                lookup,
                "hegel_settings_get_phases",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetReportMultipleFailures = h(
                linker,
                lookup,
                "hegel_settings_get_report_multiple_failures",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetSeed = h(
                linker,
                lookup,
                "hegel_settings_get_seed",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetDerandomize = h(
                linker,
                lookup,
                "hegel_settings_get_derandomize",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetDatabase = h(
                linker,
                lookup,
                "hegel_settings_get_database",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetObservability = h(
                linker,
                lookup,
                "hegel_settings_get_observability",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetObservabilityPhases = h(
                linker,
                lookup,
                "hegel_settings_get_observability_phases",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsSetObservability = h(
                linker,
                lookup,
                "hegel_settings_set_observability",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsSetObservabilityPhases = h(
                linker,
                lookup,
                "hegel_settings_set_observability_phases",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.runSetObservabilityCallback = h(
                linker,
                lookup,
                "hegel_run_set_observability_callback",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.addObservabilityCallback = h(
                linker,
                lookup,
                "hegel_add_observability_callback",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, JAVA_BOOLEAN, ADDRESS));
        this.removeObservabilityCallback = h(
                linker,
                lookup,
                "hegel_remove_observability_callback",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.observeStub = linker.upcallStub(OBSERVE.bindTo(this), OBSERVE_DESC, libArena);
        this.releaseObserverStub = linker.upcallStub(RELEASE_OBSERVER.bindTo(this), LOADER_RELEASE_DESC, libArena);
        this.settingsGetSuppressHealthCheck = h(
                linker,
                lookup,
                "hegel_settings_get_suppress_health_check",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetStopOnFirstFailure = h(
                linker,
                lookup,
                "hegel_settings_get_stop_on_first_failure",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetShowStatistics = h(
                linker,
                lookup,
                "hegel_settings_get_show_statistics",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetUnboundedChoices = h(
                linker,
                lookup,
                "hegel_settings_get_unbounded_choices",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetBackend = h(
                linker,
                lookup,
                "hegel_settings_get_backend",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsSetStopOnFirstFailure = h(
                linker,
                lookup,
                "hegel_settings_set_stop_on_first_failure",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.settingsSetShowStatistics = h(
                linker,
                lookup,
                "hegel_settings_set_show_statistics",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.settingsSetUnboundedChoices = h(
                linker,
                lookup,
                "hegel_settings_set_unbounded_choices",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.settingsSetTestLocation = h(
                linker,
                lookup,
                "hegel_settings_set_test_location",
                FunctionDescriptor.of(
                        JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, JAVA_INT, STRING_LAYOUT, STRING_LAYOUT));
        this.settingsSetBackend = h(
                linker,
                lookup,
                "hegel_settings_set_backend",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.settingsSetTestCases = h(
                linker,
                lookup,
                "hegel_settings_set_test_cases",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.settingsSetVerbosity = h(
                linker,
                lookup,
                "hegel_settings_set_verbosity",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.settingsSetSeed = h(
                linker,
                lookup,
                "hegel_settings_set_seed",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_BOOLEAN));
        this.settingsSetDerandomize = h(
                linker,
                lookup,
                "hegel_settings_set_derandomize",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.settingsSetReportMultipleFailures = h(
                linker,
                lookup,
                "hegel_settings_set_report_multiple_failures",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.settingsSetDatabase = h(
                linker,
                lookup,
                "hegel_settings_set_database",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsSetDatabaseKey = h(
                linker,
                lookup,
                "hegel_settings_set_database_key",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsSetPhases = h(
                linker,
                lookup,
                "hegel_settings_set_phases",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.settingsSetSuppressHealthCheck = h(
                linker,
                lookup,
                "hegel_settings_set_suppress_health_check",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.settingsSetPrintBlob = h(
                linker,
                lookup,
                "hegel_settings_set_print_blob",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.settingsGetTestCases = h(
                linker,
                lookup,
                "hegel_settings_get_test_cases",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsGetPrintBlob = h(
                linker,
                lookup,
                "hegel_settings_get_print_blob",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.settingsSetNondeterminismStrictness = h(
                linker,
                lookup,
                "hegel_settings_set_nondeterminism_strictness",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.settingsGetNondeterminismStrictness = h(
                linker,
                lookup,
                "hegel_settings_get_nondeterminism_strictness",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.runStart = h(
                linker,
                lookup,
                "hegel_run_start",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.runStartBlob = h(
                linker,
                lookup,
                "hegel_run_start_blob",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, ADDRESS, ADDRESS, ADDRESS));
        this.nextTestCase =
                h(linker, lookup, "hegel_next_test_case", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.runResult =
                h(linker, lookup, "hegel_run_result", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.runResultFree =
                h(linker, lookup, "hegel_run_result_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.runFree = h(linker, lookup, "hegel_run_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.testCaseFromBlob = h(
                linker,
                lookup,
                "hegel_test_case_from_blob",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, ADDRESS, ADDRESS, ADDRESS));
        this.testCaseFree =
                h(linker, lookup, "hegel_test_case_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.testCaseWantsOutput = h(
                linker,
                lookup,
                "hegel_test_case_wants_output",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.testCaseWantsDetail = h(
                linker,
                lookup,
                "hegel_test_case_wants_detail",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.testCaseWantsObservation = h(
                linker,
                lookup,
                "hegel_test_case_wants_observation",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.testCaseSetObservationData = h(
                linker,
                lookup,
                "hegel_test_case_set_observation_data",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.testCaseSetObservationMetadata = h(
                linker,
                lookup,
                "hegel_test_case_set_observation_metadata",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.outputStderr = findSymbol(lookup, "hegel_output_stderr");
        this.testCaseClone =
                h(linker, lookup, "hegel_test_case_clone", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.testCaseSetWorker = h(
                linker,
                lookup,
                "hegel_test_case_set_worker",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.testCaseBlock = h(
                linker,
                lookup,
                "hegel_test_case_block",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.note = h(linker, lookup, "hegel_note", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.testCasePrinter = h(
                linker,
                lookup,
                "hegel_test_case_printer",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.printerNew =
                h(linker, lookup, "hegel_printer_new", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.printerFree = h(linker, lookup, "hegel_printer_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerText = h(
                linker, lookup, "hegel_printer_text", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.printerBreakable = h(
                linker,
                lookup,
                "hegel_printer_breakable",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.printerHardBreak =
                h(linker, lookup, "hegel_printer_hard_break", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerBeginGroup = h(
                linker,
                lookup,
                "hegel_printer_begin_group",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, STRING_LAYOUT));
        this.printerEndGroup = h(
                linker,
                lookup,
                "hegel_printer_end_group",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.printerReflow = h(
                linker,
                lookup,
                "hegel_printer_reflow",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.printerBeginSpeculative =
                h(linker, lookup, "hegel_printer_begin_speculative", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerCommitSpeculative = h(
                linker, lookup, "hegel_printer_commit_speculative", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerAbortSpeculative =
                h(linker, lookup, "hegel_printer_abort_speculative", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerResolve =
                h(linker, lookup, "hegel_printer_resolve", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerValue =
                h(linker, lookup, "hegel_printer_value", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.printerValueResultFree =
                h(linker, lookup, "hegel_printer_value_result_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerOptionsNew =
                h(linker, lookup, "hegel_printer_options_new", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerOptionsSetMaxWidth = h(
                linker,
                lookup,
                "hegel_printer_options_set_max_width",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.printerOptionsFree =
                h(linker, lookup, "hegel_printer_options_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.printerIfBreak = h(
                linker,
                lookup,
                "hegel_printer_if_break",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.printerComment = h(
                linker,
                lookup,
                "hegel_printer_comment",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.printerShiftIndent = h(
                linker,
                lookup,
                "hegel_printer_shift_indent",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.printerDeferred =
                h(linker, lookup, "hegel_printer_deferred", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.printerIsLive =
                h(linker, lookup, "hegel_printer_is_live", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.generateBoolean = h(
                linker,
                lookup,
                "hegel_generate_boolean",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_DOUBLE, JAVA_BOOLEAN, JAVA_BOOLEAN, ADDRESS));
        this.generateInteger = h(
                linker,
                lookup,
                "hegel_generate_integer",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG, ADDRESS));
        this.generateIntegerBig = h(
                linker,
                lookup,
                "hegel_generate_integer_big",
                FunctionDescriptor.of(
                        JAVA_INT, ADDRESS, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, JAVA_LONG, ADDRESS, JAVA_LONG,
                        ADDRESS));
        this.generateFloat = h(
                linker,
                lookup,
                "hegel_generate_float",
                FunctionDescriptor.of(
                        JAVA_INT,
                        ADDRESS,
                        ADDRESS,
                        JAVA_INT,
                        JAVA_DOUBLE,
                        JAVA_DOUBLE,
                        JAVA_BOOLEAN,
                        JAVA_BOOLEAN,
                        JAVA_BOOLEAN,
                        JAVA_BOOLEAN,
                        JAVA_DOUBLE,
                        ADDRESS));
        this.generateBytes = h(
                linker,
                lookup,
                "hegel_generate_bytes",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG, ADDRESS));
        this.generateBytesResultFree = h(
                linker, lookup, "hegel_generate_bytes_result_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.generateString = h(
                linker,
                lookup,
                "hegel_generate_string",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.ownedStringFree =
                h(linker, lookup, "hegel_owned_string_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.generateDate = h(
                linker,
                lookup,
                "hegel_generate_date",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, DATE_LAYOUT, DATE_LAYOUT, ADDRESS, ADDRESS));
        this.generateTime = h(
                linker,
                lookup,
                "hegel_generate_time",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, TIME_LAYOUT, TIME_LAYOUT, JAVA_INT, ADDRESS));
        this.generateDatetime = h(
                linker,
                lookup,
                "hegel_generate_datetime",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, DATETIME_LAYOUT, DATETIME_LAYOUT, JAVA_INT, ADDRESS));
        this.generateTimestamp = h(
                linker,
                lookup,
                "hegel_generate_timestamp",
                FunctionDescriptor.of(
                        JAVA_INT, ADDRESS, ADDRESS, TIMESTAMP_LAYOUT, TIMESTAMP_LAYOUT, JAVA_INT, ADDRESS));
        this.generateOffset = h(
                linker,
                lookup,
                "hegel_generate_offset",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT, JAVA_INT, JAVA_INT, JAVA_BOOLEAN, ADDRESS));
        this.generateDuration = h(
                linker,
                lookup,
                "hegel_generate_duration",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, DURATION_LAYOUT, DURATION_LAYOUT, JAVA_INT, ADDRESS));
        this.validateDate = h(
                linker,
                lookup,
                "hegel_validate_date",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, DATE_LAYOUT, DATE_LAYOUT, ADDRESS));
        this.validateTime = h(
                linker,
                lookup,
                "hegel_validate_time",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, TIME_LAYOUT, TIME_LAYOUT, JAVA_INT));
        this.validateDatetime = h(
                linker,
                lookup,
                "hegel_validate_datetime",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, DATETIME_LAYOUT, DATETIME_LAYOUT, JAVA_INT));
        this.validateTimestamp = h(
                linker,
                lookup,
                "hegel_validate_timestamp",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, TIMESTAMP_LAYOUT, TIMESTAMP_LAYOUT, JAVA_INT));
        this.validateOffset = h(
                linker,
                lookup,
                "hegel_validate_offset",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_INT, JAVA_INT, JAVA_INT, JAVA_BOOLEAN));
        this.validateDuration = h(
                linker,
                lookup,
                "hegel_validate_duration",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, DURATION_LAYOUT, DURATION_LAYOUT, JAVA_INT));
        this.generateTimezone = h(
                linker,
                lookup,
                "hegel_generate_timezone",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.generateZonedDatetime = h(
                linker,
                lookup,
                "hegel_generate_zoned_datetime",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.generateZonedDatetimeForZone = h(
                linker,
                lookup,
                "hegel_generate_zoned_datetime_for_zone",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, STRING_LAYOUT, ADDRESS, ADDRESS));
        this.generateSpan = h(
                linker,
                lookup,
                "hegel_generate_span",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.dateOptionsNew =
                h(linker, lookup, "hegel_date_options_new", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.dateOptionsFree =
                h(linker, lookup, "hegel_date_options_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.dateOptionsSetWeekdays = h(
                linker,
                lookup,
                "hegel_date_options_set_weekdays",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.dateOptionsSetMonths = h(
                linker,
                lookup,
                "hegel_date_options_set_months",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.timezoneSpecNew =
                h(linker, lookup, "hegel_timezone_spec_new", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.timezoneSpecFree =
                h(linker, lookup, "hegel_timezone_spec_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.timezoneSpecSetNames = h(
                linker,
                lookup,
                "hegel_timezone_spec_set_names",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, JAVA_LONG));
        this.timezoneSpecSetLinks = h(
                linker,
                lookup,
                "hegel_timezone_spec_set_links",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.timezoneSpecSetLegacy = h(
                linker,
                lookup,
                "hegel_timezone_spec_set_legacy",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.timezoneSpecValidate =
                h(linker, lookup, "hegel_timezone_spec_validate", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.zonedSpecNew =
                h(linker, lookup, "hegel_zoned_spec_new", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.zonedSpecFree =
                h(linker, lookup, "hegel_zoned_spec_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.zonedSpecSetCivilBounds = h(
                linker,
                lookup,
                "hegel_zoned_spec_set_civil_bounds",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, DATETIME_LAYOUT, DATETIME_LAYOUT));
        this.zonedSpecSetInstantBounds = h(
                linker,
                lookup,
                "hegel_zoned_spec_set_instant_bounds",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, TIMESTAMP_LAYOUT, TIMESTAMP_LAYOUT));
        this.zonedSpecSetPrecision = h(
                linker,
                lookup,
                "hegel_zoned_spec_set_precision",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.zonedSpecSetImaginary = h(
                linker,
                lookup,
                "hegel_zoned_spec_set_imaginary",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.zonedSpecSetAmbiguous = h(
                linker,
                lookup,
                "hegel_zoned_spec_set_ambiguous",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.zonedSpecValidate =
                h(linker, lookup, "hegel_zoned_spec_validate", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.spanSpecNew = h(linker, lookup, "hegel_span_spec_new", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.spanSpecFree =
                h(linker, lookup, "hegel_span_spec_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.spanSpecSetUnitBounds = h(
                linker,
                lookup,
                "hegel_span_spec_set_unit_bounds",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT, JAVA_LONG, JAVA_LONG));
        this.spanSpecSetSign = h(
                linker,
                lookup,
                "hegel_span_spec_set_sign",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        this.spanSpecValidate =
                h(linker, lookup, "hegel_span_spec_validate", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.timezoneSpecSetSource = h(
                linker,
                lookup,
                "hegel_timezone_spec_set_source",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.timezoneInfo = h(
                linker,
                lookup,
                "hegel_timezone_info_in",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, ADDRESS));
        this.timezoneOffsetAt = h(
                linker,
                lookup,
                "hegel_timezone_offset_at_in",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, TIMESTAMP_LAYOUT, ADDRESS));
        this.timezoneResolve = h(
                linker,
                lookup,
                "hegel_timezone_resolve_in",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, DATETIME_LAYOUT, ADDRESS));
        this.zoneSourceNew =
                h(linker, lookup, "hegel_zone_source_new", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.zoneSourceBundled =
                h(linker, lookup, "hegel_zone_source_bundled", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.zoneSourceFree =
                h(linker, lookup, "hegel_zone_source_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.zoneSourceAddTzif = h(
                linker,
                lookup,
                "hegel_zone_source_add_tzif",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, ADDRESS, JAVA_LONG));
        this.zoneSourceAddZone = h(
                linker,
                lookup,
                "hegel_zone_source_add_zone",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, ADDRESS));
        this.zoneSourceAddOracle = h(
                linker,
                lookup,
                "hegel_zone_source_add_oracle",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, ADDRESS));
        this.zoneSourceAddLink = h(
                linker,
                lookup,
                "hegel_zone_source_add_link",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT, STRING_LAYOUT));
        this.zoneSourceDeclare = h(
                linker,
                lookup,
                "hegel_zone_source_declare",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, JAVA_LONG));
        this.zoneSourceSetLoader = h(
                linker,
                lookup,
                "hegel_zone_source_set_loader",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.releaseLoaderStub = linker.upcallStub(RELEASE_LOADER.bindTo(this), LOADER_RELEASE_DESC, libArena);
        this.zoneSourceSetVersion = h(
                linker,
                lookup,
                "hegel_zone_source_set_version",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.zoneSourceVersion = h(
                linker,
                lookup,
                "hegel_zone_source_version",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.setDefaultZoneSource =
                h(linker, lookup, "hegel_set_default_zone_source", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.contextSetError =
                h(linker, lookup, "hegel_context_set_error", FunctionDescriptor.of(JAVA_INT, ADDRESS, STRING_LAYOUT));
        this.tzdbVersion = h(linker, lookup, "hegel_tzdb_version", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.generateUuid = h(
                linker,
                lookup,
                "hegel_generate_uuid",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BYTE, JAVA_BOOLEAN, ADDRESS));
        this.generateIpv4 =
                h(linker, lookup, "hegel_generate_ipv4", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.generateIpv6 =
                h(linker, lookup, "hegel_generate_ipv6", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.stringGeneratorText = h(
                linker,
                lookup,
                "hegel_string_generator_text",
                FunctionDescriptor.of(
                        JAVA_INT,
                        ADDRESS,
                        JAVA_LONG,
                        JAVA_LONG,
                        ADDRESS,
                        JAVA_INT,
                        JAVA_INT,
                        ADDRESS,
                        JAVA_LONG,
                        ADDRESS,
                        JAVA_LONG,
                        STRING_LAYOUT,
                        STRING_LAYOUT,
                        ADDRESS));
        this.stringGeneratorRegex = h(
                linker,
                lookup,
                "hegel_string_generator_regex",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, STRING_LAYOUT, JAVA_BOOLEAN, ADDRESS, ADDRESS));
        this.stringGeneratorEmail =
                h(linker, lookup, "hegel_string_generator_email", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.stringGeneratorUrl =
                h(linker, lookup, "hegel_string_generator_url", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.stringGeneratorDomain = h(
                linker,
                lookup,
                "hegel_string_generator_domain",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_LONG, ADDRESS));
        this.stringGeneratorFree =
                h(linker, lookup, "hegel_string_generator_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.grammarBuilderNew = h(
                linker,
                lookup,
                "hegel_grammar_builder_new",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, STRING_LAYOUT, ADDRESS));
        this.grammarBuilderFile = h(
                linker,
                lookup,
                "hegel_grammar_builder_file",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.grammarBuilderProvide = h(
                linker,
                lookup,
                "hegel_grammar_builder_provide",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.grammarBuilderFree =
                h(linker, lookup, "hegel_grammar_builder_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.grammarNew = h(
                linker,
                lookup,
                "hegel_grammar_new",
                FunctionDescriptor.of(
                        JAVA_INT, ADDRESS, ADDRESS, ADDRESS, JAVA_LONG, JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG,
                        ADDRESS));
        this.grammarFree = h(linker, lookup, "hegel_grammar_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.grammarDrawNew = h(
                linker,
                lookup,
                "hegel_grammar_draw_new",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.grammarDrawNext = h(
                linker,
                lookup,
                "hegel_grammar_draw_next",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.grammarDrawProvide = h(
                linker,
                lookup,
                "hegel_grammar_draw_provide",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.grammarDrawResult = h(
                linker,
                lookup,
                "hegel_grammar_draw_result",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.grammarDrawFree =
                h(linker, lookup, "hegel_grammar_draw_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.startSpan =
                h(linker, lookup, "hegel_start_span", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.stopSpan =
                h(linker, lookup, "hegel_stop_span", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_BOOLEAN));
        this.newCollection = h(
                linker,
                lookup,
                "hegel_new_collection",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG, ADDRESS));
        this.collectionMore = h(
                linker,
                lookup,
                "hegel_collection_more",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.collectionReject = h(
                linker,
                lookup,
                "hegel_collection_reject",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.collectionFree =
                h(linker, lookup, "hegel_collection_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_LONG));
        this.newRepeat =
                h(linker, lookup, "hegel_new_repeat", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.repeatMore = h(
                linker,
                lookup,
                "hegel_repeat_more",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.repeatFailed =
                h(linker, lookup, "hegel_repeat_failed", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.repeatFree = h(linker, lookup, "hegel_repeat_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_LONG));
        this.newPool = h(linker, lookup, "hegel_new_pool", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.poolAdd = h(
                linker,
                lookup,
                "hegel_pool_add",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.poolGenerate = h(
                linker,
                lookup,
                "hegel_pool_generate",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_BOOLEAN, ADDRESS));
        this.poolRestore = h(
                linker,
                lookup,
                "hegel_pool_restore",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG));
        this.poolFree = h(linker, lookup, "hegel_pool_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_LONG));
        this.newRecursion = h(
                linker,
                lookup,
                "hegel_new_recursion",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG, ADDRESS));
        this.recursionBranch = h(
                linker,
                lookup,
                "hegel_recursion_branch",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG, ADDRESS));
        this.recursionLeaf =
                h(linker, lookup, "hegel_recursion_leaf", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.recursionRetry = h(
                linker, lookup, "hegel_recursion_retry", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.recursionFinish = h(
                linker, lookup, "hegel_recursion_finish", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG));
        this.recursionFree =
                h(linker, lookup, "hegel_recursion_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_LONG));
        // State-machine handles cross as raw addresses (JAVA_LONG), like every other opaque handle.
        this.newStateMachine = h(
                linker,
                lookup,
                "hegel_new_state_machine",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG, JAVA_LONG, ADDRESS));
        this.stateMachineAddRule = h(
                linker,
                lookup,
                "hegel_state_machine_add_rule",
                FunctionDescriptor.of(
                        JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, STRING_LAYOUT, JAVA_DOUBLE, ADDRESS, JAVA_LONG));
        this.stateMachineAddInvariant = h(
                linker,
                lookup,
                "hegel_state_machine_add_invariant",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, STRING_LAYOUT, JAVA_BOOLEAN));
        this.stateMachineStart = h(
                linker,
                lookup,
                "hegel_state_machine_start",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.stateMachineNextGroup = h(
                linker,
                lookup,
                "hegel_state_machine_next_group",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, ADDRESS));
        this.stateMachineNextRule = h(
                linker,
                lookup,
                "hegel_state_machine_next_rule",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG, ADDRESS));
        this.stateMachineRuleRejected = h(
                linker,
                lookup,
                "hegel_state_machine_rule_rejected",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG));
        this.stateMachineShouldCheckInvariant = h(
                linker,
                lookup,
                "hegel_state_machine_should_check_invariant",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, JAVA_LONG, ADDRESS));
        this.stateMachineFree =
                h(linker, lookup, "hegel_state_machine_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, JAVA_LONG));
        this.pauseFaults = h(linker, lookup, "hegel_pause_faults", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.unpauseFaults =
                h(linker, lookup, "hegel_unpause_faults", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.antithesisSetupComplete =
                h(linker, lookup, "hegel_antithesis_setup_complete", FunctionDescriptor.of(JAVA_INT, ADDRESS));
        this.target = h(
                linker,
                lookup,
                "hegel_target",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_DOUBLE, STRING_LAYOUT));
        this.event = h(linker, lookup, "hegel_event", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, STRING_LAYOUT));
        this.eventValue = h(
                linker,
                lookup,
                "hegel_event_value",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_DOUBLE, STRING_LAYOUT));
        this.markComplete = h(
                linker,
                lookup,
                "hegel_mark_complete",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.runResultStatus = h(
                linker, lookup, "hegel_run_result_status", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.runResultError =
                h(linker, lookup, "hegel_run_result_error", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.runResultErrorKind = h(
                linker,
                lookup,
                "hegel_run_result_error_kind",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS));
        this.labelFromName = h(
                linker,
                lookup,
                "hegel_label_from_name",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, STRING_LAYOUT, ADDRESS));
        this.labelCombine = h(
                linker,
                lookup,
                "hegel_label_combine",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.runResultFailureCount = h(
                linker,
                lookup,
                "hegel_run_result_failure_count",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.runResultFailure = h(
                linker,
                lookup,
                "hegel_run_result_failure",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_LONG, ADDRESS));
        this.failureFree = h(linker, lookup, "hegel_failure_free", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.failureReproductionBlob = h(
                linker,
                lookup,
                "hegel_failure_reproduction_blob",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.failureOrigin =
                h(linker, lookup, "hegel_failure_origin", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.failureCaveat =
                h(linker, lookup, "hegel_failure_caveat", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.failureOutput =
                h(linker, lookup, "hegel_failure_output", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.failureDiagnostic = h(
                linker, lookup, "hegel_failure_diagnostic", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, ADDRESS));
        this.version = h(linker, lookup, "hegel_version", FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS));
        this.context = new ThreadLocal<>();
    }

    private static MethodHandle h(Linker linker, SymbolLookup lookup, String symbol, FunctionDescriptor desc) {
        return linker.downcallHandle(findSymbol(lookup, symbol), desc);
    }

    static MemorySegment findSymbol(SymbolLookup lookup, String symbol) {
        return lookup.find(symbol)
                .orElseThrow(() -> new HegelException("libhegel is missing symbol '"
                        + symbol
                        + "' (ABI/version mismatch). Rebuild or update the engine."));
    }

    /** Single point of FFI invocation and error wrapping. */
    static Object invoke(MethodHandle handle, Object... args) {
        try {
            return handle.invokeWithArguments(args);
        } catch (RuntimeException e) {
            throw e;
        } catch (Throwable t) {
            throw new HegelException("libhegel FFI call failed: " + t, t);
        }
    }

    private MemorySegment ctx() {
        ThreadContext c = context.get();
        if (c == null) {
            MemorySegment ctx = (MemorySegment) invoke(contextNew);
            liveContexts.incrementAndGet();
            c = new ThreadContext(ctx, CONTEXTS.register(Thread.currentThread(), () -> freeContext(ctx)));
            context.set(c);
        }
        return c.ctx();
    }

    private void freeContext(MemorySegment ctx) {
        invoke(contextFree, ctx);
        liveContexts.decrementAndGet();
    }

    /** How many threads' error contexts are currently allocated. */
    int liveContexts() {
        return liveContexts.get();
    }

    private static MemorySegment segment(long handle) {
        return MemorySegment.ofAddress(handle);
    }

    private int rc(MethodHandle handle, Object... args) {
        Object[] withCtx = new Object[args.length + 1];
        withCtx[0] = ctx();
        System.arraycopy(args, 0, withCtx, 1, args.length);
        return (Integer) invoke(handle, withCtx);
    }

    private void check(String op, int code) {
        if (code != Abi.OK) {
            throw new HegelException(
                    op + " failed (rc=" + code + "): " + java.util.Objects.toString(lastErrorMessage(), ""));
        }
    }

    /**
     * A by-value {@code hegel_string_t} of {@code s}'s UTF-8 bytes. {@code null} crosses as {@code
     * {NULL, 0}}, which the engine reads as an empty string (a zero length accepts any pointer).
     */
    private static MemorySegment str(Arena a, String s) {
        MemorySegment seg = a.allocate(STRING_LAYOUT); // zeroed: {NULL, 0}
        if (s != null) {
            byte[] bytes = s.getBytes(StandardCharsets.UTF_8);
            MemorySegment data = a.allocate(Math.max(bytes.length, 1));
            MemorySegment.copy(bytes, 0, data, JAVA_BYTE, 0, bytes.length);
            seg.set(ADDRESS, 0, data);
            seg.set(JAVA_LONG, LEN_OFFSET, bytes.length);
        }
        return seg;
    }

    /** A nullable {@code const hegel_string_t*}: {@code null} maps to NULL (absent), {@code ""} to present-and-empty. */
    private static MemorySegment strPtr(Arena a, String s) {
        return s == null ? MemorySegment.NULL : str(a, s);
    }

    /** A NULL-distinct {@code hegel_string_t[]}: {@code null} maps to NULL, an empty list to a valid pointer. */
    private static MemorySegment strArray(Arena a, List<String> strings) {
        if (strings == null) {
            return MemorySegment.NULL;
        }
        MemorySegment array = a.allocate(STRING_LAYOUT, Math.max(strings.size(), 1));
        for (int i = 0; i < strings.size(); i++) {
            MemorySegment.copy(
                    str(a, strings.get(i)), 0, array, i * STRING_LAYOUT.byteSize(), STRING_LAYOUT.byteSize());
        }
        return array;
    }

    /**
     * Read a {@code hegel_string_t} the engine filled in ({@code len} bytes of UTF-8, interior NULs
     * included). A NULL {@code data} pointer reads as {@code null}.
     */
    static String readString(MemorySegment string) {
        return string.get(ADDRESS, 0).address() == 0 ? null : new String(copyBuffer(string), StandardCharsets.UTF_8);
    }

    /** Read through a {@code const hegel_string_t*} out-slot: NULL (absent) reads as {@code null}. */
    static String readStringPtr(MemorySegment slot) {
        MemorySegment string = slot.get(ADDRESS, 0);
        return string.address() == 0 ? null : readString(string.reinterpret(STRING_LAYOUT.byteSize()));
    }

    /**
     * Bridge one line of engine output to the run's {@link Consumer}. An exception escaping an
     * upcall would tear down the VM, so every throwable is swallowed here.
     */
    static void emitLine(Consumer<String> output, MemorySegment userData, MemorySegment line, long len) {
        try {
            byte[] bytes = line.reinterpret(len).toArray(JAVA_BYTE);
            output.accept(new String(bytes, StandardCharsets.UTF_8));
        } catch (Throwable t) {
            // Deliberately dropped: output delivery must never unwind into the engine.
        }
    }

    /**
     * The {@code hegel_output_callback_t} for {@code output}: NULL (no destination) for {@code
     * null}, libhegel's {@code hegel_output_stderr} for {@link Libhegel#STDERR}, and otherwise an
     * upcall stub living as long as {@code arena}.
     */
    private MemorySegment callback(Arena arena, Consumer<String> output) {
        if (output == null) {
            return MemorySegment.NULL;
        }
        if (output == Libhegel.STDERR) {
            return outputStderr;
        }
        return linker.upcallStub(EMIT_LINE.bindTo(output), OUTPUT_CALLBACK_DESC, arena);
    }

    // --- settings ---

    @Override
    public int settingsNew(long[] out) {
        // The slot is zeroed on allocation and the engine writes it only on success, so a failed
        // call reports 0 (NULL) without a branch of its own.
        MemorySegment handle = Arena.ofAuto().allocate(ADDRESS);
        int code = rc(settingsNew, handle);
        out[0] = handle.get(ADDRESS, 0).address();
        return code;
    }

    @Override
    public int settingsNewForProfile(String name, long[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment handle = arena.allocate(ADDRESS);
            int code = rc(settingsNewForProfile, str(arena, name), handle);
            out[0] = handle.get(ADDRESS, 0).address();
            return code;
        }
    }

    @Override
    public int settingsRegisterProfile(String name, long s) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(settingsRegisterProfile, str(arena, name), segment(s));
        }
    }

    @Override
    public int setDefaultProfile(String name) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(setDefaultProfile, str(arena, name));
        }
    }

    @Override
    public int settingsGetVerbosity(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_INT);
        check("hegel_settings_get_verbosity", rc(settingsGetVerbosity, segment(s), out));
        return out.get(JAVA_INT, 0);
    }

    @Override
    public int settingsGetPhases(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_INT);
        check("hegel_settings_get_phases", rc(settingsGetPhases, segment(s), out));
        return out.get(JAVA_INT, 0);
    }

    @Override
    public boolean settingsGetReportMultipleFailures(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        check("hegel_settings_get_report_multiple_failures", rc(settingsGetReportMultipleFailures, segment(s), out));
        return out.get(JAVA_BOOLEAN, 0);
    }

    @Override
    public OptionalLong settingsGetSeed(long s) {
        MemorySegment seed = Arena.ofAuto().allocate(JAVA_LONG);
        MemorySegment hasSeed = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        check("hegel_settings_get_seed", rc(settingsGetSeed, segment(s), seed, hasSeed));
        return hasSeed.get(JAVA_BOOLEAN, 0) ? OptionalLong.of(seed.get(JAVA_LONG, 0)) : OptionalLong.empty();
    }

    @Override
    public boolean settingsGetDerandomize(long s) {
        return getBoolean("hegel_settings_get_derandomize", settingsGetDerandomize, s);
    }

    @Override
    public String settingsGetDatabase(long s) {
        MemorySegment out = Arena.ofAuto().allocate(ADDRESS);
        check("hegel_settings_get_database", rc(settingsGetDatabase, segment(s), out));
        return readStringPtr(out);
    }

    @Override
    public String settingsGetObservability(long s) {
        MemorySegment out = Arena.ofAuto().allocate(ADDRESS);
        check("hegel_settings_get_observability", rc(settingsGetObservability, segment(s), out));
        return readStringPtr(out);
    }

    @Override
    public int settingsGetObservabilityPhases(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_INT);
        check("hegel_settings_get_observability_phases", rc(settingsGetObservabilityPhases, segment(s), out));
        return out.get(JAVA_INT, 0);
    }

    @Override
    public int settingsGetSuppressHealthCheck(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_INT);
        check("hegel_settings_get_suppress_health_check", rc(settingsGetSuppressHealthCheck, segment(s), out));
        return out.get(JAVA_INT, 0);
    }

    @Override
    public boolean settingsGetStopOnFirstFailure(long s) {
        return getBoolean("hegel_settings_get_stop_on_first_failure", settingsGetStopOnFirstFailure, s);
    }

    @Override
    public boolean settingsGetShowStatistics(long s) {
        return getBoolean("hegel_settings_get_show_statistics", settingsGetShowStatistics, s);
    }

    @Override
    public boolean settingsGetUnboundedChoices(long s) {
        return getBoolean("hegel_settings_get_unbounded_choices", settingsGetUnboundedChoices, s);
    }

    @Override
    public int settingsGetBackend(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_INT);
        check("hegel_settings_get_backend", rc(settingsGetBackend, segment(s), out));
        return out.get(JAVA_INT, 0);
    }

    private boolean getBoolean(String op, MethodHandle getter, long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        check(op, rc(getter, segment(s), out));
        return out.get(JAVA_BOOLEAN, 0);
    }

    @Override
    public void settingsStopOnFirstFailure(long s, boolean yes) {
        check("hegel_settings_set_stop_on_first_failure", rc(settingsSetStopOnFirstFailure, segment(s), yes));
    }

    @Override
    public void settingsShowStatistics(long s, boolean yes) {
        check("hegel_settings_set_show_statistics", rc(settingsSetShowStatistics, segment(s), yes));
    }

    @Override
    public void settingsUnboundedChoices(long s, boolean yes) {
        check("hegel_settings_set_unbounded_choices", rc(settingsSetUnboundedChoices, segment(s), yes));
    }

    @Override
    public void settingsTestLocation(long s, String file, int beginLine, String className, String function) {
        try (Arena arena = Arena.ofConfined()) {
            check(
                    "hegel_settings_set_test_location",
                    rc(
                            settingsSetTestLocation,
                            segment(s),
                            str(arena, file),
                            beginLine,
                            str(arena, className),
                            str(arena, function)));
        }
    }

    @Override
    public void settingsFree(long s) {
        check("hegel_settings_free", rc(settingsFree, segment(s)));
    }

    @Override
    public void settingsBackend(long s, int backend) {
        check("hegel_settings_set_backend", rc(settingsSetBackend, segment(s), backend));
    }

    @Override
    public void settingsTestCases(long s, long n) {
        check("hegel_settings_set_test_cases", rc(settingsSetTestCases, segment(s), n));
    }

    @Override
    public void settingsVerbosity(long s, int v) {
        check("hegel_settings_set_verbosity", rc(settingsSetVerbosity, segment(s), v));
    }

    @Override
    public void settingsSeed(long s, long seed, boolean hasSeed) {
        check("hegel_settings_set_seed", rc(settingsSetSeed, segment(s), seed, hasSeed));
    }

    @Override
    public void settingsDerandomize(long s, boolean derandomize) {
        check("hegel_settings_set_derandomize", rc(settingsSetDerandomize, segment(s), derandomize));
    }

    @Override
    public void settingsReportMultipleFailures(long s, boolean yes) {
        check("hegel_settings_set_report_multiple_failures", rc(settingsSetReportMultipleFailures, segment(s), yes));
    }

    @Override
    public void settingsDatabase(long s, String path) {
        // libhegel copies the string during the call, so a per-call arena suffices.
        try (Arena arena = Arena.ofConfined()) {
            check("hegel_settings_set_database", rc(settingsSetDatabase, segment(s), strPtr(arena, path)));
        }
    }

    @Override
    public void settingsDatabaseKey(long s, String key) {
        try (Arena arena = Arena.ofConfined()) {
            check("hegel_settings_set_database_key", rc(settingsSetDatabaseKey, segment(s), strPtr(arena, key)));
        }
    }

    @Override
    public void settingsPhases(long s, int mask) {
        check("hegel_settings_set_phases", rc(settingsSetPhases, segment(s), mask));
    }

    @Override
    public void settingsObservability(long s, String observability) {
        try (Arena arena = Arena.ofConfined()) {
            check(
                    "hegel_settings_set_observability",
                    rc(settingsSetObservability, segment(s), strPtr(arena, observability)));
        }
    }

    @Override
    public void settingsObservabilityPhases(long s, int mask) {
        check("hegel_settings_set_observability_phases", rc(settingsSetObservabilityPhases, segment(s), mask));
    }

    @Override
    public void settingsSuppressHealthCheck(long s, int mask) {
        check("hegel_settings_set_suppress_health_check", rc(settingsSetSuppressHealthCheck, segment(s), mask));
    }

    @Override
    public void settingsPrintBlob(long s, boolean yes) {
        check("hegel_settings_set_print_blob", rc(settingsSetPrintBlob, segment(s), yes));
    }

    @Override
    public long settingsGetTestCases(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_LONG);
        check("hegel_settings_get_test_cases", rc(settingsGetTestCases, segment(s), out));
        return out.get(JAVA_LONG, 0);
    }

    @Override
    public boolean settingsGetPrintBlob(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        check("hegel_settings_get_print_blob", rc(settingsGetPrintBlob, segment(s), out));
        return out.get(JAVA_BOOLEAN, 0);
    }

    @Override
    public int settingsFromString(long s, String key, String value) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(settingsSetFromString, segment(s), str(arena, key), str(arena, value));
        }
    }

    @Override
    public void settingsNondeterminismStrictness(long s, int strictness) {
        check(
                "hegel_settings_set_nondeterminism_strictness",
                rc(settingsSetNondeterminismStrictness, segment(s), strictness));
    }

    @Override
    public int settingsGetNondeterminismStrictness(long s) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_INT);
        check("hegel_settings_get_nondeterminism_strictness", rc(settingsGetNondeterminismStrictness, segment(s), out));
        return out.get(JAVA_INT, 0);
    }

    // --- run lifecycle ---

    @Override
    public long runStart(long settings, Consumer<String> output) {
        Arena arena = Arena.ofConfined();
        MemorySegment callback = callback(arena, output);
        MemorySegment out = arena.allocate(ADDRESS);
        int code = rc(runStart, segment(settings), callback, MemorySegment.NULL, out);
        if (code != Abi.OK) {
            arena.close();
            throw new HegelException(
                    "hegel_run_start failed (rc=" + code + "): " + java.util.Objects.toString(lastErrorMessage(), ""));
        }
        long run = out.get(ADDRESS, 0).address();
        runArenas.put(run, arena);
        return run;
    }

    @Override
    public long runStartBlob(long settings, String blob, Consumer<String> output) {
        Arena arena = Arena.ofConfined();
        MemorySegment callback = callback(arena, output);
        MemorySegment out = arena.allocate(ADDRESS);
        int code = rc(runStartBlob, segment(settings), str(arena, blob), callback, MemorySegment.NULL, out);
        if (code != Abi.OK) {
            arena.close();
            throw new HegelException("hegel_run_start_blob failed (rc="
                    + code
                    + "): "
                    + java.util.Objects.toString(lastErrorMessage(), ""));
        }
        long run = out.get(ADDRESS, 0).address();
        runArenas.put(run, arena);
        return run;
    }

    @Override
    public void runSetObservabilityCallback(long run, Consumer<String> callback) {
        // The stub joins the run's arena, so it outlives the records hegel_run_free delivers.
        MemorySegment stub = callback(runArenas.get(run), callback);
        check(
                "hegel_run_set_observability_callback",
                rc(runSetObservabilityCallback, segment(run), stub, MemorySegment.NULL));
    }

    @Override
    public long addObservabilityCallback(ObservationListener listener, boolean allThreads, Runnable release) {
        long key = observerKeys.incrementAndGet();
        observers.put(key, new ObserverState(listener, release));
        check(
                "hegel_add_observability_callback",
                rc(
                        addObservabilityCallback,
                        observeStub,
                        MemorySegment.ofAddress(key),
                        allThreads,
                        releaseObserverStub));
        return key;
    }

    @Override
    public void removeObservabilityCallback(long registration) {
        check(
                "hegel_remove_observability_callback",
                rc(removeObservabilityCallback, observeStub, MemorySegment.ofAddress(registration)));
    }

    /** How many observation listeners the engine still holds. */
    int liveObservers() {
        return observers.size();
    }

    /**
     * {@code hegel_observability_callback_t}: hand one record to the listener keyed by {@code
     * userData}. An exception escaping an upcall would tear down the VM, so every throwable is
     * swallowed here.
     */
    static void observe(FfmLibhegel self, MemorySegment userData, MemorySegment record, long threadId) {
        try {
            self.observers.get(userData.address()).listener().observe(readString(record), threadId);
        } catch (Throwable t) {
            // Deliberately dropped: a listener must never unwind into the engine.
        }
    }

    /**
     * {@code hegel_observability_release_t}: the engine dropped the registration keyed by {@code
     * userData} and its last delivery has finished. Nothing may unwind into the engine.
     */
    static void releaseObserver(FfmLibhegel self, MemorySegment userData) {
        try {
            ObserverState state = self.observers.remove(userData.address());
            if (state.release() != null) {
                state.release().run();
            }
        } catch (Throwable t) {
            // Deliberately dropped: a release hook must never unwind into the engine.
        }
    }

    @Override
    public long nextTestCase(long run) {
        MemorySegment out = Arena.ofAuto().allocate(ADDRESS);
        check("hegel_next_test_case", rc(nextTestCase, segment(run), out));
        return out.get(ADDRESS, 0).address();
    }

    @Override
    public long runResult(long run) {
        MemorySegment out = Arena.ofAuto().allocate(ADDRESS);
        check("hegel_run_result", rc(runResult, segment(run), out));
        return out.get(ADDRESS, 0).address();
    }

    @Override
    public void runResultFree(long result) {
        check("hegel_run_result_free", rc(runResultFree, segment(result)));
    }

    @Override
    public void runFree(long run) {
        check("hegel_run_free", rc(runFree, segment(run)));
        Arena arena = runArenas.remove(run);
        arena.close();
    }

    @Override
    public int testCaseFromBlob(long settings, String blob, Consumer<String> output, long[] out) {
        Arena arena = Arena.ofShared();
        MemorySegment callback = callback(arena, output);
        MemorySegment outSeg = arena.allocate(ADDRESS);
        int code = rc(testCaseFromBlob, segment(settings), str(arena, blob), callback, MemorySegment.NULL, outSeg);
        if (code != Abi.OK) {
            arena.close();
            return code;
        }
        out[0] = outSeg.get(ADDRESS, 0).address();
        blobCaseArenas.put(out[0], arena);
        return code;
    }

    @Override
    public void testCaseFree(long tc) {
        check("hegel_test_case_free", rc(testCaseFree, segment(tc)));
        Arena arena = blobCaseArenas.remove(tc);
        if (arena != null) {
            arena.close();
        }
    }

    @Override
    public boolean testCaseWantsOutput(long tc) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        check("hegel_test_case_wants_output", rc(testCaseWantsOutput, segment(tc), out));
        return out.get(JAVA_BOOLEAN, 0);
    }

    @Override
    public boolean testCaseWantsDetail(long tc) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        check("hegel_test_case_wants_detail", rc(testCaseWantsDetail, segment(tc), out));
        return out.get(JAVA_BOOLEAN, 0);
    }

    @Override
    public boolean testCaseWantsObservation(long tc) {
        MemorySegment out = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        check("hegel_test_case_wants_observation", rc(testCaseWantsObservation, segment(tc), out));
        return out.get(JAVA_BOOLEAN, 0);
    }

    @Override
    public void testCaseSetObservationData(long tc, String arguments) {
        try (Arena arena = Arena.ofConfined()) {
            check(
                    "hegel_test_case_set_observation_data",
                    rc(testCaseSetObservationData, segment(tc), str(arena, arguments)));
        }
    }

    @Override
    public void testCaseSetObservationMetadata(long tc, String metadata) {
        try (Arena arena = Arena.ofConfined()) {
            check(
                    "hegel_test_case_set_observation_metadata",
                    rc(testCaseSetObservationMetadata, segment(tc), str(arena, metadata)));
        }
    }

    @Override
    public int testCaseClone(long tc, long[] out) {
        MemorySegment seg = Arena.ofAuto().allocate(ADDRESS);
        int code = rc(testCaseClone, segment(tc), seg);
        if (code == Abi.OK) {
            out[0] = seg.get(ADDRESS, 0).address();
        }
        return code;
    }

    @Override
    public void testCaseSetWorker(long tc, long workerIndex) {
        check("hegel_test_case_set_worker", rc(testCaseSetWorker, segment(tc), workerIndex));
    }

    @Override
    public int testCaseBlock(long tc, long indent, long[] out) {
        MemorySegment seg = Arena.ofAuto().allocate(ADDRESS);
        int code = rc(testCaseBlock, segment(tc), indent, seg);
        if (code == Abi.OK) {
            out[0] = seg.get(ADDRESS, 0).address();
        }
        return code;
    }

    @Override
    public int note(long tc, String text) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(note, segment(tc), str(arena, text));
        }
    }

    @Override
    public int testCasePrinter(long tc, long[] out) {
        MemorySegment seg = Arena.ofAuto().allocate(ADDRESS);
        int code = rc(testCasePrinter, segment(tc), MemorySegment.NULL, seg);
        if (code == Abi.OK) {
            out[0] = seg.get(ADDRESS, 0).address();
        }
        return code;
    }

    @Override
    public long printerNew() {
        return printerNew(0);
    }

    @Override
    public long printerNew(long options) {
        MemorySegment seg = Arena.ofAuto().allocate(ADDRESS);
        check("hegel_printer_new", rc(printerNew, segment(options), seg));
        return seg.get(ADDRESS, 0).address();
    }

    @Override
    public long printerOptionsNew() {
        MemorySegment seg = Arena.ofAuto().allocate(ADDRESS);
        check("hegel_printer_options_new", rc(printerOptionsNew, seg));
        return seg.get(ADDRESS, 0).address();
    }

    @Override
    public int printerOptionsSetMaxWidth(long options, long maxWidth) {
        return rc(printerOptionsSetMaxWidth, segment(options), maxWidth);
    }

    @Override
    public void printerOptionsFree(long options) {
        check("hegel_printer_options_free", rc(printerOptionsFree, segment(options)));
    }

    @Override
    public int printerIfBreak(long printer, String text) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(printerIfBreak, segment(printer), str(arena, text));
        }
    }

    @Override
    public int printerComment(long printer, String text) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(printerComment, segment(printer), str(arena, text));
        }
    }

    @Override
    public int printerShiftIndent(long printer, long delta) {
        return rc(printerShiftIndent, segment(printer), delta);
    }

    @Override
    public int printerDeferred(long printer, long[] out) {
        MemorySegment seg = Arena.ofAuto().allocate(ADDRESS);
        int code = rc(printerDeferred, segment(printer), seg);
        if (code == Abi.OK) {
            out[0] = seg.get(ADDRESS, 0).address();
        }
        return code;
    }

    @Override
    public int printerIsLive(long printer, boolean[] out) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        int code = rc(printerIsLive, segment(printer), seg);
        if (code == Abi.OK) {
            out[0] = seg.get(JAVA_BOOLEAN, 0);
        }
        return code;
    }

    @Override
    public void printerFree(long printer) {
        check("hegel_printer_free", rc(printerFree, segment(printer)));
    }

    @Override
    public int printerText(long printer, String text) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(printerText, segment(printer), str(arena, text));
        }
    }

    @Override
    public int printerBreakable(long printer, String sep) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(printerBreakable, segment(printer), str(arena, sep));
        }
    }

    @Override
    public int printerHardBreak(long printer) {
        return rc(printerHardBreak, segment(printer));
    }

    @Override
    public int printerBeginGroup(long printer, long indent, String open) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(printerBeginGroup, segment(printer), indent, str(arena, open));
        }
    }

    @Override
    public int printerEndGroup(long printer, String close) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(printerEndGroup, segment(printer), str(arena, close));
        }
    }

    @Override
    public int printerReflow(long printer, String text) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(printerReflow, segment(printer), MemorySegment.NULL, str(arena, text));
        }
    }

    @Override
    public int printerBeginSpeculative(long printer) {
        return rc(printerBeginSpeculative, segment(printer));
    }

    @Override
    public int printerCommitSpeculative(long printer) {
        return rc(printerCommitSpeculative, segment(printer));
    }

    @Override
    public int printerAbortSpeculative(long printer) {
        return rc(printerAbortSpeculative, segment(printer));
    }

    @Override
    public int printerResolve(long printer) {
        return rc(printerResolve, segment(printer));
    }

    @Override
    public int printerValue(long printer, String[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment result = arena.allocate(STRING_LAYOUT);
            int code = rc(printerValue, segment(printer), result);
            if (code == Abi.OK) {
                out[0] = new String(copyBuffer(result), StandardCharsets.UTF_8);
                check("hegel_printer_value_result_free", rc(printerValueResultFree, result));
            }
            return code;
        }
    }

    // --- draws ---

    @Override
    public int generateBoolean(long tc, double p, boolean[] out) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        int code = rc(generateBoolean, segment(tc), p, false, false, seg);
        if (code == Abi.OK) {
            out[0] = seg.get(JAVA_BOOLEAN, 0);
        }
        return code;
    }

    @Override
    public int generateInteger(long tc, long min, long max, long[] out) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(generateInteger, segment(tc), min, max, seg);
        if (code == Abi.OK) {
            out[0] = seg.get(JAVA_LONG, 0);
        }
        return code;
    }

    @Override
    public int generateIntegerBig(long tc, byte[] min, byte[] max, byte[][] out) {
        try (Arena arena = Arena.ofConfined()) {
            int cap = Math.max(min.length, max.length);
            MemorySegment minSeg = bytes(arena, min);
            MemorySegment maxSeg = bytes(arena, max);
            MemorySegment value = arena.allocate(Math.max(cap, 1));
            MemorySegment len = arena.allocate(JAVA_LONG);
            int code = rc(
                    generateIntegerBig,
                    segment(tc),
                    minSeg,
                    (long) min.length,
                    maxSeg,
                    (long) max.length,
                    value,
                    (long) cap,
                    len);
            if (code == Abi.OK) {
                out[0] = value.asSlice(0, len.get(JAVA_LONG, 0)).toArray(JAVA_BYTE);
            }
            return code;
        }
    }

    /** A copy of {@code data} in {@code a}, at least one byte long so it is never NULL. */
    private static MemorySegment bytes(Arena a, byte[] data) {
        MemorySegment seg = a.allocate(Math.max(data.length, 1));
        MemorySegment.copy(data, 0, seg, JAVA_BYTE, 0, data.length);
        return seg;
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
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_DOUBLE);
        int code = rc(
                generateFloat,
                segment(tc),
                width,
                min,
                max,
                allowNan,
                allowInfinity,
                excludeMin,
                excludeMax,
                smallestNonzeroMagnitude,
                seg);
        if (code == Abi.OK) {
            out[0] = seg.get(JAVA_DOUBLE, 0);
        }
        return code;
    }

    @Override
    public int generateBytes(long tc, long minSize, long maxSize, byte[][] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment result = arena.allocate(STRING_LAYOUT);
            int code = rc(generateBytes, segment(tc), minSize, maxSize, result);
            if (code == Abi.OK) {
                out[0] = copyBuffer(result);
                check("hegel_generate_bytes_result_free", rc(generateBytesResultFree, result));
            }
            return code;
        }
    }

    @Override
    public int generateString(long tc, long generator, String[] out) {
        try (Arena arena = Arena.ofConfined()) {
            // An owned string: {data, len} plus a NUL the length excludes, released with
            // hegel_owned_string_free once copied out.
            MemorySegment result = arena.allocate(STRING_LAYOUT);
            int code = rc(generateString, segment(tc), segment(generator), result);
            if (code == Abi.OK) {
                out[0] = takeOwnedString(result);
            }
            return code;
        }
    }

    /** Copy the {@code len} bytes an engine-filled {@code {data, len}} struct points at. */
    private static byte[] copyBuffer(MemorySegment result) {
        MemorySegment data = result.get(ADDRESS, 0);
        long len = result.get(JAVA_LONG, LEN_OFFSET);
        return data.reinterpret(len).toArray(JAVA_BYTE);
    }

    @Override
    public int generateDate(long tc, LocalDate min, LocalDate max, long options, LocalDate[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(DATE_LAYOUT);
            int code = rc(
                    generateDate,
                    segment(tc),
                    dateSegment(arena, min),
                    dateSegment(arena, max),
                    segment(options),
                    outSeg);
            if (code == Abi.OK) {
                out[0] = readDate(outSeg, 0);
            }
            return code;
        }
    }

    @Override
    public int generateTime(long tc, LocalTime min, LocalTime max, int precision, LocalTime[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(TIME_LAYOUT);
            int code =
                    rc(generateTime, segment(tc), timeSegment(arena, min), timeSegment(arena, max), precision, outSeg);
            if (code == Abi.OK) {
                out[0] = readTime(outSeg, 0);
            }
            return code;
        }
    }

    @Override
    public int generateDatetime(long tc, LocalDateTime min, LocalDateTime max, int precision, LocalDateTime[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(DATETIME_LAYOUT);
            int code = rc(
                    generateDatetime,
                    segment(tc),
                    datetimeSegment(arena, min),
                    datetimeSegment(arena, max),
                    precision,
                    outSeg);
            if (code == Abi.OK) {
                out[0] = readDatetime(outSeg, 0);
            }
            return code;
        }
    }

    @Override
    public int generateTimestamp(long tc, Instant min, Instant max, int precision, Instant[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(TIMESTAMP_LAYOUT);
            int code = rc(
                    generateTimestamp,
                    segment(tc),
                    timestampSegment(arena, min),
                    timestampSegment(arena, max),
                    precision,
                    outSeg);
            if (code == Abi.OK) {
                out[0] = readTimestamp(outSeg, 0);
            }
            return code;
        }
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
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(OFFSET_LAYOUT);
            int code = rc(generateOffset, segment(tc), minSeconds, maxSeconds, granularity, allowUnknown, outSeg);
            if (code == Abi.OK) {
                outSeconds[0] = outSeg.get(JAVA_INT, 0);
                outKnown[0] = outSeg.get(JAVA_BOOLEAN, 4);
            }
            return code;
        }
    }

    @Override
    public int generateDuration(long tc, Duration min, Duration max, int precision, Duration[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(DURATION_LAYOUT);
            int code = rc(
                    generateDuration,
                    segment(tc),
                    durationSegment(arena, min),
                    durationSegment(arena, max),
                    precision,
                    outSeg);
            if (code == Abi.OK) {
                out[0] = Duration.ofSeconds(outSeg.get(JAVA_LONG, 0), outSeg.get(JAVA_INT, 8));
            }
            return code;
        }
    }

    @Override
    public int validateDate(LocalDate min, LocalDate max, long options) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(validateDate, dateSegment(arena, min), dateSegment(arena, max), segment(options));
        }
    }

    @Override
    public int validateTime(LocalTime min, LocalTime max, int precision) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(validateTime, timeSegment(arena, min), timeSegment(arena, max), precision);
        }
    }

    @Override
    public int validateDatetime(LocalDateTime min, LocalDateTime max, int precision) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(validateDatetime, datetimeSegment(arena, min), datetimeSegment(arena, max), precision);
        }
    }

    @Override
    public int validateTimestamp(Instant min, Instant max, int precision) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(validateTimestamp, timestampSegment(arena, min), timestampSegment(arena, max), precision);
        }
    }

    @Override
    public int validateOffset(int minSeconds, int maxSeconds, int granularity, boolean allowUnknown) {
        return rc(validateOffset, minSeconds, maxSeconds, granularity, allowUnknown);
    }

    @Override
    public int validateDuration(Duration min, Duration max, int precision) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(validateDuration, durationSegment(arena, min), durationSegment(arena, max), precision);
        }
    }

    @Override
    public int generateTimezone(long tc, long spec, String[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment result = arena.allocate(STRING_LAYOUT);
            int code = rc(generateTimezone, segment(tc), segment(spec), result);
            if (code == Abi.OK) {
                out[0] = takeOwnedString(result);
            }
            return code;
        }
    }

    /** Copy an owned string out and release it with {@code hegel_owned_string_free}. */
    private String takeOwnedString(MemorySegment result) {
        String value = new String(copyBuffer(result), StandardCharsets.UTF_8);
        check("hegel_owned_string_free", rc(ownedStringFree, result));
        return value;
    }

    @Override
    public int generateZonedDatetime(long tc, long tzSpec, long zonedSpec, ZonedDatetime[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment value = arena.allocate(ZONED_LAYOUT);
            MemorySegment zone = arena.allocate(STRING_LAYOUT);
            int code = rc(generateZonedDatetime, segment(tc), segment(tzSpec), segment(zonedSpec), value, zone);
            if (code == Abi.OK) {
                out[0] = readZoned(takeOwnedString(zone), value);
            }
            return code;
        }
    }

    @Override
    public int generateZonedDatetimeForZone(long tc, long source, String name, long zonedSpec, ZonedDatetime[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment value = arena.allocate(ZONED_LAYOUT);
            int code = rc(
                    generateZonedDatetimeForZone,
                    segment(tc),
                    segment(source),
                    str(arena, name),
                    segment(zonedSpec),
                    value);
            if (code == Abi.OK) {
                out[0] = readZoned(name, value);
            }
            return code;
        }
    }

    private static ZonedDatetime readZoned(String zone, MemorySegment value) {
        return new ZonedDatetime(
                zone,
                readDatetime(value, 0),
                value.get(JAVA_INT, ZONED_OFFSET_SECONDS),
                value.get(JAVA_BOOLEAN, ZONED_OFFSET_KNOWN),
                value.get(JAVA_BOOLEAN, ZONED_FOLD),
                value.get(JAVA_INT, ZONED_KIND),
                value.get(JAVA_INT, ZONED_OFFSET_BEFORE),
                value.get(JAVA_INT, ZONED_OFFSET_AFTER),
                readTimestamp(value, ZONED_TIMESTAMP));
    }

    @Override
    public int generateSpan(long tc, long spec, long[] out10) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(SPAN_LAYOUT);
            int code = rc(generateSpan, segment(tc), segment(spec), outSeg);
            if (code == Abi.OK) {
                MemorySegment.copy(outSeg, JAVA_LONG, 0, out10, 0, SPAN_UNITS);
            }
            return code;
        }
    }

    // --- date options, time zone specs, zoned specs and span specs ---

    @Override
    public int dateOptionsNew(long[] out) {
        return handleConstructor(dateOptionsNew, out);
    }

    @Override
    public void dateOptionsFree(long options) {
        check("hegel_date_options_free", rc(dateOptionsFree, segment(options)));
    }

    @Override
    public int dateOptionsSetWeekdays(long options, int mask) {
        return rc(dateOptionsSetWeekdays, segment(options), mask);
    }

    @Override
    public int dateOptionsSetMonths(long options, int mask) {
        return rc(dateOptionsSetMonths, segment(options), mask);
    }

    @Override
    public int timezoneSpecNew(long[] out) {
        return handleConstructor(timezoneSpecNew, out);
    }

    @Override
    public void timezoneSpecFree(long spec) {
        check("hegel_timezone_spec_free", rc(timezoneSpecFree, segment(spec)));
    }

    @Override
    public int timezoneSpecSetNames(long spec, List<String> names) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(timezoneSpecSetNames, segment(spec), strArray(arena, names), (long) names.size());
        }
    }

    @Override
    public void timezoneSpecSetLinks(long spec, boolean links) {
        check("hegel_timezone_spec_set_links", rc(timezoneSpecSetLinks, segment(spec), links));
    }

    @Override
    public void timezoneSpecSetLegacy(long spec, boolean legacy) {
        check("hegel_timezone_spec_set_legacy", rc(timezoneSpecSetLegacy, segment(spec), legacy));
    }

    @Override
    public int timezoneSpecValidate(long spec) {
        return rc(timezoneSpecValidate, segment(spec));
    }

    @Override
    public int zonedSpecNew(long[] out) {
        return handleConstructor(zonedSpecNew, out);
    }

    @Override
    public void zonedSpecFree(long spec) {
        check("hegel_zoned_spec_free", rc(zonedSpecFree, segment(spec)));
    }

    @Override
    public int zonedSpecSetCivilBounds(long spec, LocalDateTime min, LocalDateTime max) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(zonedSpecSetCivilBounds, segment(spec), datetimeSegment(arena, min), datetimeSegment(arena, max));
        }
    }

    @Override
    public int zonedSpecSetInstantBounds(long spec, Instant min, Instant max) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(
                    zonedSpecSetInstantBounds,
                    segment(spec),
                    timestampSegment(arena, min),
                    timestampSegment(arena, max));
        }
    }

    @Override
    public int zonedSpecSetPrecision(long spec, int precision) {
        return rc(zonedSpecSetPrecision, segment(spec), precision);
    }

    @Override
    public int zonedSpecSetImaginary(long spec, int imaginary) {
        return rc(zonedSpecSetImaginary, segment(spec), imaginary);
    }

    @Override
    public int zonedSpecSetAmbiguous(long spec, int ambiguous) {
        return rc(zonedSpecSetAmbiguous, segment(spec), ambiguous);
    }

    @Override
    public int zonedSpecValidate(long spec) {
        return rc(zonedSpecValidate, segment(spec));
    }

    @Override
    public int spanSpecNew(long[] out) {
        return handleConstructor(spanSpecNew, out);
    }

    @Override
    public void spanSpecFree(long spec) {
        check("hegel_span_spec_free", rc(spanSpecFree, segment(spec)));
    }

    @Override
    public int spanSpecSetUnitBounds(long spec, int unit, long min, long max) {
        return rc(spanSpecSetUnitBounds, segment(spec), unit, min, max);
    }

    @Override
    public int spanSpecSetSign(long spec, int sign) {
        return rc(spanSpecSetSign, segment(spec), sign);
    }

    @Override
    public int spanSpecValidate(long spec) {
        return rc(spanSpecValidate, segment(spec));
    }

    @Override
    public int timezoneSpecSetSource(long spec, long source) {
        return rc(timezoneSpecSetSource, segment(spec), segment(source));
    }

    @Override
    public int timezoneInfo(long source, String name, TimezoneInfo[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(TIMEZONE_INFO_LAYOUT);
            int code = rc(timezoneInfo, segment(source), str(arena, name), outSeg);
            if (code == Abi.OK) {
                String primary = readString(outSeg.asSlice(INFO_PRIMARY_NAME, STRING_LAYOUT.byteSize()));
                out[0] = new TimezoneInfo(
                        outSeg.get(JAVA_BOOLEAN, 0),
                        primary == null ? "" : primary,
                        outSeg.get(JAVA_BOOLEAN, INFO_IS_LINK),
                        Short.toUnsignedInt(outSeg.get(JAVA_SHORT, INFO_RANK)),
                        outSeg.get(JAVA_INT, INFO_TAGS));
            }
            return code;
        }
    }

    @Override
    public int timezoneOffsetAt(long source, String name, Instant instant, TimezoneOffset[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(TIMEZONE_OFFSET_LAYOUT);
            int code =
                    rc(timezoneOffsetAt, segment(source), str(arena, name), timestampSegment(arena, instant), outSeg);
            if (code == Abi.OK) {
                out[0] = new TimezoneOffset(
                        outSeg.get(JAVA_INT, 0),
                        outSeg.get(JAVA_BOOLEAN, 4),
                        outSeg.get(JAVA_BOOLEAN, 5),
                        readString(outSeg.asSlice(8, STRING_LAYOUT.byteSize())));
            }
            return code;
        }
    }

    @Override
    public int timezoneResolve(long source, String name, LocalDateTime civil, TimezoneResolution[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(RESOLUTION_LAYOUT);
            int code = rc(timezoneResolve, segment(source), str(arena, name), datetimeSegment(arena, civil), outSeg);
            if (code == Abi.OK) {
                out[0] = new TimezoneResolution(
                        outSeg.get(JAVA_INT, 0),
                        outSeg.get(JAVA_INT, 4),
                        outSeg.get(JAVA_INT, 8),
                        outSeg.get(JAVA_INT, 12),
                        outSeg.get(JAVA_BOOLEAN, 16),
                        readTimestamp(outSeg, 24));
            }
            return code;
        }
    }

    // --- zone sources ---

    @Override
    public int zoneSourceNew(long[] out) {
        return handleConstructor(zoneSourceNew, out);
    }

    @Override
    public int zoneSourceBundled(long[] out) {
        return handleConstructor(zoneSourceBundled, out);
    }

    @Override
    public void zoneSourceFree(long source) {
        check("hegel_zone_source_free", rc(zoneSourceFree, segment(source)));
    }

    @Override
    public int zoneSourceAddTzif(long source, String name, byte[] tzif) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment bytes = arena.allocate(Math.max(tzif.length, 1));
            MemorySegment.copy(tzif, 0, bytes, JAVA_BYTE, 0, tzif.length);
            return rc(zoneSourceAddTzif, segment(source), str(arena, name), bytes, (long) tzif.length);
        }
    }

    @Override
    public int zoneSourceAddZone(long source, String name, ZoneData data) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment seg = arena.allocate(ZONE_DATA_LAYOUT);
            writeZoneType(arena, seg, 0, data.initial());
            List<ZoneTransition> transitions = data.transitions();
            MemorySegment array = arena.allocate(ZONE_TRANSITION_LAYOUT, Math.max(transitions.size(), 1));
            for (int i = 0; i < transitions.size(); i++) {
                long base = i * ZONE_TRANSITION_LAYOUT.byteSize();
                array.set(JAVA_LONG, base, transitions.get(i).instant());
                writeZoneType(arena, array, base + 8, transitions.get(i).type());
            }
            seg.set(ADDRESS, DATA_TRANSITIONS, array);
            seg.set(JAVA_LONG, DATA_COUNT, transitions.size());
            seg.set(JAVA_INT, DATA_AFTER, data.after());
            writeZoneType(arena, seg, DATA_STANDARD, data.standard());
            seg.set(JAVA_BOOLEAN, DATA_HAS_DST, data.hasDst());
            writeZoneType(arena, seg, DATA_DST, data.dst());
            writeRuleDate(seg, DATA_DST_START, data.dstStart());
            writeRuleDate(seg, DATA_DST_END, data.dstEnd());
            seg.set(JAVA_INT, DATA_LAST_YEAR, data.lastYear());
            return rc(zoneSourceAddZone, segment(source), str(arena, name), seg);
        }
    }

    private static void writeZoneType(Arena arena, MemorySegment seg, long offset, ZoneType type) {
        seg.set(JAVA_INT, offset, type.utoff());
        seg.set(JAVA_BOOLEAN, offset + 4, type.isDst());
        MemorySegment.copy(str(arena, type.abbreviation()), 0, seg, offset + 8, STRING_LAYOUT.byteSize());
    }

    private static void writeRuleDate(MemorySegment seg, long offset, ZoneRuleDate date) {
        seg.set(JAVA_INT, offset, date.kind());
        seg.set(JAVA_SHORT, offset + 4, (short) date.day());
        seg.set(JAVA_BYTE, offset + 6, (byte) date.month());
        seg.set(JAVA_BYTE, offset + 7, (byte) date.week());
        seg.set(JAVA_BYTE, offset + 8, (byte) date.weekday());
        seg.set(JAVA_INT, offset + 12, date.time());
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
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment oracle = arena.allocate(ORACLE_LAYOUT);
            oracle.set(
                    ADDRESS,
                    0,
                    linker.upcallStub(ZONE_TYPE_AT.bindTo(this).bindTo(typeAt).bindTo(arena), OFFSET_FN_DESC, arena));
            oracle.set(
                    ADDRESS,
                    ADDRESS.byteSize(),
                    nextTransition == null
                            ? MemorySegment.NULL
                            : linker.upcallStub(
                                    NEXT_ZONE_TRANSITION.bindTo(this).bindTo(nextTransition),
                                    NEXT_TRANSITION_FN_DESC,
                                    arena));
            oracle.set(JAVA_INT, 3 * ADDRESS.byteSize(), firstYear);
            oracle.set(JAVA_INT, 3 * ADDRESS.byteSize() + 4, lastYear);
            oracle.set(JAVA_INT, 3 * ADDRESS.byteSize() + 8, after);
            return rc(zoneSourceAddOracle, segment(source), str(arena, name), oracle);
        }
    }

    @Override
    public int zoneSourceAddLink(long source, String name, String target) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(zoneSourceAddLink, segment(source), str(arena, name), str(arena, target));
        }
    }

    @Override
    public int zoneSourceDeclare(long source, List<String> names) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(zoneSourceDeclare, segment(source), strArray(arena, names), (long) names.size());
        }
    }

    @Override
    public int zoneSourceSetLoader(long source, ZoneLoader loader, Runnable release) {
        if (loader == null) {
            return rc(zoneSourceSetLoader, segment(source), MemorySegment.NULL, MemorySegment.NULL, MemorySegment.NULL);
        }
        long key = loaderKeys.incrementAndGet();
        Arena arena = Arena.ofShared();
        loaders.put(key, new LoaderState(arena, release));
        MemorySegment stub = linker.upcallStub(LOAD_ZONE.bindTo(this).bindTo(loader), LOADER_DESC, arena);
        // The stub goes by address: passing the segment would hold its arena open for the call,
        // and a call that fails releases the loader, which closes the arena, before it returns.
        return rc(
                zoneSourceSetLoader,
                segment(source),
                MemorySegment.ofAddress(stub.address()),
                MemorySegment.ofAddress(key),
                releaseLoaderStub);
    }

    /** How many loaders the engine still holds, each with a live upcall stub. */
    int liveLoaders() {
        return loaders.size();
    }

    /**
     * {@code hegel_zone_loader_release_t}: the engine dropped the loader keyed by {@code userData},
     * so its upcall stub is freed and its release hook run. Nothing may unwind into the engine.
     */
    static void releaseLoader(FfmLibhegel self, MemorySegment userData) {
        try {
            LoaderState state = self.loaders.remove(userData.address());
            state.arena().close();
            if (state.release() != null) {
                state.release().run();
            }
        } catch (Throwable t) {
            // Deliberately dropped: a release hook must never unwind into the engine.
        }
    }

    @Override
    public int zoneSourceSetVersion(long source, String version) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(zoneSourceSetVersion, segment(source), str(arena, version));
        }
    }

    @Override
    public String zoneSourceVersion(long source) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment seg = arena.allocate(STRING_LAYOUT);
            check("hegel_zone_source_version", rc(zoneSourceVersion, segment(source), seg));
            return readString(seg);
        }
    }

    @Override
    public void setDefaultZoneSource(long source) {
        check("hegel_set_default_zone_source", rc(setDefaultZoneSource, segment(source)));
    }

    /**
     * Run a zone source callback's Java body on the context libhegel passed it: the binding's calls
     * made from the body report to that context, and a throwable becomes its error message.
     */
    private int callback(MemorySegment ctx, Runnable body) {
        ThreadContext saved = context.get();
        context.set(new ThreadContext(ctx, null));
        try {
            return ZoneCallbacks.guard(body, message -> rc(contextSetError, str(Arena.ofAuto(), message)));
        } finally {
            context.set(saved);
        }
    }

    static int loadZone(
            FfmLibhegel self,
            ZoneLoader loader,
            MemorySegment userData,
            MemorySegment ctx,
            MemorySegment source,
            MemorySegment name) {
        return self.callback(ctx, () -> loader.load(source.address(), readString(name)));
    }

    static int zoneTypeAt(
            FfmLibhegel self,
            ZoneOffsetOracle oracle,
            Arena arena,
            MemorySegment userData,
            MemorySegment ctx,
            long instant,
            MemorySegment out) {
        return self.callback(
                ctx,
                () -> writeZoneType(arena, out.reinterpret(ZONE_TYPE_LAYOUT.byteSize()), 0, oracle.typeAt(instant)));
    }

    static int nextZoneTransition(
            FfmLibhegel self,
            ZoneTransitionOracle oracle,
            MemorySegment userData,
            MemorySegment ctx,
            long after,
            MemorySegment outFound,
            MemorySegment outInstant) {
        return self.callback(ctx, () -> {
            OptionalLong next = oracle.nextTransition(after);
            outFound.reinterpret(1).set(JAVA_BOOLEAN, 0, next.isPresent());
            outInstant.reinterpret(8).set(JAVA_LONG, 0, next.orElse(0));
        });
    }

    private static MemorySegment dateSegment(Arena arena, LocalDate date) {
        MemorySegment seg = arena.allocate(DATE_LAYOUT);
        writeDate(seg, 0, date);
        return seg;
    }

    private static MemorySegment timeSegment(Arena arena, LocalTime time) {
        MemorySegment seg = arena.allocate(TIME_LAYOUT);
        writeTime(seg, 0, time);
        return seg;
    }

    private static MemorySegment datetimeSegment(Arena arena, LocalDateTime dt) {
        MemorySegment seg = arena.allocate(DATETIME_LAYOUT);
        writeDate(seg, 0, dt.toLocalDate());
        writeTime(seg, DATE_LAYOUT.byteSize(), dt.toLocalTime());
        return seg;
    }

    private static LocalDateTime readDatetime(MemorySegment seg, long offset) {
        return LocalDateTime.of(readDate(seg, offset), readTime(seg, offset + DATE_LAYOUT.byteSize()));
    }

    private static MemorySegment timestampSegment(Arena arena, Instant instant) {
        MemorySegment seg = arena.allocate(TIMESTAMP_LAYOUT);
        seg.set(JAVA_LONG, 0, instant.getEpochSecond());
        seg.set(JAVA_INT, 8, instant.getNano());
        return seg;
    }

    private static Instant readTimestamp(MemorySegment seg, long offset) {
        return Instant.ofEpochSecond(seg.get(JAVA_LONG, offset), seg.get(JAVA_INT, offset + 8));
    }

    /**
     * A {@code hegel_duration_t}: a {@link Duration} carries a non-negative nanosecond adjustment
     * on a floored second count, where the engine's seconds and nanoseconds share a sign.
     */
    private static MemorySegment durationSegment(Arena arena, Duration duration) {
        MemorySegment seg = arena.allocate(DURATION_LAYOUT);
        long seconds = duration.getSeconds();
        int nanos = duration.getNano();
        if (seconds < 0 && nanos > 0) {
            seconds += 1;
            nanos -= 1_000_000_000;
        }
        seg.set(JAVA_LONG, 0, seconds);
        seg.set(JAVA_INT, 8, nanos);
        return seg;
    }

    private static void writeDate(MemorySegment seg, long offset, LocalDate date) {
        seg.set(JAVA_INT, offset, date.getYear());
        seg.set(JAVA_BYTE, offset + 4, (byte) date.getMonthValue());
        seg.set(JAVA_BYTE, offset + 5, (byte) date.getDayOfMonth());
    }

    private static LocalDate readDate(MemorySegment seg, long offset) {
        return LocalDate.of(seg.get(JAVA_INT, offset), seg.get(JAVA_BYTE, offset + 4), seg.get(JAVA_BYTE, offset + 5));
    }

    private static void writeTime(MemorySegment seg, long offset, LocalTime time) {
        seg.set(JAVA_BYTE, offset, (byte) time.getHour());
        seg.set(JAVA_BYTE, offset + 1, (byte) time.getMinute());
        seg.set(JAVA_BYTE, offset + 2, (byte) time.getSecond());
        seg.set(JAVA_INT, offset + 4, time.getNano());
    }

    private static LocalTime readTime(MemorySegment seg, long offset) {
        return LocalTime.of(
                seg.get(JAVA_BYTE, offset),
                seg.get(JAVA_BYTE, offset + 1),
                seg.get(JAVA_BYTE, offset + 2),
                seg.get(JAVA_INT, offset + 4));
    }

    @Override
    public int generateUuid(long tc, int version, boolean hasVersion, byte[] out16) {
        return fixedBytesDraw(seg -> rc(generateUuid, segment(tc), (byte) version, hasVersion, seg), out16);
    }

    @Override
    public int generateIpv4(long tc, byte[] out4) {
        return fixedBytesDraw(seg -> rc(generateIpv4, segment(tc), seg), out4);
    }

    @Override
    public int generateIpv6(long tc, byte[] out16) {
        return fixedBytesDraw(seg -> rc(generateIpv6, segment(tc), seg), out16);
    }

    @FunctionalInterface
    private interface BytesDraw {
        int run(MemorySegment out);
    }

    /** Run a draw writing into a fixed-size byte buffer, copying it out on success. */
    private static int fixedBytesDraw(BytesDraw draw, byte[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment seg = arena.allocate(out.length);
            int code = draw.run(seg);
            if (code == Abi.OK) {
                MemorySegment.copy(seg, JAVA_BYTE, 0, out, 0, out.length);
            }
            return code;
        }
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
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(ADDRESS);
            int code = rc(
                    stringGeneratorText,
                    minSize,
                    maxSize,
                    strPtr(arena, codec),
                    (int) minCodepoint,
                    (int) maxCodepoint,
                    strArray(arena, categories),
                    categories == null ? 0L : (long) categories.size(),
                    strArray(arena, excludeCategories),
                    excludeCategories == null ? 0L : (long) excludeCategories.size(),
                    str(arena, includeCharacters),
                    str(arena, excludeCharacters),
                    outSeg);
            // Read the (zero-initialised) out slot unconditionally: callers check the return code
            // before using it.
            out[0] = outSeg.get(ADDRESS, 0).address();
            return code;
        }
    }

    @Override
    public int stringGeneratorRegex(String pattern, boolean fullmatch, long alphabet, long[] out) {
        try (Arena arena = Arena.ofConfined()) {
            // The pattern crosses as a length-delimited string, so it may contain NUL, which
            // Python's `re` accepts.
            MemorySegment outSeg = arena.allocate(ADDRESS);
            int code = rc(stringGeneratorRegex, str(arena, pattern), fullmatch, segment(alphabet), outSeg);
            out[0] = outSeg.get(ADDRESS, 0).address();
            return code;
        }
    }

    @Override
    public int stringGeneratorEmail(long[] out) {
        return handleConstructor(stringGeneratorEmail, out);
    }

    @Override
    public int stringGeneratorUrl(long[] out) {
        return handleConstructor(stringGeneratorUrl, out);
    }

    /** Run a no-argument string-generator constructor. */
    private int handleConstructor(MethodHandle constructor, long[] out) {
        MemorySegment outSeg = Arena.ofAuto().allocate(ADDRESS);
        int code = rc(constructor, outSeg);
        out[0] = outSeg.get(ADDRESS, 0).address();
        return code;
    }

    @Override
    public int stringGeneratorDomain(long maxLength, long[] out) {
        MemorySegment outSeg = Arena.ofAuto().allocate(ADDRESS);
        int code = rc(stringGeneratorDomain, maxLength, outSeg);
        out[0] = outSeg.get(ADDRESS, 0).address();
        return code;
    }

    @Override
    public void stringGeneratorFree(long generator) {
        check("hegel_string_generator_free", rc(stringGeneratorFree, segment(generator)));
    }

    @Override
    public int grammarBuilderNew(String text, long[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(ADDRESS);
            int code = rc(grammarBuilderNew, str(arena, text), outSeg);
            out[0] = outSeg.get(ADDRESS, 0).address();
            return code;
        }
    }

    @Override
    public int grammarBuilderFile(long builder, long index, String[] outPath) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment path = arena.allocate(STRING_LAYOUT);
            int code = rc(grammarBuilderFile, segment(builder), index, path);
            outPath[0] = readString(path);
            return code;
        }
    }

    @Override
    public int grammarBuilderProvide(long builder, long index, String text) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(grammarBuilderProvide, segment(builder), index, strPtr(arena, text));
        }
    }

    @Override
    public void grammarBuilderFree(long builder) {
        check("hegel_grammar_builder_free", rc(grammarBuilderFree, segment(builder)));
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
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(ADDRESS);
            int code = rc(
                    grammarNew,
                    segment(builder),
                    strPtr(arena, start),
                    maxSize,
                    maxDepth,
                    segment(alphabet),
                    strArray(arena, explicitNames),
                    (long) explicitNames.size(),
                    outSeg);
            out[0] = outSeg.get(ADDRESS, 0).address();
            return code;
        }
    }

    @Override
    public void grammarFree(long grammar) {
        check("hegel_grammar_free", rc(grammarFree, segment(grammar)));
    }

    @Override
    public long grammarDrawNew(long grammar, long maxSize) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(ADDRESS);
            check("hegel_grammar_draw_new", rc(grammarDrawNew, segment(grammar), maxSize, outSeg));
            return outSeg.get(ADDRESS, 0).address();
        }
    }

    @Override
    public int grammarDrawNext(long tc, long draw, long[] outTerminal) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment outSeg = arena.allocate(JAVA_LONG);
            int code = rc(grammarDrawNext, segment(tc), segment(draw), outSeg);
            outTerminal[0] = outSeg.get(JAVA_LONG, 0);
            return code;
        }
    }

    @Override
    public int grammarDrawProvide(long draw, String value) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(grammarDrawProvide, segment(draw), str(arena, value));
        }
    }

    @Override
    public int grammarDrawResult(long draw, String[] out) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment result = arena.allocate(STRING_LAYOUT);
            int code = rc(grammarDrawResult, segment(draw), result);
            if (code == Abi.OK) {
                out[0] = new String(copyBuffer(result), StandardCharsets.UTF_8);
                check("hegel_owned_string_free", rc(ownedStringFree, result));
            }
            return code;
        }
    }

    @Override
    public void grammarDrawFree(long draw) {
        check("hegel_grammar_draw_free", rc(grammarDrawFree, segment(draw)));
    }

    // --- structure ---

    @Override
    public int startSpan(long tc, long label) {
        return rc(startSpan, segment(tc), label);
    }

    @Override
    public int stopSpan(long tc, boolean discard) {
        return rc(stopSpan, segment(tc), discard);
    }

    @Override
    public int newCollection(long tc, long minSize, long maxSize, long[] outId) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(newCollection, segment(tc), minSize, maxSize, seg);
        outId[0] = seg.get(JAVA_LONG, 0);
        return code;
    }

    @Override
    public int collectionMore(long tc, long id, boolean[] outMore) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        int code = rc(collectionMore, segment(tc), id, seg);
        if (code == Abi.OK) {
            outMore[0] = seg.get(JAVA_BOOLEAN, 0);
        }
        return code;
    }

    @Override
    public int collectionReject(long tc, long id, String why) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(collectionReject, segment(tc), id, strPtr(arena, why));
        }
    }

    @Override
    public void collectionFree(long id) {
        check("hegel_collection_free", rc(collectionFree, id));
    }

    @Override
    public int newRepeat(long tc, long[] outId) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(newRepeat, segment(tc), seg);
        outId[0] = seg.get(JAVA_LONG, 0);
        return code;
    }

    @Override
    public int repeatMore(long tc, long id, boolean[] outMore) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        int code = rc(repeatMore, segment(tc), id, seg);
        if (code == Abi.OK) {
            outMore[0] = seg.get(JAVA_BOOLEAN, 0);
        }
        return code;
    }

    @Override
    public int repeatFailed(long tc, long id) {
        return rc(repeatFailed, segment(tc), id);
    }

    @Override
    public void repeatFree(long id) {
        check("hegel_repeat_free", rc(repeatFree, id));
    }

    @Override
    public int newPool(long tc, long[] outId) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(newPool, segment(tc), seg);
        outId[0] = seg.get(JAVA_LONG, 0);
        return code;
    }

    @Override
    public int poolAdd(long tc, long poolId, long[] outVariableId) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(poolAdd, segment(tc), poolId, seg);
        outVariableId[0] = seg.get(JAVA_LONG, 0);
        return code;
    }

    @Override
    public int poolGenerate(long tc, long poolId, boolean consume, long[] outVariableId) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(poolGenerate, segment(tc), poolId, consume, seg);
        outVariableId[0] = seg.get(JAVA_LONG, 0);
        return code;
    }

    @Override
    public int poolRestore(long tc, long poolId, long variableId) {
        return rc(poolRestore, segment(tc), poolId, variableId);
    }

    @Override
    public void poolFree(long poolId) {
        check("hegel_pool_free", rc(poolFree, poolId));
    }

    @Override
    public int newRecursion(long tc, long maxDepth, long maxLeaves, long[] out) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(newRecursion, segment(tc), maxDepth, maxLeaves, seg);
        out[0] = seg.get(JAVA_LONG, 0);
        return code;
    }

    @Override
    public int recursionBranch(long tc, long recursion, long depth, boolean[] outBranch) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        int code = rc(recursionBranch, segment(tc), recursion, depth, seg);
        if (code == Abi.OK) {
            outBranch[0] = seg.get(JAVA_BOOLEAN, 0);
        }
        return code;
    }

    @Override
    public int recursionLeaf(long tc, long recursion) {
        return rc(recursionLeaf, segment(tc), recursion);
    }

    @Override
    public int recursionRetry(long tc, long recursion) {
        return rc(recursionRetry, segment(tc), recursion);
    }

    @Override
    public int recursionFinish(long tc, long recursion) {
        return rc(recursionFinish, segment(tc), recursion);
    }

    @Override
    public void recursionFree(long recursion) {
        check("hegel_recursion_free", rc(recursionFree, recursion));
    }

    @Override
    public int newStateMachine(long tc, long minConcurrency, long maxConcurrency, long stepCount, long[] outId) {
        MemorySegment id = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(newStateMachine, segment(tc), minConcurrency, maxConcurrency, stepCount, id);
        if (code == Abi.OK) {
            outId[0] = id.get(JAVA_LONG, 0);
        }
        return code;
    }

    @Override
    public int stateMachineAddRule(long tc, long stateMachineId, String name, double weight, long[] groups) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment ids = arena.allocate(JAVA_LONG, Math.max(groups.length, 1));
            for (int i = 0; i < groups.length; i++) {
                ids.setAtIndex(JAVA_LONG, i, groups[i]);
            }
            return rc(stateMachineAddRule, segment(tc), stateMachineId, str(arena, name), weight, ids, (long)
                    groups.length);
        }
    }

    @Override
    public int stateMachineAddInvariant(long tc, long stateMachineId, String name, boolean alwaysCheck) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(stateMachineAddInvariant, segment(tc), stateMachineId, str(arena, name), alwaysCheck);
        }
    }

    @Override
    public int stateMachineStart(long tc, long stateMachineId, long[] outConcurrency) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(stateMachineStart, segment(tc), stateMachineId, seg);
        if (code == Abi.OK) {
            outConcurrency[0] = seg.get(JAVA_LONG, 0);
        }
        return code;
    }

    @Override
    public int stateMachineNextGroup(long tc, long stateMachineId, long[] outGroupId, long[] outConcurrency) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        MemorySegment concurrency = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(stateMachineNextGroup, segment(tc), stateMachineId, seg, concurrency);
        if (code == Abi.OK) {
            outGroupId[0] = seg.get(JAVA_LONG, 0);
            outConcurrency[0] = concurrency.get(JAVA_LONG, 0);
        }
        return code;
    }

    @Override
    public int stateMachineNextRule(long tc, long stateMachineId, long workerIndex, long[] outRuleIndex) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        int code = rc(stateMachineNextRule, segment(tc), stateMachineId, workerIndex, seg);
        if (code == Abi.OK) {
            outRuleIndex[0] = seg.get(JAVA_LONG, 0);
        }
        return code;
    }

    @Override
    public int stateMachineRuleRejected(long tc, long stateMachineId, long workerIndex) {
        return rc(stateMachineRuleRejected, segment(tc), stateMachineId, workerIndex);
    }

    @Override
    public int stateMachineShouldCheckInvariant(
            long tc, long stateMachineId, long invariantIndex, boolean[] outShouldCheck) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_BOOLEAN);
        int code = rc(stateMachineShouldCheckInvariant, segment(tc), stateMachineId, invariantIndex, seg);
        if (code == Abi.OK) {
            outShouldCheck[0] = seg.get(JAVA_BOOLEAN, 0);
        }
        return code;
    }

    @Override
    public void stateMachineFree(long stateMachineId) {
        check("hegel_state_machine_free", rc(stateMachineFree, stateMachineId));
    }

    @Override
    public int pauseFaults(long tc) {
        return rc(pauseFaults, segment(tc));
    }

    @Override
    public int unpauseFaults(long tc) {
        return rc(unpauseFaults, segment(tc));
    }

    @Override
    public void antithesisSetupComplete() {
        check("hegel_antithesis_setup_complete", rc(antithesisSetupComplete));
    }

    @Override
    public int target(long tc, double value, String label) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(target, segment(tc), value, str(arena, label));
        }
    }

    @Override
    public int event(long tc, String label) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(event, segment(tc), str(arena, label));
        }
    }

    @Override
    public int eventValue(long tc, double value, String label) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(eventValue, segment(tc), value, str(arena, label));
        }
    }

    @Override
    public int markComplete(long tc, int status, String origin, String summary, String detail) {
        try (Arena arena = Arena.ofConfined()) {
            return rc(
                    markComplete,
                    segment(tc),
                    status,
                    strPtr(arena, origin),
                    strPtr(arena, summary),
                    strPtr(arena, detail));
        }
    }

    // --- results ---

    @Override
    public int runResultStatus(long result) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_INT);
        check("hegel_run_result_status", rc(runResultStatus, segment(result), seg));
        return seg.get(JAVA_INT, 0);
    }

    @Override
    public String runResultError(long result) {
        MemorySegment seg = Arena.ofAuto().allocate(ADDRESS);
        check("hegel_run_result_error", rc(runResultError, segment(result), seg));
        return readStringPtr(seg);
    }

    @Override
    public int runResultErrorKind(long result, int[] outHealthCheck) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment kind = arena.allocate(JAVA_INT);
            MemorySegment check = arena.allocate(JAVA_INT);
            check("hegel_run_result_error_kind", rc(runResultErrorKind, segment(result), kind, check));
            outHealthCheck[0] = check.get(JAVA_INT, 0);
            return kind.get(JAVA_INT, 0);
        }
    }

    @Override
    public long labelFromName(String name) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment out = arena.allocate(JAVA_LONG);
            check("hegel_label_from_name", rc(labelFromName, str(arena, name), out));
            return out.get(JAVA_LONG, 0);
        }
    }

    @Override
    public long labelCombine(long[] labels) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment array = arena.allocate(JAVA_LONG, Math.max(labels.length, 1));
            MemorySegment.copy(labels, 0, array, JAVA_LONG, 0, labels.length);
            MemorySegment out = arena.allocate(JAVA_LONG);
            check("hegel_label_combine", rc(labelCombine, array, (long) labels.length, out));
            return out.get(JAVA_LONG, 0);
        }
    }

    @Override
    public long runResultFailureCount(long result) {
        MemorySegment seg = Arena.ofAuto().allocate(JAVA_LONG);
        check("hegel_run_result_failure_count", rc(runResultFailureCount, segment(result), seg));
        return seg.get(JAVA_LONG, 0);
    }

    @Override
    public String failureBlob(long result, long index) {
        return readFailureString(result, index, failureReproductionBlob, "hegel_failure_reproduction_blob", true);
    }

    @Override
    public String failureOrigin(long result, long index) {
        return readFailureString(result, index, failureOrigin, "hegel_failure_origin", false);
    }

    @Override
    public String failureCaveat(long result, long index) {
        return readFailureString(result, index, failureCaveat, "hegel_failure_caveat", true);
    }

    @Override
    public String failureOutput(long result, long index) {
        return readFailureString(result, index, failureOutput, "hegel_failure_output", true);
    }

    @Override
    public String failureDiagnostic(long result, long index) {
        return readFailureString(result, index, failureDiagnostic, "hegel_failure_diagnostic", true);
    }

    /**
     * Fetch the {@code index}-th failure, read one of its strings with {@code reader}, free it. An
     * {@code optional} string comes back through a {@code const hegel_string_t*} slot (NULL when
     * absent); a present one is written into a {@code hegel_string_t} the caller provides.
     */
    private String readFailureString(long result, long index, MethodHandle reader, String op, boolean optional) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment failureOut = arena.allocate(ADDRESS);
            check("hegel_run_result_failure", rc(runResultFailure, segment(result), index, failureOut));
            MemorySegment failure = failureOut.get(ADDRESS, 0);
            MemorySegment strOut = arena.allocate(optional ? ADDRESS : STRING_LAYOUT);
            check(op, rc(reader, failure, strOut));
            String value = optional ? readStringPtr(strOut) : readString(strOut);
            check("hegel_failure_free", rc(failureFree, failure));
            return value;
        }
    }

    // --- diagnostics ---

    @Override
    public String lastErrorMessage() {
        // The string borrows the context's buffer; it is copied out before the arena closes.
        try (Arena arena = Arena.ofConfined()) {
            return readString((MemorySegment) invoke(contextLastError, arena, ctx()));
        }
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
        return staticString(version, "hegel_version");
    }

    @Override
    public String tzdbVersion() {
        return staticString(tzdbVersion, "hegel_tzdb_version");
    }

    /** Read a static string the engine writes into a caller-provided {@code hegel_string_t}. */
    private String staticString(MethodHandle reader, String op) {
        try (Arena arena = Arena.ofConfined()) {
            MemorySegment seg = arena.allocate(STRING_LAYOUT);
            check(op, rc(reader, seg));
            return readString(seg);
        }
    }
}
