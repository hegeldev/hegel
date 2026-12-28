/** Copied values and opaque ownership handles shared by native and Wasm adapters. */
declare const contextBrand: unique symbol;
export type ContextHandle = { readonly [contextBrand]: never };

declare const settingsBrand: unique symbol;
export type SettingsHandle = { readonly [settingsBrand]: never };

declare const runBrand: unique symbol;
export type RunHandle = { readonly [runBrand]: never };

declare const runResultBrand: unique symbol;
export type RunResultHandle = { readonly [runResultBrand]: never };

declare const failureBrand: unique symbol;
export type FailureHandle = { readonly [failureBrand]: never };

declare const testCaseBrand: unique symbol;
export type TestCaseHandle = { readonly [testCaseBrand]: never };

declare const collectionBrand: unique symbol;
export type CollectionHandle = { readonly [collectionBrand]: never };

declare const stringGeneratorBrand: unique symbol;
export type StringGeneratorHandle = { readonly [stringGeneratorBrand]: never };

declare const poolBrand: unique symbol;
export type PoolHandle = { readonly [poolBrand]: never };

declare const recursionBrand: unique symbol;
export type RecursionHandle = { readonly [recursionBrand]: never };

declare const repeatBrand: unique symbol;
export type RepeatHandle = { readonly [repeatBrand]: never };

declare const stateMachineBrand: unique symbol;
export type StateMachineHandle = { readonly [stateMachineBrand]: never };

declare const printerBrand: unique symbol;
export type PrinterHandle = { readonly [printerBrand]: never };

declare const printerOptionsBrand: unique symbol;
export type PrinterOptionsHandle = { readonly [printerOptionsBrand]: never };

declare const grammarBuilderBrand: unique symbol;
export type GrammarBuilderHandle = { readonly [grammarBuilderBrand]: never };

declare const grammarBrand: unique symbol;
export type GrammarHandle = { readonly [grammarBrand]: never };

declare const grammarDrawBrand: unique symbol;
export type GrammarDrawHandle = { readonly [grammarDrawBrand]: never };
declare const dateOptionsBrand: unique symbol;
export type DateOptionsHandle = { readonly [dateOptionsBrand]: never };

declare const timeZoneSpecBrand: unique symbol;
export type TimeZoneSpecHandle = { readonly [timeZoneSpecBrand]: never };

declare const zonedSpecBrand: unique symbol;
export type ZonedSpecHandle = { readonly [zonedSpecBrand]: never };

declare const spanSpecBrand: unique symbol;
export type SpanSpecHandle = { readonly [spanSpecBrand]: never };

declare const zoneSourceBrand: unique symbol;
export type ZoneSourceHandle = { readonly [zoneSourceBrand]: never };

/** `hegel_status_t` — outcome of a single test case. */
export const Status = {
  VALID: 0,
  INVALID: 1,
  OVERRUN: 2,
  INTERESTING: 3,
} as const;

/**
 * `hegel_run_status_t` — aggregate outcome of a finished run. Value 3
 * (`FAILED_NONDETERMINISTIC`, removed in the 0.35 ABI break) is retired and
 * must never be reused: a failing nondeterministic run now reports plain
 * `FAILED`, its failures carrying a caveat and, when confirmed, a reproduce
 * blob.
 */
export const RunStatus = {
  PASSED: 0,
  FAILED: 1,
  ERROR: 2,
} as const;

/** `hegel_verbosity_t`. */
export const NativeVerbosity = {
  NORMAL: 0,
  QUIET: 1,
  VERBOSE: 2,
  DEBUG: 3,
} as const;

/** `hegel_run_error_kind_t` — why a run ended in `RunStatus.ERROR`. */
export const RunErrorKind = {
  NONE: 0,
  HEALTH_CHECK: 1,
  FLAKY: 2,
  NONDETERMINISTIC: 3,
  UNSATISFIABLE: 4,
  USAGE: 5,
  INTERNAL: 6,
} as const;

/** `hegel_phase_t` bit flags. */
export const NativePhase = {
  EXPLICIT: 1 << 0,
  REUSE: 1 << 1,
  GENERATE: 1 << 2,
  TARGET: 1 << 3,
  SHRINK: 1 << 4,
} as const;

/** `hegel_health_check_t` bit flags. */
export const NativeHealthCheck = {
  FILTER_TOO_MUCH: 1 << 0,
  TOO_SLOW: 1 << 1,
  TEST_CASES_TOO_LARGE: 1 << 2,
  LARGE_INITIAL_TEST_CASE: 1 << 3,
} as const;

/** `hegel_backend_t`. */
export const NativeBackend = {
  DEFAULT: 1,
  URANDOM: 2,
} as const;

/** `hegel_nondeterminism_strictness_t`. */
export const NativeNondeterminismStrictness = {
  QUIET: 0,
  WARN: 1,
  ERROR: 2,
} as const;

/** The arguments of `hegel_settings_set_test_location`. */
export interface NativeTestLocation {
  file: string;
  beginLine: number;
  className: string;
  function: string;
}

/** `hegel_run_result_error_kind`'s two outputs. */
export interface NativeRunErrorKind {
  kind: number;
  healthCheck: number;
}

/** A `hegel_date_t`: a proleptic Gregorian calendar date. */
export interface NativeDate {
  year: number;
  month: number;
  day: number;
}

/** A `hegel_time_t`: a time of day with nanosecond precision. */
export interface NativeTime {
  hour: number;
  minute: number;
  second: number;
  nanosecond: number;
}

/** A `hegel_datetime_t`: a naive datetime (no timezone). */
export interface NativeDatetime {
  date: NativeDate;
  time: NativeTime;
}

