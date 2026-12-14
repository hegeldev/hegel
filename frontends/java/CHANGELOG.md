# Changelog

## 0.14.7 - 2026-12-14

This release updates the bundled libhegel engine to 0.53.6.

## 0.14.6 - 2026-12-08

This release updates the bundled libhegel engine to 0.53.5.

## 0.14.5 - 2026-12-07

This release updates the bundled libhegel engine to 0.53.4.

## 0.14.4 - 2026-12-01

This release updates the bundled libhegel engine to 0.53.3.

## 0.14.3 - 2026-11-24

This release updates the bundled libhegel engine to 0.53.2.

## 0.14.2 - 2026-11-20

This patch sets a lower bound for the probability of checking a sampled invariant.

## 0.14.1 - 2026-11-19

This patch names a run of a `@HegelTest` method after the test, its `@DisplayName` or the method name.

## 0.14.0 - 2026-11-19

This release moves date and time generation into the engine, which draws time zones from this JVM's own zone rules or from a pinned IANA time zone database it bundles, gathers every date and time generator into the new `Generators.Temporals` class under the names every Hegel frontend shares, and adds `instants()`, `zonedDatetimes()` and `spans()` along with the date and time options every frontend shares. A few changes can break existing code or tests.

The date and time factories are now static methods of the nested class `Generators.Temporals`, so with `import static dev.hegel.Generators.*;` they are written `Temporals.dates()`, `Temporals.times()`, `Temporals.datetimes()`, `Temporals.zonedDatetimes()`, `Temporals.instants()`, `Temporals.offsets()` (a `ZoneOffset`), `Temporals.zones()` (a `ZoneId`), `Temporals.durations()` (a `Duration`) and `Temporals.spans()` (a `Period`). Their generator classes and enums move to the package `dev.hegel.generators.temporal`, named after the factories: `DateGenerator`, `TimeGenerator`, `DateTimeGenerator`, `ZonedDateTimeGenerator`, `InstantGenerator`, `OffsetGenerator` (was `dev.hegel.generators.ZoneOffsetGenerator`), `ZoneGenerator`, `DurationGenerator`, `SpanGenerator`, `OffsetGranularity` and `Ambiguous`. The top-level `Generators.dates()`, `times()`, `datetimes()`, `zoneOffsets()`, `zoneIds()` and `durations()`, and `DateTimeGenerator.timezones(...)` (now `zones(...)`), keep working as deprecated aliases, but code that names one of the moved classes needs its import updated, and code compiled against an earlier version needs recompiling, since the aliases' return types moved with the classes:

```java
// before
import static dev.hegel.Generators.*;
import dev.hegel.generators.DateGenerator;
import dev.hegel.generators.ZoneOffsetGenerator;

DateGenerator days = dates().min(LocalDate.of(2020, 1, 1));
ZoneOffsetGenerator offsets = zoneOffsets();
Generator<ZonedDateTime> zoned = datetimes().timezones(zoneIds());

// after
import static dev.hegel.Generators.*;
import dev.hegel.generators.temporal.DateGenerator;
import dev.hegel.generators.temporal.OffsetGenerator;

DateGenerator days = Temporals.dates().min(LocalDate.of(2020, 1, 1));
OffsetGenerator offsets = Temporals.offsets();
Generator<ZonedDateTime> zoned = Temporals.datetimes().zones(Temporals.zones());
```

`Temporals.durations()` spans the whole signed range `Duration` represents, from `Long.MIN_VALUE` to `Long.MAX_VALUE` seconds, shrinking toward `Duration.ZERO`. Most of that range is beyond what `Duration.toNanos()` and `toMillis()` can return, so code that converts wants bounds. The deprecated `Generators.durations()` still draws what it always did, a non-negative duration of at most `Long.MAX_VALUE` nanoseconds (about 292 years), and this is the same generator under the new name:

```java
// before
Generator<Duration> gen = durations();

// after
Generator<Duration> gen = Temporals.durations().min(Duration.ZERO).max(Duration.ofNanos(Long.MAX_VALUE));
```

The constructor `DurationGenerator(long minNanos, long maxNanos)` is gone; use `new DurationGenerator(Duration min, Duration max)` or the `min` and `max` methods.

Every generator of a value with a date in it draws years 1 to 9999 by default: `dates()`, `datetimes()`, `zonedDatetimes()`, `instants()`, and the `LocalDate`, `LocalDateTime`, `OffsetDateTime`, `ZonedDateTime` and `Instant` fields `Generators.forType` and record derivation fill in. Explicit bounds reach the engine's whole range of years `[-999999, 999999]`. A bound that is not set stays at the default, so a lower bound beyond the year 9999 needs an upper bound as well, the two in either order, as in `dates().min(LocalDate.of(12000, 1, 1)).max(LocalDate.of(12999, 12, 31))`; a generator made by `dates().min(LocalDate.of(12000, 1, 1))` alone fails its first draw with an `IllegalArgumentException` that says so.

`zones()` (and the deprecated `zoneIds()`) returns a `ZoneGenerator` rather than a `Generator<ZoneId>`, and draws the names `ZoneId.getAvailableZoneIds()` lists; link names such as `Asia/Calcutta` are included and legacy names such as `EST5EDT` excluded by default. Code holding the result in a `Generator<ZoneId>` variable still compiles; code that relied on legacy names appearing asks for them:

```java
Generator<ZoneId> zones = Temporals.zones().allowLegacy(true);
Generator<ZoneId> canonical = Temporals.zones().allowLinks(false);
Generator<ZoneId> some = Temporals.zones().names("Europe/London", "Asia/Kolkata");
```

Half the zone draws are weighted toward zones with a rare feature (a fractional offset, negative daylight saving, a skipped day), and a name shrinks toward `UTC` through the zones a reader recognises, rather than alphabetically.

The new `zonedDatetimes()` draws a `ZonedDateTime` as a zone and a wall-clock time in one engine draw, and `datetimes().zones(zones)` now returns one too: one draw in twenty on average lands within a second, an hour or a day of one of the zone's daylight-saving or offset transitions, or of a well-known instant such as the Unix epoch. A repeated wall time is drawn as either instant by default, or as the one `ambiguous(Ambiguous.EARLIER)` or `LATER` asks for, and a skipped wall time, which a `ZonedDateTime` cannot hold, is never drawn. Bounds are either on the wall clock (`min`/`max` of a `LocalDateTime`) or on the instant (`min`/`max` of an `Instant` or a `ZonedDateTime`); setting both kinds on one generator is an `IllegalArgumentException`.