/** A `hegel_timestamp_t`: seconds since the Unix epoch plus a nanosecond in `[0, 999999999]`. */
export interface NativeTimestamp {
  second: bigint;
  nanosecond: number;
}

/** A `hegel_offset_t`: seconds east of UTC, 0 when not `known`. */
export interface NativeOffset {
  seconds: number;
  known: boolean;
}

/** A `hegel_span_t`: one `int64_t` per calendar unit. */
export interface NativeSpan {
  years: bigint;
  months: bigint;
  weeks: bigint;
  days: bigint;
  hours: bigint;
  minutes: bigint;
  seconds: bigint;
  milliseconds: bigint;
  microseconds: bigint;
  nanoseconds: bigint;
}

/** A `hegel_zoned_datetime_t`: a wall-clock time resolved in the drawn zone. */
export interface NativeZonedDatetime {
  civil: NativeDatetime;
  offsetSeconds: number;
  offsetKnown: boolean;
  fold: boolean;
  /** A {@link NativeTimeZoneKind} value. */
  kind: number;
  offsetBefore: number;
  offsetAfter: number;
  timestamp: NativeTimestamp;
}

/** A `hegel_timezone_info_t`: what the bundled database knows about a name. */
export interface NativeTimeZoneInfo {
  known: boolean;
  primaryName: string;
  isLink: boolean;
  rank: number;
  /** A bitwise OR of the `HEGEL_TIMEZONE_TAG_*` bits; see {@link NativeTimeZoneTag}. */
  tags: number;
}

/** `hegel_precision_t`. */
export const NativePrecision = {
  NANOSECONDS: 0,
  MICROSECONDS: 1,
  MILLISECONDS: 2,
  SECONDS: 3,
  MINUTES: 4,
  HOURS: 5,
} as const;

/** `hegel_offset_granularity_t`. */
export const NativeGranularity = {
  HOURS: 0,
  QUARTER_HOURS: 1,
  MINUTES: 2,
  SECONDS: 3,
} as const;

/** `hegel_imaginary_t`. */
export const NativeImaginary = { ALLOW: 0, AVOID: 1 } as const;

/** `hegel_ambiguous_t`. */
export const NativeAmbiguous = { BOTH: 0, EARLIER: 1, LATER: 2 } as const;

/** `hegel_span_unit_t`. */
export const NativeSpanUnit = {
  YEARS: 0,
  MONTHS: 1,
  WEEKS: 2,
  DAYS: 3,
  HOURS: 4,
  MINUTES: 5,
  SECONDS: 6,
  MILLISECONDS: 7,
  MICROSECONDS: 8,
  NANOSECONDS: 9,
} as const;

/** `hegel_span_sign_t`. */
export const NativeSpanSign = { UNIFORM: 0, MIXED: 1, NONNEGATIVE: 2 } as const;

/** `hegel_timezone_kind_t`. */
export const NativeTimeZoneKind = { UNIQUE: 0, GAP: 1, FOLD: 2 } as const;

/** `hegel_zone_after_t`: what a zone has in force after its explicit transitions. */
export const NativeZoneAfter = { HOLD: 0, RULE: 1, INFER: 2 } as const;

/** `hegel_zone_rule_day_t`: how a rule date names its day. */
export const NativeZoneRuleDay = { JULIAN: 0, ZERO_BASED: 1, MONTH_WEEK_DAY: 2 } as const;

/** A `hegel_zone_type_t`: a local time type. */
export interface NativeZoneType {
  utoff: number;
  isDst: boolean;
  abbreviation: string;
}

/** A `hegel_zone_transition_t`: from `instant` (Unix seconds) on, `type` is in force. */
export interface NativeZoneTransition {
  instant: bigint;
  type: NativeZoneType;
}

/** A `hegel_zone_rule_date_t`. */
export interface NativeZoneRuleDate {
  /** A {@link NativeZoneRuleDay} value. */
  kind: number;
  day: number;
  month: number;
  week: number;
  weekday: number;
  time: number;
}

/** A `hegel_zone_data_t`: a zone's data as fields. */
export interface NativeZoneData {
  initial: NativeZoneType;
  transitions: readonly NativeZoneTransition[];
  /** A {@link NativeZoneAfter} value. */
  after: number;
  standard: NativeZoneType;
  hasDst: boolean;
  dst: NativeZoneType;
  dstStart: NativeZoneRuleDate;
  dstEnd: NativeZoneRuleDate;
  lastYear: number;
}

/** The `HEGEL_TIMEZONE_TAG_*` bits this client reads. */
export const NativeTimeZoneTag = { LINK: 1 << 13, LEGACY: 1 << 14 } as const;

/** RFC 4122 UUID versions supported by the public generator. */
export type UuidVersion = 1 | 2 | 3 | 4 | 5;

/** Options for `hegel_string_generator_text`. */
export interface TextGeneratorOptions {
  minSize: number;
  maxSize: bigint;
  codec: string | null;
  minCodepoint: number;
  maxCodepoint: number;
  categories: readonly string[] | null;
  excludeCategories: readonly string[] | null;
  includeCharacters: Uint8Array | null;
  excludeCharacters: Uint8Array | null;
}

/** Options for `hegel_grammar_new`. */
export interface GrammarOptions {
  /** The rule to generate strings of, or `null` for `start`. */
  start: string | null;
  /** The most characters a string may have, or 0 for the engine's default. */
  maxSize: number;
  /** How deeply rules may nest, or 0 for the engine's default. */
  maxDepth: number;
  /** A text generator every character a terminal's pattern draws must come from. */
  alphabet: StringGeneratorHandle | null;
  /** The terminals whose values the caller supplies, in index order. */
  explicitNames: readonly string[];
}