```java
Generator<ZonedDateTime> transitions = Temporals.zonedDatetimes()
        .zones(Temporals.zones().names("America/New_York"))
        .min(LocalDateTime.of(2024, 1, 1, 0, 0))
        .max(LocalDateTime.of(2024, 12, 31, 23, 59))
        .ambiguous(Ambiguous.LATER);
```

The engine targets each zone's transitions using the zone data of a `ZoneSource`. The default, `ZoneSource.javaTime()`, uploads this JVM's own `ZoneRules` the first time a generator needs them, so drawn values agree exactly with `java.time`. `ZoneSource.bundled()` is the engine's pinned IANA release (whose version `Temporals.tzdbVersion()` reports), which aims draws at the same transitions on every JVM; a drawn value still means what this JVM's rules say, and a wall-clock time this JVM skips rejects the test case rather than failing it. `ZoneSource.builder()` assembles a source from other data, to aim draws at transitions this JVM's database does not have yet or to draw from fewer zones: TZif bytes, `ZoneRules`, a function from instants to offsets, links, and names declared up front and loaded on first use. Building a source uploads its data, so build one once, in a static field, and share it; `version()` reports the release a source holds:

```java
static final ZoneSource VENDOR = ZoneSource.builder()
        .rules("America/New_York", vendorRules)
        .version("vendor-3")
        .build();

Generator<ZoneId> names = Temporals.zones().source(VENDOR);
Generator<ZonedDateTime> zoned = Temporals.zonedDatetimes().source(VENDOR);
```

`zones().source(source)` and `zonedDatetimes().source(source)` set the source of one generator, and `ZoneSource.setDefault(source)` the default for the process, returning the default it replaced so that a caller can put it back. A generator reads the default when it is created and keeps that source afterwards. `zonedDatetimes()` uses the source of the `zones()` generator it is given, and giving it both such a generator and `source(...)` is an `IllegalArgumentException`. The zones of any other generator, such as `just(zone)` or a filtered `zones()`, are looked up by name in the source given to `source(...)`, or else in the default, and a region zone that source does not know is an `IllegalArgumentException` naming it. A `ZoneOffset` needs no zone data and is drawn in directly:

```java
Generator<ZoneId> american = Temporals.zones().source(VENDOR).filter(z -> z.getId().startsWith("America/"));
Generator<ZonedDateTime> zoned = Temporals.zonedDatetimes().zones(american).source(VENDOR);
Generator<ZonedDateTime> fixed = Temporals.zonedDatetimes().zones(just(ZoneOffset.ofHours(5)));
```

`dates()` takes `weekdays(DayOfWeek...)` and `months(Month...)` to draw only, say, weekends or Februaries, moving a drawn date to the nearest allowed one rather than filtering, and targets the leap days nearest the bounds, the year boundaries, the 2038 and 2106 overflow days and ISO week 53 in one draw of twenty on average. `times()`, `datetimes()`, `instants()`, `durations()` and `zonedDatetimes()` take a `precision(ChronoUnit)` of `NANOS` (the default), `MICROS`, `MILLIS`, `SECONDS`, `MINUTES` or `HOURS`, so every drawn value is a whole number of that unit. `offsets()` takes a `granularity(OffsetGranularity)` of hours, quarter-hours, minutes or seconds and targets the offsets real zones have used. The new `instants()` draws `Instant` values, and `spans()` draws `Period` values with each of years, months and days independently signed, or `nonNegative(true)`; enabling a unit replaces the default of all three. By default each unit spans the whole `int` range, which `LocalDate.plus(Period)` overflows for most draws, so a span that will be added to a date wants bounds:

```java
Generator<Period> stays = Temporals.spans().days(1, 30).months(0, 11).nonNegative(true);
Generator<Instant> recent =
        Temporals.instants().min(Instant.parse("2020-01-01T00:00:00Z")).precision(ChronoUnit.MILLIS);
```

The fluent methods of every one of these generators can be called in any order: the same calls make the same generator, which works or fails the same way, however they are ordered. Settings that cannot work together are an `IllegalArgumentException` from the method that gives the last of them, as the date and time generators always reported them, never from the first draw: bounds in the wrong order, bounds with no date on an allowed weekday and month or no value at the precision, a zone name that the source given to `source(...)` does not know or that its loader fails for. So `zones().names(...)` takes names of whichever source the generator ends up with, and `source(...)` may come before or after it.

A setting that was not given counts as its default only when the generator first draws, so one that conflicts with nothing but a default, which a later call can still replace, is reported by the first draw, as an `IllegalArgumentException` thrown inside the test: a `min` beyond the year 9999 with no `max`, a zone name the default zone source lacks when `source(...)` is never called, a zone source none of whose zones `allowLinks` and `allowLegacy` admit when `names(...)` is never called.

`Generators.forType` and record derivation now cover `Instant`, `Period`, `Year`, `YearMonth` and `MonthDay` as well as `LocalDate`, `LocalTime`, `LocalDateTime`, `ZonedDateTime`, `OffsetDateTime`, `ZoneId`, `ZoneOffset` and `Duration`; `DayOfWeek` and `Month` draw as any enum does.

The low-level `Libhegel` binding contract gains the engine's new functions: `generateDate` takes a date options handle and `generateTime` and `generateDatetime` a precision, and `generateTimestamp`, `generateOffset`, `generateDuration`, `validateDate`, `validateTime`, `validateDatetime`, `validateTimestamp`, `validateOffset`, `validateDuration`, `generateTimezone`, `generateZonedDatetime`, `generateZonedDatetimeForZone`, `generateSpan`, the `dateOptions*`, `timezoneSpec*`, `zonedSpec*` and `spanSpec*` handle functions (each spec with a `*Validate`), `timezoneInfo`, `timezoneOffsetAt`, `timezoneResolve`, the `zoneSource*` functions (`zoneSourceSetLoader` takes a hook run when the engine releases the loader), `setDefaultZoneSource` and `tzdbVersion` are new. A custom binding needs to implement them.

## 0.13.0 - 2026-11-18

This release moves to the engine's new test-case output protocol, in which libhegel decides what a test case's output is used for and prints it itself.