/** Options for `hegel_generate_float`. */
export interface NativeFloatOptions {
  width: number;
  minValue: number;
  maxValue: number;
  allowNan: boolean;
  allowInfinity: boolean;
  excludeMin: boolean;
  excludeMax: boolean;
  smallestNonzeroMagnitude: number;
}

/**
 * `HEGEL_STATE_MACHINE_DONE` (`INT64_MIN`): the sentinel
 * `hegel_state_machine_next_group` / `hegel_state_machine_next_rule` write
 * instead of a group / rule index once the machine (or the worker's round) is
 * finished.
 */
export const STATE_MACHINE_DONE = -0x8000000000000000n;

/** `UINT64_MAX`: as a size bound, no upper bound at all. */
export const UINT64_MAX = 0xffffffffffffffffn;

/**
 * `HEGEL_MAX_SIZE_DEFAULT` (`UINT64_MAX - 1`): the `max_size` of a text or
 * binary draw that asks the engine for its default maximum. The value is
 * reserved, so an explicit maximum at or above it is passed as
 * {@link UINT64_MAX} instead (see {@link maxSizeArgument}).
 */
export const MAX_SIZE_DEFAULT = 0xfffffffffffffffen;

/**
 * `HEGEL_FILTER_ATTEMPTS`: how many times a filtered draw tries a value before
 * it rejects the test case.
 */
export const FILTER_ATTEMPTS = 3;

/**
 * The `max_size` to pass for a text or binary draw: {@link MAX_SIZE_DEFAULT}
 * when the user gave no maximum, so the engine applies its default, and the
 * user's maximum otherwise, clamped off the reserved sentinel.
 */
export function maxSizeArgument(maxSize: number | undefined): bigint {
  if (maxSize === undefined) return MAX_SIZE_DEFAULT;
  const value = BigInt(maxSize);
  return value >= MAX_SIZE_DEFAULT ? UINT64_MAX : value;
}

/**
 * Decode an `int64_t` written by the state-machine calls: `null` for the
 * `HEGEL_STATE_MACHINE_DONE` sentinel, the (small, non-negative) index
 * otherwise.
 */
export function doneOrIndex(value: number | bigint): number | null {
  return BigInt(value) === STATE_MACHINE_DONE ? null : Number(value);
}

/** Engine/adapter faults must never be submitted to the shrinker. */
export class EngineError extends Error {
  constructor(message: string, options?: ErrorOptions) {
    super(message, options);
    this.name = "EngineError";
  }
}

/** Where an engine run's printed lines go, one call per line. */
export type OutputSink = (line: string) => void;