A run at `Verbosity.VERBOSE` now shows, through the run's `Reporter.engineOutput`, a one-line summary of each failing test case right after that case's draws and notes — the file and line of the test it was thrown from, then the exception, for example `SortTest.java:23: java.lang.AssertionError: not sorted` — and a `Test case stopped: failed assumption` or `Test case stopped: out of data` line for each case that was rejected or ran out of data. At `Verbosity.DEBUG` each failing test case shows its full stack trace instead. The stack trace is only rendered when the engine will use it. The default report of a failure is unchanged.

`TestCase.isFinal()` is removed. The engine now decides which test cases' output it uses, and that set (every test case of a verbose run, and the executions a failure report is built from) no longer matches what the name promised. A frontend built on `dev.hegel:hegel-lowlevel` can ask the engine directly with `Libhegel.testCaseWantsOutput`.

`Reporter.silent()` now gives the engine no output destination, so a verbose or debug run with it renders nothing nobody would see.

The `dev.hegel:hegel-lowlevel` binding contract changes with the C ABI: `Libhegel.testCaseShouldCapture` is replaced by `Libhegel.testCaseWantsOutput` and `Libhegel.testCaseWantsDetail`, `Libhegel.markComplete` takes a failure's `summary` and `detail` after its origin, and `Libhegel.failureOutput` and `Libhegel.failureDiagnostic` are new. A `null` output callback now means no destination rather than stderr; pass the new `Libhegel.STDERR` to have the engine print to stderr. The output callback passed to `Libhegel.testCaseFromBlob` is now kept alive until the test case is released with `testCaseFree`, since the engine prints the replay's output when the test case completes.

## 0.12.5 - 2026-11-16

This release updates the bundled libhegel engine to 0.51.6.

## 0.12.4 - 2026-11-13

This patch adds `pauseFaults` to `@Invariant`. An invariant declared with `@Invariant(pauseFaults = true)` is bracketed by the engine's new `hegel_pause_faults` / `hegel_unpause_faults` calls every time it runs (on the initial state, at each sampled join point and on the final state, in both the sequential and the concurrent driver), and is unpaused even when it throws:

```java
class IntegerStack {
  @Rule
  void push(TestCase tc) { ... }

  @Invariant(pauseFaults = true)
  void sizeIsNonNegative(TestCase tc) {
    assertTrue(stack.size() >= 0);
  }
}
```