export interface Engine {
  version(): string;
  /**
   * Tell Antithesis that setup is over and wait for the first rollout
   * (`hegel_antithesis_setup_complete`); outside Antithesis nothing happens.
   */
  antithesisSetupComplete(): void;
  /** The IANA release of the time zone database the engine bundles, e.g. `"2026e"`. */
  tzdbVersion(): string;
  /** The engine's canonical text of a date: `2024-03-10`, `+010000-01-01`. */
  formatDate(value: NativeDate): string;
  /** The engine's canonical text of a time of day: `02:30:00`, `02:30:00.5`. */
  formatTime(value: NativeTime): string;
  /** The engine's canonical text of a naive datetime: `2024-03-10T02:30:00`. */
  formatDatetime(value: NativeDatetime): string;
  /** The engine's canonical text of an instant: `2000-01-01T00:00:00Z`. */
  formatTimestamp(value: NativeTimestamp): string;
  /** The engine's canonical text of a UTC offset: `+05:30`, `-00:44:30`. */
  formatOffset(value: NativeOffset): string;
  /** The engine's canonical text of a calendar span: `1y 2mo 3d`, `-3d 4h`, `0s`. */
  formatSpan(value: NativeSpan): string;
  /**
   * The engine's canonical text of a zoned datetime in `zone`:
   * `2024-03-10T02:30:00-04:00[America/New_York][gap]`.
   */
  formatZonedDatetime(value: NativeZonedDatetime, zone: string): string;
  newContext(): ContextHandle;
  /**
   * Make the string generators follow the host's Unicode version, process-wide.
   * Throws for a version the engine has no tables for.
   */
  setUnicodeVersion(ctx: ContextHandle, version: string): void;
  freeContext(ctx: ContextHandle): void;
  lastError(ctx: ContextHandle): string;
  /**
   * Create a settings handle initialized from the engine's default profile.
   * Fallible: the engine reports an unknown `HEGEL_DEFAULT_PROFILE` or a
   * malformed `hegel.toml` through `ctx`.
   */
  newSettings(ctx: ContextHandle): SettingsHandle;
  /**
   * Create a settings handle initialized from the named profile. Fallible: an
   * unknown profile or a malformed `hegel.toml` is reported through `ctx`.
   */
  newSettingsForProfile(ctx: ContextHandle, name: string): SettingsHandle;
  freeSettings(s: SettingsHandle): void;
  setTestCases(s: SettingsHandle, n: number): void;
  setVerbosity(s: SettingsHandle, v: number): void;
  /** Fix the seed, or clear it (`null`) so the engine picks one per run. */
  setSeed(s: SettingsHandle, seed: bigint | null): void;
  setDerandomize(s: SettingsHandle, on: boolean): void;
  setDatabase(ctx: ContextHandle, s: SettingsHandle, db: string | null): void;
  setDatabaseKey(ctx: ContextHandle, s: SettingsHandle, key: string): void;
  setSuppressHealthCheck(s: SettingsHandle, checks: number): void;
  setReportMultipleFailures(s: SettingsHandle, yes: boolean): void;
  setStopOnFirstFailure(s: SettingsHandle, yes: boolean): void;
  setShowStatistics(s: SettingsHandle, yes: boolean): void;
  setUnboundedChoices(s: SettingsHandle, yes: boolean): void;
  setPrintBlob(s: SettingsHandle, yes: boolean): void;
  setPhases(s: SettingsHandle, phases: number): void;
  setBackend(s: SettingsHandle, backend: number): void;
  setNondeterminismStrictness(s: SettingsHandle, strictness: number): void;
  setTestLocation(ctx: ContextHandle, s: SettingsHandle, location: NativeTestLocation): void;
  /** Register a snapshot of `s` as the profile `name`, process-wide. */
  registerProfile(ctx: ContextHandle, name: string, s: SettingsHandle): void;
  /** Make `name` the default profile process-wide; `""` clears it. */
  setDefaultProfile(ctx: ContextHandle, name: string): void;
  /** The resolved `hegel_verbosity_t`. */
  getVerbosity(s: SettingsHandle): number;
  /** The resolved `hegel_phase_t` bit set. */
  getPhases(s: SettingsHandle): number;
  getPrintBlob(s: SettingsHandle): boolean;
  getReportMultipleFailures(s: SettingsHandle): boolean;
  getTestCases(s: SettingsHandle): number;
  /** The fixed seed, or `null` when the engine picks one per run. */
  getSeed(s: SettingsHandle): bigint | null;
  getDerandomize(s: SettingsHandle): boolean;
  /** `null` for the default database, `""` for none, else its directory. */
  getDatabase(s: SettingsHandle): string | null;
  /** The suppressed `hegel_health_check_t` bit set. */
  getSuppressHealthCheck(s: SettingsHandle): number;
  getStopOnFirstFailure(s: SettingsHandle): boolean;
  getShowStatistics(s: SettingsHandle): boolean;
  getUnboundedChoices(s: SettingsHandle): boolean;
  /** The resolved `hegel_backend_t`. */
  getBackend(s: SettingsHandle): number;
  /** The resolved `hegel_nondeterminism_strictness_t`. */
  getNondeterminismStrictness(s: SettingsHandle): number;
  /**
   * Start a run. `output` receives each line the engine prints for it (a
   * verbose run's test cases, phases and statistics) until the run is freed.
   */
  runStart(ctx: ContextHandle, settings: SettingsHandle, output: OutputSink): RunHandle;
  /**
   * Start a run that replays a reproduce blob instead of exploring, printing
   * to `output` as {@link runStart} does. Throws on a blob that is not valid.
   */
  runStartBlob(
    ctx: ContextHandle,
    settings: SettingsHandle,
    blob: string,
    output: OutputSink,
  ): RunHandle;
  nextTestCase(ctx: ContextHandle, run: RunHandle): TestCaseHandle | null;
  runResult(ctx: ContextHandle, run: RunHandle): RunResultHandle;
  freeRunResult(r: RunResultHandle): void;
  freeRun(run: RunHandle): void;
  freeTestCase(tc: TestCaseHandle): void;
  /**
   * Whether the engine uses what `tc` prints: a verbose run streams it, and a
   * test case stamped for capture keeps it for its failure's report.
   */
  wantsOutput(ctx: ContextHandle, tc: TestCaseHandle): boolean;
  /**
   * Whether the engine uses the full diagnostic of `tc` if it fails: printed
   * at debug verbosity and kept for the report of a test case stamped for
   * capture. Implies {@link wantsOutput}.
   */
  wantsDetail(ctx: ContextHandle, tc: TestCaseHandle): boolean;
  /** A new handle onto an independent choice stream of the same test case. */
  cloneTestCase(ctx: ContextHandle, tc: TestCaseHandle): TestCaseHandle;
  /** A new handle onto `tc`'s choice stream, printing `indent` columns further in. */
  blockTestCase(ctx: ContextHandle, tc: TestCaseHandle, indent: number): TestCaseHandle;
  /** Attribute `tc`'s output lines to concurrent worker `index`. */
  setWorker(ctx: ContextHandle, tc: TestCaseHandle, index: number): void;
  /**
   * Pause fault injection on `tc` until the matching {@link unpauseFaults}:
   * inside Antithesis, the fuzzer stops injecting faults for the duration
   * of a stateful invariant declared with `pauseFaults` or of the callback
   * of `antithesis.withFaultsPaused`; elsewhere nothing happens.
   */
  pauseFaults(ctx: ContextHandle, tc: TestCaseHandle): void;
  /** Resume fault injection paused by {@link pauseFaults} on `tc`. */
  unpauseFaults(ctx: ContextHandle, tc: TestCaseHandle): void;
  note(ctx: ContextHandle, tc: TestCaseHandle, text: string): void;
  target(ctx: ContextHandle, tc: TestCaseHandle, value: number, label: string): void;
  event(ctx: ContextHandle, tc: TestCaseHandle, label: string): void;
  eventValue(ctx: ContextHandle, tc: TestCaseHandle, value: number, label: string): void;
  /** The span label for a generator identified by `name`. */
  labelFromName(ctx: ContextHandle, name: string): bigint;
  /** The span label for a generator built from others: `labels` hashed in order. */
  labelCombine(ctx: ContextHandle, labels: readonly bigint[]): bigint;
  /** A printer onto `tc`'s region of its family's document, at the default width. */
  testCasePrinter(ctx: ContextHandle, tc: TestCaseHandle): PrinterHandle;
  /** Printer options, every one at its default (a width of 79). */
  newPrinterOptions(ctx: ContextHandle): PrinterOptionsHandle;
  setPrinterMaxWidth(ctx: ContextHandle, options: PrinterOptionsHandle, width: bigint): void;
  freePrinterOptions(options: PrinterOptionsHandle): void;
  /** A standalone document laid out per `options` (`null` for the defaults). */
  newPrinter(ctx: ContextHandle, options: PrinterOptionsHandle | null): PrinterHandle;
  freePrinter(p: PrinterHandle): void;
  printerText(ctx: ContextHandle, p: PrinterHandle, text: string): void;
  printerHardBreak(ctx: ContextHandle, p: PrinterHandle): void;
  /** Emit `open` and indent later break points `indent` columns further. */
  printerBeginGroup(ctx: ContextHandle, p: PrinterHandle, indent: number, open: string): void;
  /** Undo the innermost group's indentation and emit `close`. */
  printerEndGroup(ctx: ContextHandle, p: PrinterHandle, close: string): void;
  /** A break point: `sep` when its group fits on a line, else a newline. */
  printerBreakable(ctx: ContextHandle, p: PrinterHandle, sep: string): void;
  /** Text emitted only when the innermost group breaks. */
  printerIfBreak(ctx: ContextHandle, p: PrinterHandle, text: string): void;
  /** A comment at the end of the current line, breaking every open group. */
  printerComment(ctx: ContextHandle, p: PrinterHandle, text: string): void;
  /** Shift the indentation of later break points by `delta` columns. */
  printerShiftIndent(ctx: ContextHandle, p: PrinterHandle, delta: number): void;
  /**
   * Emit a one-line representation, letting the engine recover its bracket
   * structure so that it wraps like a value printed structurally.
   */
  printerReflow(ctx: ContextHandle, p: PrinterHandle, text: string): void;
  printerBeginSpeculative(ctx: ContextHandle, p: PrinterHandle): void;
  printerCommitSpeculative(ctx: ContextHandle, p: PrinterHandle): void;
  printerAbortSpeculative(ctx: ContextHandle, p: PrinterHandle): void;
  /**
   * A child region anchored at `p`'s current position, written later and
   * laid out as if inline: released with {@link freePrinter}.
   */
  printerDeferred(ctx: ContextHandle, p: PrinterHandle): PrinterHandle;
  /** Whether `p` can still be written to: false once its region has died. */
  printerIsLive(ctx: ContextHandle, p: PrinterHandle): boolean;
  /**
   * Splice every deferred region into a standalone document. A test case's
   * document is printed by the engine and cannot be resolved.
   */
  printerResolve(ctx: ContextHandle, p: PrinterHandle): void;
  /** Read (and seal) the standalone document of a root printer. */
  printerValue(ctx: ContextHandle, p: PrinterHandle): string;
  generateBoolean(ctx: ContextHandle, tc: TestCaseHandle, p: number): boolean;
  generateInteger(ctx: ContextHandle, tc: TestCaseHandle, min: bigint, max: bigint): bigint;
  generateIntegerBig(ctx: ContextHandle, tc: TestCaseHandle, min: bigint, max: bigint): bigint;
  generateFloat(ctx: ContextHandle, tc: TestCaseHandle, opts: NativeFloatOptions): number;
  /**
   * Draw a byte string with length in `[minSize, maxSize]`. `maxSize` is a raw
   * `max_size`: {@link MAX_SIZE_DEFAULT} for the engine's default maximum,
   * {@link UINT64_MAX} for none.
   */
  generateBytes(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    minSize: number,
    maxSize: bigint,
  ): Uint8Array;
  stringGeneratorText(ctx: ContextHandle, opts: TextGeneratorOptions): StringGeneratorHandle;
  /** `alphabet` is borrowed: the caller still frees it. */
  stringGeneratorRegex(
    ctx: ContextHandle,
    pattern: string,
    fullmatch: boolean,
    alphabet: StringGeneratorHandle | null,
  ): StringGeneratorHandle;
  stringGeneratorEmail(ctx: ContextHandle): StringGeneratorHandle;
  stringGeneratorUrl(ctx: ContextHandle): StringGeneratorHandle;
  stringGeneratorDomain(ctx: ContextHandle, maxLength: number): StringGeneratorHandle;
  generateString(ctx: ContextHandle, tc: TestCaseHandle, generator: StringGeneratorHandle): string;
  /**
   * Start gathering a grammar in Lark's syntax and the files it imports;
   * released with {@link freeGrammarBuilder}. Throws for text that does not parse.
   */
  grammarBuilderNew(ctx: ContextHandle, text: string): GrammarBuilderHandle;
  /**
   * The path of the `index`th file the grammar needs, or `null` past the end
   * of the list (`HEGEL_E_NOT_FOUND`), which grows as files are provided.
   */
  grammarBuilderFile(
    ctx: ContextHandle,
    builder: GrammarBuilderHandle,
    index: number,
  ): string | null;
  /** Supply the `index`th file the grammar needs: its text, or `null` for a missing file. */
  grammarBuilderProvide(
    ctx: ContextHandle,
    builder: GrammarBuilderHandle,
    index: number,
    text: string | null,
  ): void;
  freeGrammarBuilder(builder: GrammarBuilderHandle): void;
  /**
   * Compile a gathered grammar; released with {@link freeGrammar}. Throws with
   * the engine's diagnostic for a bad grammar or option.
   */
  newGrammar(
    ctx: ContextHandle,
    builder: GrammarBuilderHandle,
    opts: GrammarOptions,
  ): GrammarHandle;
  freeGrammar(grammar: GrammarHandle): void;
  /**
   * Start one draw of a string of `grammar`, of at most `maxSize` characters
   * (0 for the grammar's own cap); released with {@link freeGrammarDraw}.
   */
  grammarDrawNew(ctx: ContextHandle, grammar: GrammarHandle, maxSize: number): GrammarDrawHandle;
  /**
   * Advance a grammar draw: the index of the explicit terminal whose value is
   * due, or `null` once the string is complete (`HEGEL_E_NOT_FOUND`). Throws
   * `AssumeError` when the engine rejects the test case.
   */
  grammarDrawNext(ctx: ContextHandle, tc: TestCaseHandle, draw: GrammarDrawHandle): number | null;
  /** Supply the value of the explicit terminal {@link grammarDrawNext} asked for. */
  grammarDrawProvide(ctx: ContextHandle, draw: GrammarDrawHandle, value: string): void;
  /** The finished string, once {@link grammarDrawNext} has returned `null`. */
  grammarDrawResult(ctx: ContextHandle, draw: GrammarDrawHandle): string;
  freeGrammarDraw(draw: GrammarDrawHandle): void;
  /** Create date options allowing every weekday and month; released with {@link freeDateOptions}. */
  dateOptionsNew(ctx: ContextHandle): DateOptionsHandle;
  /** Restrict `options` to the weekdays in `mask` (bit 0 Monday to bit 6 Sunday). */
  dateOptionsSetWeekdays(ctx: ContextHandle, options: DateOptionsHandle, mask: number): void;
  /** Restrict `options` to the months in `mask` (bit 0 January to bit 11 December). */
  dateOptionsSetMonths(ctx: ContextHandle, options: DateOptionsHandle, mask: number): void;
  freeDateOptions(options: DateOptionsHandle): void;
  /** Draw a date in `[min, max]`, within `options` when not `null`. */
  generateDate(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    min: NativeDate,
    max: NativeDate,
    options: DateOptionsHandle | null,
  ): NativeDate;
  /** Draw a time of day in `[min, max]` that is a whole number of `precision` units. */
  generateTime(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    min: NativeTime,
    max: NativeTime,
    precision: number,
  ): NativeTime;
  /** Draw a naive datetime in `[min, max]` whose time is a whole number of `precision` units. */
  generateDatetime(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    min: NativeDatetime,
    max: NativeDatetime,
    precision: number,
  ): NativeDatetime;
  /** Draw an instant in `[min, max]` that is a whole number of `precision` units since the epoch. */
  generateTimestamp(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    min: NativeTimestamp,
    max: NativeTimestamp,
    precision: number,
  ): NativeTimestamp;
  /**
   * Draw a UTC offset in `[min, max]` seconds that is a whole number of
   * `granularity` units; with `allowUnknown` the draw may yield the unknown
   * offset, reported with `known` false.
   */
  generateOffset(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    min: number,
    max: number,
    granularity: number,
    allowUnknown: boolean,
  ): NativeOffset;
  /**
   * Check the arguments of {@link generateDate} without drawing: throws what
   * a draw with them would report.
   */
  validateDate(
    ctx: ContextHandle,
    min: NativeDate,
    max: NativeDate,
    options: DateOptionsHandle | null,
  ): void;
  /** Check the arguments of {@link generateTime} without drawing. */
  validateTime(ctx: ContextHandle, min: NativeTime, max: NativeTime, precision: number): void;
  /** Check the arguments of {@link generateDatetime} without drawing. */
  validateDatetime(
    ctx: ContextHandle,
    min: NativeDatetime,
    max: NativeDatetime,
    precision: number,
  ): void;
  /** Check the arguments of {@link generateTimestamp} without drawing. */
  validateTimestamp(
    ctx: ContextHandle,
    min: NativeTimestamp,
    max: NativeTimestamp,
    precision: number,
  ): void;
  /** Check the arguments of {@link generateOffset} without drawing. */
  validateOffset(
    ctx: ContextHandle,
    min: number,
    max: number,
    granularity: number,
    allowUnknown: boolean,
  ): void;
  /** What the bundled time zone database knows about `name`; never fails. */
  timezoneInfo(ctx: ContextHandle, name: string): NativeTimeZoneInfo;
  /**
   * Create a time zone spec allowing every name of the engine's default zone
   * source (the bundled database: this frontend never sets another);
   * released with {@link freeTimezoneSpec}.
   */
  timezoneSpecNew(ctx: ContextHandle): TimeZoneSpecHandle;
  /** Restrict `spec` to `names`; whether its source knows them is checked by {@link timezoneSpecValidate}. */
  timezoneSpecSetNames(
    ctx: ContextHandle,
    spec: TimeZoneSpecHandle,
    names: readonly string[],
  ): void;
  /** Draw from and evaluate against `source` rather than the process default. */
  timezoneSpecSetSource(
    ctx: ContextHandle,
    spec: TimeZoneSpecHandle,
    source: ZoneSourceHandle,
  ): void;
  /** Whether `spec`'s default set includes link names. */
  timezoneSpecSetLinks(ctx: ContextHandle, spec: TimeZoneSpecHandle, links: boolean): void;
  /** Whether `spec`'s default set includes legacy names. */
  timezoneSpecSetLegacy(ctx: ContextHandle, spec: TimeZoneSpecHandle, legacy: boolean): void;
  /**
   * Check `spec` as its first draw would: a name of its explicit list that
   * its source lacks, or no name left to draw, is an error.
   */
  timezoneSpecValidate(ctx: ContextHandle, spec: TimeZoneSpecHandle): void;
  freeTimezoneSpec(spec: TimeZoneSpecHandle): void;
  /**
   * Create an empty zone source. It is never freed: a source lives as long as
   * the engine, like the zone data the engine interns.
   */
  zoneSourceNew(ctx: ContextHandle): ZoneSourceHandle;
  /** Add the zone `name` from a TZif file's bytes. */
  zoneSourceAddTzif(
    ctx: ContextHandle,
    source: ZoneSourceHandle,
    name: string,
    bytes: Uint8Array,
  ): void;
  /** Add the zone `name` from its data as fields. */
  zoneSourceAddZone(
    ctx: ContextHandle,
    source: ZoneSourceHandle,
    name: string,
    data: NativeZoneData,
  ): void;
  /** Make `name` a link to `target`. */
  zoneSourceAddLink(
    ctx: ContextHandle,
    source: ZoneSourceHandle,
    name: string,
    target: string,
  ): void;
  /** Declare `names`, whose data is added before a zoned draw in them. */
  zoneSourceDeclare(ctx: ContextHandle, source: ZoneSourceHandle, names: readonly string[]): void;
  /** Draw a time zone name allowed by `spec`. */
  generateTimezone(ctx: ContextHandle, tc: TestCaseHandle, spec: TimeZoneSpecHandle): string;
  /** Create a zoned datetime spec with every option at its default; released with {@link freeZonedSpec}. */
  zonedSpecNew(ctx: ContextHandle): ZonedSpecHandle;
  zonedSpecSetCivilBounds(
    ctx: ContextHandle,
    spec: ZonedSpecHandle,
    min: NativeDatetime,
    max: NativeDatetime,
  ): void;
  zonedSpecSetInstantBounds(
    ctx: ContextHandle,
    spec: ZonedSpecHandle,
    min: NativeTimestamp,
    max: NativeTimestamp,
  ): void;
  zonedSpecSetPrecision(ctx: ContextHandle, spec: ZonedSpecHandle, precision: number): void;
  zonedSpecSetImaginary(ctx: ContextHandle, spec: ZonedSpecHandle, imaginary: number): void;
  zonedSpecSetAmbiguous(ctx: ContextHandle, spec: ZonedSpecHandle, ambiguous: number): void;
  /**
   * Check `spec` as every draw from it does: bounds of both kinds, or civil
   * bounds holding no value at its precision, are an error.
   */
  zonedSpecValidate(ctx: ContextHandle, spec: ZonedSpecHandle): void;
  freeZonedSpec(spec: ZonedSpecHandle): void;
  /**
   * Draw a wall-clock time within `zonedSpec`'s bounds in the zone `name` of
   * `source` (`null` for the engine's default source, the bundled database),
   * recording no choice for the zone. A zone with no value in the bounds
   * rejects the test case; a name the source lacks is an error.
   */
  generateZonedDatetimeForZone(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    source: ZoneSourceHandle | null,
    name: string,
    zonedSpec: ZonedSpecHandle,
  ): NativeZonedDatetime;
  /** Create a span spec with no unit enabled; released with {@link freeSpanSpec}. */
  spanSpecNew(ctx: ContextHandle): SpanSpecHandle;
  /** Enable `unit` (a {@link NativeSpanUnit}) with the inclusive bounds `[min, max]`. */
  spanSpecSetUnitBounds(
    ctx: ContextHandle,
    spec: SpanSpecHandle,
    unit: number,
    min: bigint,
    max: bigint,
  ): void;
  /** Set how the units' signs are drawn (a {@link NativeSpanSign}). */
  spanSpecSetSign(ctx: ContextHandle, spec: SpanSpecHandle, sign: number): void;
  /**
   * Check `spec` as every draw from it does: no enabled unit, or bounds its
   * sign policy excludes, are an error.
   */
  spanSpecValidate(ctx: ContextHandle, spec: SpanSpecHandle): void;
  freeSpanSpec(spec: SpanSpecHandle): void;
  /** Draw a calendar span within `spec`'s bounds. */
  generateSpan(ctx: ContextHandle, tc: TestCaseHandle, spec: SpanSpecHandle): NativeSpan;
  generateUuid(ctx: ContextHandle, tc: TestCaseHandle, version?: UuidVersion): Uint8Array;
  generateIpv4(ctx: ContextHandle, tc: TestCaseHandle): Uint8Array;
  generateIpv6(ctx: ContextHandle, tc: TestCaseHandle): Uint8Array;
  startSpan(ctx: ContextHandle, tc: TestCaseHandle, label: bigint): void;
  stopSpan(ctx: ContextHandle, tc: TestCaseHandle, discard: boolean): void;
  newCollection(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    min: number,
    max?: number,
  ): CollectionHandle;
  collectionMore(ctx: ContextHandle, tc: TestCaseHandle, collection: CollectionHandle): boolean;
  collectionReject(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    collection: CollectionHandle,
    why: string | null,
  ): void;
  freeCollection(collection: CollectionHandle): void;
  /** Start a repeat loop (see `TestCase.repeat`); released with {@link freeRepeat}. */
  newRepeat(ctx: ContextHandle, tc: TestCaseHandle): RepeatHandle;
  /** Whether the engine wants another iteration of the loop. */
  repeatMore(ctx: ContextHandle, tc: TestCaseHandle, repeat: RepeatHandle): boolean;
  /** Report that the iteration just run failed, before the failure is rethrown. */
  repeatFailed(ctx: ContextHandle, tc: TestCaseHandle, repeat: RepeatHandle): void;
  freeRepeat(repeat: RepeatHandle): void;
  /**
   * Complete `tc` with `status`. A failure (`INTERESTING`) passes its
   * `origin`, its one-line `summary` (required when the test case wanted
   * output) and its complete `detail` (required when it wanted detail); every
   * other status passes `null` for all three.
   */
  markComplete(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    status: number,
    origin: string | null,
    summary: string | null,
    detail: string | null,
  ): void;
  /** Open a variable pool for stateful testing; released with {@link freePool}. */
  newPool(ctx: ContextHandle, tc: TestCaseHandle): PoolHandle;
  /** Register a new variable in `pool`, returning its engine-assigned id. */
  poolAdd(ctx: ContextHandle, tc: TestCaseHandle, pool: PoolHandle): bigint;
  /**
   * Draw the id of a variable in `pool`, removing it when `consume` is set.
   * Throws `AssumeError` when the pool is empty.
   */
  poolGenerate(ctx: ContextHandle, tc: TestCaseHandle, pool: PoolHandle, consume: boolean): bigint;
  /** Put back a variable a consuming {@link poolGenerate} removed from `pool`. */
  poolRestore(ctx: ContextHandle, tc: TestCaseHandle, pool: PoolHandle, variableId: bigint): void;
  freePool(pool: PoolHandle): void;
  /**
   * Open a recursive generation scope for one recursive value; released with
   * {@link freeRecursion}.
   */
  newRecursion(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    maxDepth: number,
    maxLeaves: number,
  ): RecursionHandle;
  /** Whether the sub-value at `depth` is a branch (`true`) or a leaf. */
  recursionBranch(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    recursion: RecursionHandle,
    depth: number,
  ): boolean;
  /**
   * Count one leaf against the attempt's budget: `false` (`HEGEL_E_RETRY`) when
   * the attempt has outgrown it and must be unwound and retried.
   */
  recursionLeaf(ctx: ContextHandle, tc: TestCaseHandle, recursion: RecursionHandle): boolean;
  /**
   * Discard an attempt that outgrew its leaf budget. Throws `AssumeError` once
   * the engine gives up on the test case.
   */
  recursionRetry(ctx: ContextHandle, tc: TestCaseHandle, recursion: RecursionHandle): void;
  /**
   * Report the recursive value finished: `false` (`HEGEL_E_RETRY`) when the
   * engine discarded the attempt and the value must be drawn again.
   */
  recursionFinish(ctx: ContextHandle, tc: TestCaseHandle, recursion: RecursionHandle): boolean;
  freeRecursion(recursion: RecursionHandle): void;
  /**
   * Create an empty state machine on `tc` with its concurrency bounds and
   * step count; released with {@link freeStateMachine}. Declare its rules and
   * invariants with {@link stateMachineAddRule} / {@link stateMachineAddInvariant},
   * then seal them with {@link stateMachineStart}.
   */
  newStateMachine(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    minConcurrency: number,
    maxConcurrency: number,
    stepCount: number,
  ): StateMachineHandle;
  /**
   * Declare the machine's next rule (its index is the number of rules declared
   * before it): a selection weight and the ids of the concurrency groups it
   * belongs to (at least one, distinct).
   */
  stateMachineAddRule(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    machine: StateMachineHandle,
    name: string,
    weight: number,
    groups: readonly number[],
  ): void;
  /**
   * Declare the machine's next invariant (its index is the number of
   * invariants declared before it); `alwaysCheck` exempts it from sampling.
   */
  stateMachineAddInvariant(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    machine: StateMachineHandle,
    name: string,
    alwaysCheck: boolean,
  ): void;
  /**
   * Seal the declared rules and invariants and draw the concurrency level,
   * returning `maxConcurrency`: the number of workers to run. No rule may be
   * added, and no round driven, across this call.
   */
  stateMachineStart(ctx: ContextHandle, tc: TestCaseHandle, machine: StateMachineHandle): number;
  /**
   * Start the machine's next round, returning the round's group id and
   * concurrency level, or `null` once the machine is finished.
   */
  stateMachineNextGroup(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    machine: StateMachineHandle,
  ): { group: number; concurrency: number } | null;
  /**
   * Draw the next rule index for `workerIndex` this round, or `null` at the
   * round's join point.
   */
  stateMachineNextRule(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    machine: StateMachineHandle,
    workerIndex: number,
  ): number | null;
  /** Report the rule last handed to `workerIndex` as rejected (assumption failed). */
  stateMachineRuleRejected(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    machine: StateMachineHandle,
    workerIndex: number,
  ): void;
  /** Whether invariant `invariantIndex` should run at the current join point. */
  stateMachineShouldCheckInvariant(
    ctx: ContextHandle,
    tc: TestCaseHandle,
    machine: StateMachineHandle,
    invariantIndex: number,
  ): boolean;
  freeStateMachine(machine: StateMachineHandle): void;
  runStatus(r: RunResultHandle): number;
  runError(r: RunResultHandle): string | null;
  runErrorKind(r: RunResultHandle): NativeRunErrorKind;
  failureCount(r: RunResultHandle): number;
  failure(r: RunResultHandle, index: number): FailureHandle;
  freeFailure(f: FailureHandle): void;
  failureOrigin(fp: FailureHandle): string;
  reproductionBlob(fp: FailureHandle): string | null;
  /** The failure's confirmation caveat, or `null` for a deterministic failure. */
  failureCaveat(fp: FailureHandle): string | null;
  /**
   * The failure's report, its lines joined with `\n`: what the latest
   * execution the engine stamped for capture that failed there printed, or
   * `null` when none did (or the run was quiet).
   */
  failureOutput(fp: FailureHandle): string | null;
  freeStringGenerator(generator: StringGeneratorHandle): void;
}