The flag is meant for tests that run inside [Antithesis](https://antithesis.com/), where it pauses fault injection for the duration of the invariant so a fault cannot land in the middle of the check. Outside Antithesis the flag has no effect.

The `dev.hegel:hegel-lowlevel` binding contract gains the matching `Libhegel.pauseFaults` and `Libhegel.unpauseFaults` methods.

## 0.12.3 - 2026-11-13

This release updates the bundled libhegel engine to 0.51.4.

## 0.12.2 - 2026-11-13

This release updates the bundled libhegel engine to 0.51.3.

## 0.12.1 - 2026-11-13

This release updates the bundled libhegel engine to 0.51.2.

## 0.12.0 - 2026-11-10

This release adds `Hegel.main`, for writing a test as a standalone program. A program runs one test case and takes its settings from the command line. `--help` lists the options.

```java
public static void main(String[] args) {
    Hegel.main(args, tc -> {
        int x = tc.draw(integers());
        assertEquals(x + 0, x);
    });
}
```

The process exits with status 0 if the test case passes, 1 if it fails or the run ends in an error, and 2 if the command line is invalid.

In `dev.hegel:hegel-lowlevel`, `Libhegel` gains `settingsFromString` (`hegel_settings_set_from_string`), `setDefaultProfile` (`hegel_set_default_profile`), `settingsGetVerbosity` (`hegel_settings_get_verbosity`) and `settingsGetSuppressHealthCheck` (`hegel_settings_get_suppress_health_check`).

## 0.11.2 - 2026-11-10

This patch adds a weighted generator for booleans, `booleans(double p)`.

```java
booleans(1.0) // always true
booleans(0.7) // 70% probability of true
booleans(0.0) // always false
```

## 0.11.1 - 2026-11-09

This patch lets a long state-machine run explore more than one configuration. Between rounds, a state machine now occasionally redraws its value distribution, the rules each worker has enabled, and the concurrency level. Previously these were fixed for the whole test case, so a single long-running test case kept one configuration for its whole run.

A concurrent machine now always starts `maxConcurrency` worker threads, and only the current concurrency level's worth of them run rules in a round. A failure report notes `Concurrency level: n` at the first round and whenever the level changes.

## 0.11.0 - 2026-11-03

This release lets a rule of a concurrent state machine belong to several concurrency groups, and renames `@Rule(group = ...)` to `@Rule(groups = ...)`. A rule in several groups runs in the rounds of each of them, so it can overlap the rules of every group it names. A bare `@Rule` still indicates the anonymous group. The groups of one rule must be distinct; the engine rejects a repeated group with an `IllegalArgumentException`.

Before:

```java
@Rule(group = "write")
void write(TestCase tc) { /* ... */ }
```

After:

```java
@Rule(groups = "write")
void write(TestCase tc) { /* ... */ }

@Rule(groups = {"write", "flush"})
void read(TestCase tc) { /* ... */ }
```

Here `read` may run concurrently with `write` in one round and with `flush` in another, while `write` and `flush` never overlap each other, which is how a read can catch a flush that briefly hides a key in a two-tier store.

## 0.10.4 - 2026-10-28

This release updates the bundled libhegel engine to 0.49.0.

## 0.10.3 - 2026-10-22

This patch moves Hegel for Java into the [hegeldev/hegel](https://github.com/hegeldev/hegel) monorepo, next to the engine it drives. The artifacts are used exactly as before, but they are now built and tested against the in-tree libhegel, so this release also updates the bundled engine from 0.45.0 to 0.48.0. The engine changes a Java user can see:

- A run that never generates a valid test case now ends in the engine's `Unsatisfiable` error (a `HegelException` from `Hegel.test`) however the health checks are configured. Before, a test whose `assume` or `filter` rejected every input passed vacuously once the filter-too-much health check was suppressed. The engine also no longer cuts a run short after a handful of consecutive repeated rejections, which could make a test over a small input space fail the filter-too-much check, or pass without a valid input, roughly one time in twenty.
- `Generators.fromRegex` now records each drawn string as a single choice constrained by the pattern, so a failure shrinks within the pattern instead of re-running the generator: a `\d` shrinks to `0`, and `(?:bbbb|a)` shrinks to `a` rather than stopping at `bbbb`. Failures that earlier engine versions saved for a regex generator no longer replay and are dropped from the database like any stale entry. A pattern that no string over its alphabet can match (`abc` over an alphabet of `def`, `\d` over letters, or `(?!)`) now fails up front with an `IllegalArgumentException` naming the pattern and the alphabet, where it used to be built and then reject every draw. Patterns may use `\z` as a spelling of `\Z`. Regex and text generators use the Unicode 17.0 tables (they were 15.1).
- `Failure.nondeterministic()` is now true only for a failure the run actually saw fail to reproduce. Before, every failure of a run that had switched to nondeterministic handling carried a caveat, so a failure that reproduced on every replay could be reported as "confirmed: failed 20 of 20 replays".
- Replaying a reproduce blob with `Settings.reproduceFailure` against a test whose draws have changed no longer continues past the point where the test's draws leave the recording: the replay counts as a miss, and a blob none of whose replays reproduced is reported as stale, with an output line naming where the draws diverged. Before, a failure the changed test happened to reach on fresh draws could be reported as the blob's failure.
- Generation and shrinking improved along the way: targeting with `TestCase.target` starts after a short warm-up in runs of 1,000 or more test cases instead of halfway through; bounded integers whose failing values are sparse (such as multiples of six) shrink to the minimum instead of stalling; integer ranges wider than 128 bits draw ordinary values spread over the range's orders of magnitude rather than almost always near the top; span mutation no longer skews small finite spaces toward the all-zero sequence; and a smaller failure found while shrinking another is now shrunk before it is reported. Seeded runs may generate different values from this version on. Health check and `Unsatisfiable` messages drop their Rust syntax and name the check and setting plainly, and verbose output announces every executed test case with `Running test case`.
- Every distinct failure a run finds is persisted to its database, and a run that found several reports only the smallest unless `reportMultipleFailures` is on.
- A double draw whose bounds leave only an infinity while infinities are disallowed is rejected with an `IllegalArgumentException` instead of failing as an internal error.
- Under Antithesis, `Backend.URANDOM` (the shipped `workload` profile) now takes its entropy from the Antithesis fuzzer directly through `libvoidstar`, so the fuzzer sees every draw as a request of its own; elsewhere it reads `/dev/urandom` as before.

The engine also gained a `stop_on_first_failure` setting (on by default; turned off, a run spends its whole `testCases` budget before reporting and replays every stored failure), grammar-based string generation from Lark grammars, a per-process Unicode version for the string generators, and a structured run-error kind. None of these have a Java API yet; the `HEGEL_STOP_ON_FIRST_FAILURE` environment variable and the `stop_on_first_failure` key in `hegel.toml` already reach the engine, since it reads them itself.

















## 0.10.2 - 2026-10-16

This patch adds `Generators.optionalInts`, `Generators.optionalLongs` and `Generators.optionalDoubles`,
which generate the primitive optionals `OptionalInt`, `OptionalLong` and `OptionalDouble` the same way
`Generators.optional` generates `Optional<T>` ([#27](https://github.com/hegeldev/hegel-java/issues/27)).
Each one generates either an empty optional or a value from the generator you pass in, and shrinks
toward empty.

```java
Generator<OptionalLong> max = Generators.optionalLongs(Generators.longs().min(0).max(100));
```

`Generators.forType` and `Generators.records` now also derive generators for these types, so a record
like `record Stats(long count, OptionalLong max, OptionalDouble mean)` no longer fails with
`No default generator for java.util.OptionalLong`.
## 0.10.1 - 2026-10-07

This patch upgrades the bundled libhegel engine from 0.44.0 to 0.45.0.

`Generators.fromRegex` now generates patterns that contain the NUL character the way Python's `re`
reads them: `fromRegex("a\0b")` generates `"a\0b"`. Before, the pattern crossed into the engine as a
NUL-terminated string, so the NUL was replaced by U+FFFD on the way and the generated strings did not
match the pattern. The engine now takes the pattern as a length-delimited buffer, and the bindings
pass it that way.

The engine also fixes several ways `fromRegex` could generate a string that does not match its
pattern as Python's `re` reads it, or reject a string it could have generated: under `(?i)`,
characters are compared by Python's case-folding rules, so `(?i)[^k]` no longer generates the Kelvin
sign; under `(?a)`, case-insensitivity folds only ASCII letters and explicit characters outside ASCII
are kept rather than dropped; and a repetition or alternation whose body the alphabet cannot supply
no longer trips the filter-too-much health check.

A reproduce blob that the engine cannot decode (corrupt, or from an incompatible engine version) is
now rejected before any run starts: `Settings.reproduceFailure` and `@HegelTest(reproduceFailure =
...)` throw a `HegelException` whose message says the blob "could not be decoded", instead of starting
a run that ends in an error. Likewise, a run started while `ANTITHESIS_OUTPUT_DIR` names a directory
that does not exist fails up front with the engine's diagnostic.
## 0.10.0 - 2026-10-01

This release adds concurrent stateful testing. Running a state machine with
`Stateful.Options.maxConcurrency` above 1 makes the engine draw a concurrency level for each test
case and the driver run that many worker threads, which apply the machine's rules at the same time
on the same machine object, so races and lost updates surface as invariant failures like any other
bug:

```java
class Counter {
  private final Map<String, Integer> store = new ConcurrentHashMap<>();
  private final AtomicInteger increments = new AtomicInteger();
  private final ConcurrentPool<String> keys;

  Counter(TestCase tc) {
    keys = new ConcurrentPool<>(tc);
  }

  @Rule(group = "ops")
  void register(TestCase tc) {
    String key = tc.draw(text().minSize(1).maxSize(3));
    store.putIfAbsent(key, 0);
    keys.add(tc, key);
  }

  @Rule(group = "ops", weight = 3)
  void increment(TestCase tc) {
    String key = tc.draw(keys.reusable());
    store.put(key, store.get(key) + 1); // racy: a lost update
    increments.incrementAndGet();
  }

  @Rule(group = "audit")
  void audit(TestCase tc) {
    tc.note("store holds " + store.size() + " keys");
  }

  @Invariant
  void noLostUpdates(TestCase tc) {
    assertEquals(increments.get(), store.values().stream().mapToInt(Integer::intValue).sum());
  }
}

@HegelTest
void counterUnderContention(TestCase tc) {
  Stateful.run(new Counter(tc), tc, Stateful.options().maxConcurrency(4));
}
```

Execution proceeds in rounds. Each round the engine picks one concurrency group (`@Rule(group =
"...")`; rules that name none share the anonymous group), every worker applies a few of that group's
rules concurrently, and once all workers have finished the round the sampled invariants run on the
driving thread. Rules in the same group may therefore overlap in time, rules in different groups
never do, and invariants never overlap a rule. Rules run on the same machine object from several
threads, so its state must be safe for concurrent access; each rule receives its worker's own
`TestCase` and must draw only through it. The new `ConcurrentPool` is the thread-safe counterpart of
`Pool` for passing generated values between concurrent rules; its `add` takes the calling rule's test
case. A failure report groups each round's draws and notes by worker under the round's header, every
line stamped `[worker N +X.XXXms]` with the time since the machine started:

```
Concurrency level: 2
---------------- Round 1: group "ops" ----------------
[worker 0 +0.412ms] Rule: increment
[worker 0 +0.437ms] draw_1 = "a";
[worker 1 +0.415ms] Rule: increment
[worker 1 +0.440ms] draw_2 = "a";

java.lang.AssertionError: expected: <2> but was: <1>
```

When a rule fails in one worker the other workers finish their round before the failure is
reported, and when several workers fail in the same round the lowest-numbered worker's exception is
reported with the others noted as dropped. A concurrency bug that depends on thread scheduling may
not reproduce on every replay; the engine then confirms it by repeated replay and reports it with a
caveat, as for any nondeterministic failure.

`Stateful.options()` is the new way to configure a run:
`Stateful.run(machine, tc, Stateful.options().stepCount(30).minConcurrency(2).maxConcurrency(4))`.
The existing `run(machine, tc)` and `run(machine, tc, stepCount)` overloads are unchanged and keep
running the machine sequentially on the calling thread, with the same output and choice sequences
as before, so stored failures for existing stateful tests remain valid.

In `dev.hegel:hegel-lowlevel`, `Libhegel` gains `testCaseClone` (`hegel_test_case_clone`; a draw,
so it returns the raw return code and reports `E_STOP_TEST` on a replay of a shorter sequence) and
`testCaseSetWorker` (`hegel_test_case_set_worker`). Bindings implementing `Libhegel` must add the
two methods, which is what makes this a minor release; the `dev.hegel:hegel` and
`dev.hegel:hegel-jna` frontends only gain API.
## 0.9.0 - 2026-09-28

This release upgrades the bundled libhegel engine from 0.43.4 to 0.44.0, which handles
nondeterministic tests instead of refusing them, and changes the `Failure` API accordingly.

A test whose outcome changes when the same generated data is replayed — because it depends on hidden
global state, time, an outside service, or thread scheduling — previously aborted the run with a
`HegelException` reading "Flaky test detected". The engine now switches such a run to
nondeterministic handling: a discovered failure is confirmed by repeated replay before it is shrunk
or saved to the database, shrunk under a guard on how much reproduction reliability a shrink step may
trade away, and reported with a *caveat* quoting the run's own replay evidence. `Hegel.test` then
throws the test's own exception as for any other failure, and the printed report carries the caveat:

```
x = 11;
note: nondeterministic failure, confirmed: failed 7 of 20 replays at confirmation and 1 of 2 at report time

To reproduce this failure, replay it with:
    @HegelTest(reproduceFailure = "...")
```

A failure that never reproduces after its discovery still fails the run, reported as
`unconfirmed failure: failed 0 of 10 replays after the observed failure` and without a reproduce
blob. A reproduce blob from a nondeterministic failure records the failing runs the engine saw, and
`Settings.reproduceFailure` / `@HegelTest(reproduceFailure = ...)` now replays a blob until one of
its replays fails, under a bounded budget, instead of judging it stale after a single attempt; a
blob none of whose replays fail reports that "the supplied failure blob did not reproduce a failure".

The new `Settings.nondeterminismStrictness` (and `@HegelTest(nondeterminismStrictness = ...)`)
controls the reaction: `NondeterminismStrictness.QUIET` (the engine's default) switches silently,
`WARN` prints a one-line notice once per run, and `ERROR` aborts the run with the previous
flaky-test error, for suites that use determinism as a lint. It is a profile setting like any other
(`nondeterminism_strictness = "error"` in `hegel.toml`), the `HEGEL_NONDETERMINISM_STRICTNESS`
environment variable (`quiet`, `warn` or `error`) overrides it for one run, and a value set in Java
wins over both.

The engine now also runs every failure it is about to report one final time itself, so hegel-java no
longer replays reproduce blobs after a run: the reported draws, notes and exception come from the
engine's own final replay, and a failing test's body runs once less per reported failure. Two
visible consequences. `TestCase.isFinal()` is now true on every execution the engine stamps for the
failure report — the final replay of a counterexample, but also the short replays that confirm a
discovered failure — so a body that uses it to gate expensive diagnostics may run them a few times
per failure rather than once. And a `Reporter` receives the counterexample's `draw` and `note`
callbacks (flagged `finalReplay = true`) when the failure is reported, after the run loop, rather
than live while a replay executes; the order of callbacks is unchanged.

`Failure` changes shape to carry the caveat and to admit failures without a blob:

```java
// before
String blob = f.reproduceBlob();
Optional<Throwable> e = f.exception();
if (f.flaky()) { ... }

// after
Optional<String> blob = f.reproduceBlob();   // empty for an unconfirmed failure or a blob replay
Throwable e = f.exception();                 // always present
Optional<String> caveat = f.caveat();        // present for a nondeterministic failure
if (f.nondeterministic()) { ... }
```

`Failure.flaky()` is gone: the engine no longer hands back a failure whose replay passed. A
`Failure.reproduceBlob()` is also empty for a failure reproduced from a `reproduceFailure` blob, since
the caller already holds it.

In `dev.hegel:hegel-lowlevel`, `Libhegel` gains `runStartBlob` (`hegel_run_start_blob`),
`testCaseShouldCapture` (`hegel_test_case_should_capture`), `failureCaveat` (`hegel_failure_caveat`)
and the `settingsNondeterminismStrictness` / `settingsGetNondeterminismStrictness` pair, and
`Abi.RUN_STATUS_FAILED_NONDETERMINISTIC` is removed along with the ABI value it mirrored; a failing
nondeterministic run reports plain `RUN_STATUS_FAILED`. Bindings implementing `Libhegel` must add
the new methods.

Between 0.43.4 and 0.44.0 the engine also improved float generation, so tests on floats reach
overflow, underflow, cancellation and special-value bugs far more often (each test case draws its own
mixture of float categories, and bounded ranges cover every power-of-two scale they touch); roughly
halved the per-case cost of text generators built inside the test body by sharing built alphabets
between generators with the same constraints; shrinks a size drawn twice — the rows and columns of a
square matrix — while the values it governs still vary, reaching the smallest failing square; and
picked up correctness fixes in its arbitrary-precision integer dependency.
## 0.8.0 - 2026-09-28

This release upgrades the bundled libhegel engine from 0.42.4 to 0.43.4, adds rule weights to
stateful testing, and hands the `HEGEL_*` settings environment variables to the engine.

A `@Rule` may now carry a weight, a hint about how often the engine should pick it relative to the
machine's other rules:

```java
@Rule(weight = 5)
void get(TestCase tc) { ... }

@Rule
void evictEverything(TestCase tc) { ... }
```

A plain `@Rule` has weight 1. The weight must be finite and strictly positive, and it is not a
distributional guarantee: each test case still enables a random subset of rules, so a rule's
realized frequency depends on which others are enabled alongside it.

The engine now applies the `HEGEL_TEST_CASES`, `HEGEL_DATABASE`, `HEGEL_SEED`, `HEGEL_DERANDOMIZE`,
`HEGEL_PRINT_BLOB` and `HEGEL_STATISTICS` environment variables itself, so hegel-java reads them the
same way as every other Hegel frontend. They sit between the settings profile and the settings
written into a test: a variable wins over `hegel.toml` and the shipped profiles, and a value given
through `Settings` or `@HegelTest` wins over the variable. `HEGEL_TEST_CASES=10000 mvn test` runs
every test that does not set its own budget with 10000 cases; `@HegelTest(testCases = 5)` keeps
its 5. A malformed variable fails the run with an `IllegalArgumentException` naming it.

This also fixes a gap in the previous release: hegel-java sent its own default of 100 test cases to
every run, so `test_cases` in a `hegel.toml` profile never took effect. Values left unset in Java
now genuinely fall through to the engine, and the `Settings` a `Reporter` receives in `runStarted`
carries the values the engine resolved. As a consequence the default for printing a reproduce blob
per failure now comes from the engine, whose shipped profiles turn it on: failing tests print a
`@HegelTest(reproduceFailure = "...")` line unless `Settings.printBlob(false)`,
`@HegelTest(printBlob = OptBoolean.FALSE)`, `HEGEL_PRINT_BLOB=false`, or a profile turns it off.
For the same reason, `@HegelTest.printBlob` is now an `OptBoolean` rather than a `boolean`:
replace `printBlob = true` with `printBlob = OptBoolean.TRUE`. `@HegelTest.testCases` defaults to
`0`, meaning the engine's value; any positive value behaves as before.

hegel-java's own CI detection is gone. The engine selects its `ci` profile on the same servers and
does the same things (deterministic runs, database disabled), and additionally suppresses the
`TOO_SLOW` health check there; unlike the Java logic it replaces, it can be overridden by
`HEGEL_DERANDOMIZE`, `HEGEL_DATABASE`, or a `[profiles.ci]` section in `hegel.toml`.

In `dev.hegel:hegel-lowlevel`, only code that implements or calls `Libhegel` directly is affected;
users of `dev.hegel:hegel` and `dev.hegel:hegel-jna` need not change anything beyond the annotation
attribute above. `Libhegel.newStateMachine` takes a new `double[] ruleWeights` argument after
`ruleGroups` (`null` for all-equal weights, the previous behaviour). `Libhegel.settingsNew` now
returns the raw result code and writes the handle to a `long[]` out-parameter, because constructing
the handle is where the engine applies the environment variables and can fail with
`Abi.E_INVALID_ARG`:

```java
// before
long s = lib.settingsNew();

// after
long[] out = new long[1];
int rc = lib.settingsNew(out);
```

`Libhegel` gains `settingsPrintBlob`, `settingsGetTestCases` and `settingsGetPrintBlob`, bound to
the engine's setter and getters of the same names.

The engine's shrinker also improves in four situations (values that must stay equal to each other,
list elements whose deletion has to be paid for by a later draw, pairs of numbers bound by their
product, and integers whose failing values are sparse multiples), and opening a span is cheaper,
which lowers the per-draw overhead of every generator.
## 0.7.0 - 2026-09-25

This release upgrades the bundled libhegel engine from 0.37.6 to 0.42.4. The engine's shrinker now
reaches minimal examples in several situations where it previously stopped short (pairs of draws a
test pins together, `oneOf` alternatives that must switch to a shorter branch, failures that only
occur at multiples of a round number, bounded floats whose failing range excludes zero), a panic
during span reordering that could lose the shrunk counterexample is fixed, a memory leak in string
draws is fixed, and the limit on the number of choices a single test case may make rises from
8,192 to 1,048,576 (suppressing the `TEST_CASES_TOO_LARGE` health check removes it entirely).

The only breaking changes are in `dev.hegel:hegel-lowlevel`, and only code that implements or calls
`Libhegel` directly is affected; users of `dev.hegel:hegel` and `dev.hegel:hegel-jna` need not
change anything. `Libhegel.newStateMachine` takes a new `stepCount` argument after the concurrency
bounds (the engine no longer has a default; 50 is the conventional choice), the `Abi.LABEL_*` and
`Abi.BACKEND_AUTO` constants are removed along with their engine counterparts, and
`Abi.VERBOSITY_NORMAL` and `Abi.VERBOSITY_QUIET` swap values (`NORMAL` is now 0). The verbosity
constants are inlined at compile time, so code built against 0.6.1 must be recompiled to send the
right value.

Settings defaults are now resolved by the engine from named profiles, so hegel-java reads the same
`hegel.toml` as every other Hegel frontend: a `hegel.toml` in the working directory or one of its
parents (or the file named by `HEGEL_CONFIG`) applies to every run, and `HEGEL_DEFAULT_PROFILE`
selects the profile in effect. Settings given explicitly in Java, whether through `Settings` or
`@HegelTest`, still take precedence. `Backend.AUTO` now means exactly that the engine's profile
chooses: the shipped `workload` profile, selected inside Antithesis, uses `URANDOM`, and every other
profile uses `DEFAULT`.

Span labels no longer carry meaning beyond identity: the engine treats two spans with the same
label as coming from the same generator and does nothing else with them. The `Label` constants are
now derived from `dev.hegel.<kind>` names with the same FNV-1a hash as `Label.of`, and the new
`Label.combine(long...)` derives the label of a generator built from other generators from its own
label and its components', matching the engine's `hegel_label_combine`, so that a list of integers
and a list of strings get different labels while every list of integers gets the same one:

```java
long myList = Label.of("mylib.list");
long myListOfIntegers = Label.combine(myList, Label.of("mylib.integers"));
```

The stateful step count is now a per-machine parameter rather than an engine default. `Stateful.run`
keeps using 50 steps per test case (`Stateful.DEFAULT_STEP_COUNT`), and a new
`Stateful.run(machine, tc, stepCount)` overload sets a different budget; each sampled invariant runs
with probability `1 / stepCount` after a step.
## 0.6.1 - 2026-09-16

Hegel can now be used as a library by other JVM frontends (hegeldev/hegel-java#12).

- New `Hegel.run(body, settings, reporter)` returns a `RunReport` instead of throwing: the verdict
  (`RunStatus`), per-outcome case counts (`RunStatistics`), the engine's message for an errored
  run, and one `Failure` per distinct counterexample carrying the body's exception, the labelled
  top-level draws of the minimal example as Java values, the notes, the engine's origin string, and
  the reproduce blob. `RunReport.throwIfFailed()` reproduces `Hegel.test`'s throwing behaviour.
- New `Reporter` interface receives everything a run prints as callbacks (engine output, case
  start/finish, final-replay draws and notes, each failure, the final report). Hegel no longer
  writes to `System.err` directly: `Hegel.test` uses `Reporter.printing(System.err)`, which prints
  exactly what it printed before, and `Reporter.silent()` turns output off. Both `Hegel.test` and
  `Hegel.run` accept a reporter as an optional third argument.
- `Hegel.test` now returns the `RunReport` of a passed run. This is source-compatible (callers that
  ignored the `void` result compile unchanged) but code compiled against an earlier release must be
  recompiled.
- New `TestCase.isFinal()` tells a test body whether it is running the final replay of a
  counterexample, where its own diagnostics will be seen.
- New `TestCase.span(label, body)` and public `Label` constants (plus `Label.of(name)` for minting
  stable custom labels) let custom composite generators enclose their draws in a labelled span, so
  the engine shrinks the structure as a unit. `TestCase.startSpan`/`stopSpan` are now documented.
- New `Settings.infrastructurePackages(prefixes...)` lists a frontend's own class-name prefixes so
  they are skipped, like Hegel's and JUnit's, when locating the user frame a failure was thrown from.
- Reported draw names now follow the other Hegel frontends: a label drawn more than once in a case
  is numbered from its second use (`x`, `x_2`, `x_3`) so no value is lost, and unlabelled draws are
  numbered among themselves (`draw_1`, `draw_2`, ... — previously a labelled draw also advanced the
  counter). A note made inside a composite generator is now reported after the enclosing draw's
  value rather than before it.
- `Settings.verbosity` now governs the frontend's own output as documented: `QUIET` prints no
  draws or notes, and `VERBOSE`/`DEBUG` report every case's draws and notes, not only the final
  replay's.
- A checked exception thrown from a test body (possible from Kotlin, Clojure, and other frontends)
  is now rethrown as-is instead of failing with a `ClassCastException`.

New artifact `dev.hegel:hegel-lowlevel` (Java 17+), for people binding Hegel or building a frontend
from scratch. It holds only the binding contract: the `Libhegel` interface (one method per
`hegel_*` function, raw handles and return codes), the `Abi` constants, `LibraryLoader`,
`LibhegelException`, and the `LibhegelBackend` service provider interface. `Libhegel.load()` finds
whichever binding is on the classpath. Both `dev.hegel:hegel` and `dev.hegel:hegel-jna` now depend
on it and register their bindings as service providers; nothing changes for their users. The
package is marked experimental: implementors should expect new methods as the engine grows.
`HegelException` now extends `LibhegelException`.
## 0.6.0 - 2026-09-10

This release upgrades the bundled libhegel engine from 0.32.5 to 0.37.6. Along with engine-side
improvements to shrinking (stateful shrinking no longer keeps redundant steps and runs about 40%
faster; collections of expensive elements shrink further), the failure database (interrupting a
run mid-shrink can no longer lose a failure), and the health checks (`TooSlow` is suppressed by
default in CI, and every health check and the database are disabled inside Antithesis), it carries
three changes that may require updating your tests.

**Single-test-case mode is gone.** The engine removed it, so `Mode`, `Settings.mode(Mode)`, and
`@HegelTest(mode = ...)` no longer exist. Every run drives the full property-test loop. To run
exactly one test case per invocation, set the test-case budget to 1 instead: the engine then skips
the simplest-example probe and generates one random case.

Before:

```java
@HegelTest(mode = Mode.SINGLE_TEST_CASE)
void probe(TestCase tc) { ... }
```

After:

```java
@HegelTest(testCases = 1)
void probe(TestCase tc) { ... }
```

Unlike the old mode, a failing one-case run is still shrunk and replayed.

**Stateful invariants are now sampled.** `@Invariant` methods previously ran after every rule. They
now run in full on the machine's initial and final state and are sampled in between: after any given
rule, each invariant runs with probability `1 / stepCount`, which keeps an invariant's expected cost
per test case constant as the step count grows. An invariant that must observe every intermediate
state — including one that mutates state when checked — can opt out of sampling with the new
`alwaysRun` attribute:

```java
@Invariant(alwaysRun = true)
void noUnobservedWrites(TestCase tc) {
    assertTrue(writesSinceLastCheck <= 1);
    writesSinceLastCheck = 0;
}
```

The failure report's `Initial invariant check.` line is reworded to `Checking invariants on the
initial state.` (with a matching line for the final check), and is only printed for machines that
have invariants.

**Times are nanosecond-precise.** `Generators.times()` and `Generators.datetimes()` now generate
and honour bounds at nanosecond rather than microsecond resolution. Bounds are no longer snapped to
whole microseconds, the default upper bound is `23:59:59.999999999`, and a lower bound of
`LocalTime.MAX`, which used to be rejected, is now a valid one-value range.
## 0.5.1 - 2026-08-28

This patch adds a second published artifact, `dev.hegel:hegel-jna`, which binds the native engine
over [JNA](https://github.com/java-native-access/jna) and runs on Java 17+. The existing
`dev.hegel:hegel` artifact is unchanged: it binds over the Foreign Function and Memory API and
requires Java 22+.

Both artifacts expose the identical `dev.hegel` API and behave the same, so tests written against
one run unchanged against the other. Depend on exactly one of them — `hegel` on Java 22+, or
`hegel-jna` on older JVMs:

```xml
<dependency>
  <groupId>dev.hegel</groupId>
  <artifactId>hegel-jna</artifactId>
  <version>0.5.1</version>
</dependency>
```

`hegel-jna` pulls in `net.java.dev.jna:jna` as its only dependency. On JDK 24+ pass
`--enable-native-access=ALL-UNNAMED` to silence the JVM's native-access warning (the flag is
accepted on every supported JDK).
## 0.5.0 - 2026-08-28

This release upgrades the bundled libhegel engine from 0.14.14 to 0.32.5, rewriting the FFM
binding layer against the engine's modern typed-draw C ABI. It brings roughly two months of engine
correctness, shrinking, and performance improvements, plus several new features.

New features:

- **Stateful (model-based) testing.** Annotate methods of a state-machine class with `@Rule` and
  `@Invariant` and drive it with `Stateful.run(machine, tc)`; the engine picks which action runs
  next, and failing action sequences shrink like any other generated value. A `Pool` tracks
  previously generated values so rules can reuse or consume them.

  ```java
  class StackMachine {
    private final Deque<Integer> stack = new ArrayDeque<>();

    @Rule
    void push(TestCase tc) {
      stack.push(tc.draw(integers()));
    }

    @Rule
    void pop(TestCase tc) {
      tc.assume(!stack.isEmpty());
      stack.pop();
    }

    @Invariant
    void neverNegative(TestCase tc) {
      assertTrue(stack.size() >= 0);
    }
  }

  @HegelTest
  void stackBehaves(TestCase tc) {
    Stateful.run(new StackMachine(), tc);
  }
  ```

- **Failure reproduction blobs.** `new Settings().printBlob(true)` (or
  `@HegelTest(printBlob = true)`) prints a copy-pasteable base64 blob with each reported failure;
  `reproduceFailure("<blob>")` replays exactly that test case, bypassing generation and shrinking.

- **Antithesis support.** `new Settings().backend(Backend.URANDOM)` sources every choice from
  `/dev/urandom`, handing the [Antithesis](https://antithesis.com/) fuzzer control over the entire
  test case. The default (`Backend.AUTO`) selects it automatically when running inside Antithesis.

- **`allowSubnormal` on `floats()` and `doubles()`**, for testing code that may run with
  flush-to-zero floating point (e.g. compiled with `-ffast-math`).

- **Bounded temporal generators.** `dates()`, `times()`, and `datetimes()` accept inclusive
  `min`/`max` bounds, and bounded dates shrink toward 2000-01-01. `domains()` gains
  `maxLength(int)`.

- **Engine output routing.** Engine-emitted output (verbose progress, warnings) now flows through
  the same stream as the failing-example report instead of always going to stderr.

Engine fixes picked up by the upgrade include: unbounded `doubles()` no longer returning
`Double.MAX_VALUE` most of the time, integer and string draws no longer being dominated by the
"interesting constants" pool, bounded values actually shrinking toward their target instead of 0,
regex anchors (`\b`, `\B`, `$`) respected in non-final positions, Unicode category filters covering
astral planes, several shrinker crashes and runaway-execution bugs, flaky tests reported as flaky
instead of under a wrong origin, and substantially more effective shrink passes.

This release also fixes derandomized seeds in CI. A derandomized run derives its seed from the
test's database key, which hegel-java previously sent only when the example database was enabled —
and CI disables the database. Every named test in a CI run therefore derandomized from the same
fallback key and saw the same inputs. Each named test now derives its seed from its own name, so
repeated runs of one test stay deterministic while different tests still see different inputs.

Breaking changes:

- Custom `Generator` implementations must now implement `doDraw(TestCase)`; the CBOR schema
  protocol (`asBasic()`/`BasicGenerator`) no longer exists, and `TestCase` exposes typed draw
  bridges instead of `generateFromSchema`. Generators built purely from `Generators` factories and
  combinators are unaffected.
- `text()` and `binary()` now default to a maximum size of 100 (or `minSize + 100` for larger
  minimums) instead of unbounded, matching the other Hegel frontends; set an explicit `maxSize` for
  longer values.
- A generator configuration the engine rejects (an empty text alphabet, an invalid regex) now
  throws `IllegalArgumentException` carrying the engine's diagnostic instead of `HegelException`,
  and conflicting float bound/special-value combinations are rejected at construction time.
- `reportMultipleFailures(true)` aggregates only when several distinct bugs are found; a run that
  finds a single bug now rethrows it directly (preserving its type and stack trace) instead of
  wrapping it in a one-entry "Hegel found 1 failing example" report, matching the other Hegel
  frontends.
- The `com.upokecenter:cbor` dependency is gone.
## 0.4.2 - 2026-08-13

This patch adds Windows support (x86-64 and arm64). The jar now bundles the Windows engine alongside the Linux and macOS ones, so Hegel tests run on Windows with no extra setup.

On Windows, a `libhegel.dll` placed on `PATH` takes precedence over the bundled engine (matching `LD_LIBRARY_PATH` on Linux and `DYLD_LIBRARY_PATH` on macOS), and the bundled engine is unpacked to a per-user cache under `%LOCALAPPDATA%`. `HEGEL_LIBHEGEL_PATH` overrides both, as on every OS.
## 0.4.1 - 2026-07-31

Fix error when cache directory for libhegel could not be written to, for example inside of a sandbox.
## 0.4.0 - 2026-07-09

This release changes the default value of `fullmatch` in `fromRegex` from `false` to `true`.
## 0.3.0 - 2026-06-29

Change the `Generators.uuids()` return type from `String` to `java.util.UUID`, and expose version configuration as a `uuids().version(v)` method.
## 0.2.0 - 2026-06-26

Improve Java Platform Module System support:

- Define `Automatic-Module-Name: dev.hegel` in the jar manifest, giving the artifact a stable
  module name on the module path.
- `@HegelTest` now invokes the test method through the JUnit platform's reflection support, so
  modular consumers no longer have to open their test package to `dev.hegel`.
## 0.1.1 - 2026-06-12

This release fixes the display of our published javadocs to include package info, and has no other functional changes.
## 0.1.0 - 2026-06-10

Initial release.
