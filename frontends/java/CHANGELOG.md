# Changelog

## 0.16.4 - 2026-12-28

This patch fixes `floats()` and `doubles()` to report an invalid-argument error instead of an internal engine error when exclusive bounds with `allowSubnormal(false)` leave no valid float.

This release updates the bundled libhegel engine to 0.53.10.

## 0.16.3 - 2026-12-21

This release updates the bundled libhegel engine to 0.53.8.

This release moves the bundled libhegel engine out of the `dev.hegel:hegel` and `dev.hegel:hegel-jna` jars into a new artifact, `dev.hegel:hegel-natives`, which both depend on. Each release previously published the engine for every platform twice, once in each jar.

Nothing changes for a build that depends on `dev.hegel:hegel` or `dev.hegel:hegel-jna`: Maven and Gradle fetch `hegel-natives` as a transitive dependency. A build that copies the Hegel jar by hand, or excludes transitive dependencies, must now include `hegel-natives` as well, or set `HEGEL_LIBHEGEL_PATH`.

## 0.16.2 - 2026-12-15

This release updates the bundled libhegel engine to 0.53.7.

## 0.16.1 - 2026-12-15

This release renames an internal class.

## 0.16.0 - 2026-12-15

This release adds observability: the engine's record of what each test case did, in the [Hypothesis observability format](https://hypothesis.readthedocs.io/en/latest/reference/internals.html#observability), can be written to files and delivered to listeners in the test process.

`Settings.observability` turns the files on, and `Settings.observabilityPhases` chooses the phases whose test cases are recorded (generate and target by default). `@HegelTest` has the matching `observability` and `observabilityPhases` attributes.

```java
Hegel.test(body, new Settings().observability(true));
Hegel.test(body, new Settings().observability(Path.of("build/observed")).observabilityPhases(Phase.GENERATE, Phase.SHRINK));

@HegelTest(observability = "default")
void property(TestCase tc) { ... }
```

`Observability.observe` registers a listener for the runs of the calling thread, and `Observability.observeAllThreads` one for every thread's. Neither needs the setting. Each record arrives as a `TestCaseObservation` or an `InfoObservation`, with the JSON line it was read from:

```java
try (Observability.Registration listening = Observability.observe(observation -> {
    if (observation instanceof TestCaseObservation testCase) {
        System.out.println(testCase.status() + " " + testCase.representation());
    }
})) {
    Hegel.test(body);
}
```

Each test case's record holds its status, representation, notes, events and phase, and what the test itself did:

- `arguments` are its top-level draws under the names they print with (`x_1`, `draw_1`), with records, maps, collections and arrays kept as structure. A top-level `drawSilent` is an argument too, named `draw_silent`.
- `timing` has `generate:<name>` for each draw, `execute:test` for the body and `overall:gc` for garbage collection. A stateful test adds `generate:rule:<name>`, `execute:rule:<name>` and `execute:invariant:<name>`.
- The metadata counts how often each `assume` call held, and a test case that gave up on a failed assumption says so, with the file and line of the call.

A test case the engine does not observe collects none of this.

This release also fixes the `observability` and `observability_phases` keys of a `hegel.toml` profile, and `Settings.set("observability", ...)`, which were silently ignored. `HEGEL_OBSERVABILITY` and the `--observability` option of `Hegel.main` already worked.

The `Libhegel` interface of `hegel-lowlevel` gains `settingsObservability`, `settingsGetObservability`, `settingsObservabilityPhases`, `settingsGetObservabilityPhases`, `runSetObservabilityCallback`, `addObservabilityCallback`, `removeObservabilityCallback`, `testCaseWantsObservation`, `testCaseSetObservationData` and `testCaseSetObservationMetadata`. This is the breaking part of the release: an implementation of `Libhegel` outside this repository has to add them.

## 0.15.0 - 2026-12-15

This release makes the engine's settings resolution the single source of truth for every setting, exposes the settings and profiles that had no Java API, types the exceptions for runs the engine aborts, replays every stored failure it is given, and fixes several native memory leaks.

A `Settings` now holds a value for every engine setting, resolved through the engine when it is created. `new Settings()` resolves the engine's default profile (a `hegel.toml`, the shipped `development`, `ci` and `workload` profiles) with the `HEGEL_*` environment variables applied over it, `Settings.fromProfile(name)` resolves the named profile, and each fluent method replaces one resolved value. Before, a `Settings` recorded only what the test set and the engine filled in the rest when the run started; every run also sent `verbosity` (normal) and `reportMultipleFailures` (off), overriding whatever a `hegel.toml` profile or the environment said. The consequences:

- `Settings.registerProfile` and `Settings.setDefaultProfile` are not retroactive: a `Settings` created before the call keeps the values it resolved. Register profiles before the settings that use them are created.
- A malformed `hegel.toml` or `HEGEL_*` variable, or an unknown profile, throws an `IllegalArgumentException` from `new Settings()` or `Settings.fromProfile` rather than from the run.
- There is no "unset" value any more. `Database.unset()` is gone: a `Settings` resolves its database from the profile, and `Database.defaultLocation()`, `Database.disabled()` and `Database.path(...)` replace it. `Verbosity.DEFAULT`, `Backend.AUTO` and `NondeterminismStrictness.DEFAULT` remain as the defaults of the `@HegelTest` attributes, which leave the resolved value in place, but `Settings.verbosity`, `Settings.backend` and `Settings.nondeterminismStrictness` reject them with an `IllegalArgumentException`.
- The `@HegelTest` attributes keep their sentinel defaults (`testCases = 0`, `seed = Long.MIN_VALUE`, the `OptBoolean.DEFAULT`s), so `@HegelTest(seed = Long.MIN_VALUE)` still cannot express the seed `2^63`; `Settings.seed(Long.MIN_VALUE)` can.
- `Settings.set(key, value)` now applies when it is called, like the typed methods: the engine parses the value then and the setting's resolved value is read back at once, so `set` and the typed methods replace each other in call order.
- `@HegelTest(reportMultipleFailures = ...)` is now an `OptBoolean` rather than a `boolean`. Replace `reportMultipleFailures = true` with `reportMultipleFailures = OptBoolean.TRUE`.

`Hegel.engineVersion()` returns the version of the libhegel engine the frontend drives.

The default example-database key of a `@HegelTest` is now the fully-qualified name of the test class running it and the method name (`com.example.CartTest.totalsAddUp`) rather than the bare method name, so same-named tests in different classes, and a test method inherited by several test classes, no longer share stored failures. Failures stored under the old key are not replayed; a `@HegelTest(name = ...)` keeps its explicit key.

New settings, each also an `@HegelTest` attribute:

- `stopOnFirstFailure(boolean)`: turned off, a run spends its whole test-case budget before reporting.
- `showStatistics(boolean)`: print the engine's statistics block at the end of the run.
- `unboundedChoices(boolean)`: lift the engine's per-test-case limit on choices, for very long test cases such as long-running concurrent state machines.
- `testLocation(TestLocation)`: where the test lives, which the engine reports each run's verdict under inside Antithesis. `@HegelTest` locates a test at its method, taking the source file and the first line of the method's body from its class file (line 0 if the class was compiled without line numbers), and `Hegel.test` and `Hegel.run` at their caller, so this is only needed to override that.

`Settings.suppressHealthCheck(...)` now replaces any earlier suppressions instead of adding to them, so a `hegel.toml` profile or `HEGEL_SUPPRESS_HEALTH_CHECK` variable that suppresses health checks applies unless the test says otherwise. Calling it with no checks runs every health check even where the profile suppresses some. `HealthCheck` gains `NONE`, which suppresses nothing, so `@HegelTest(suppressHealthCheck = HealthCheck.NONE)` can do the same; an empty array, the annotation's default, still leaves the profile's suppressions in place.

`Settings.set(key, value)` sets any engine setting from its string form, as `hegel.toml` and the `HEGEL_*` environment variables spell it, such as `set("test_cases", "500")` or `set("suppress_health_check", "too_slow")`. The engine parses the value, so this reaches every setting it has, which suits settings read from a command line or a configuration file. It applies when called, so it and the typed methods replace each other in call order. `Settings.noSeed()` undoes `seed` and a seed the profile gave. `dev.hegel.lowlevel.Libhegel` gains `settingsFromString` for it, which a third-party binding needs to implement.

`Database.defaultLocation()` (`@HegelTest(database = Database.DEFAULT_LOCATION)`) asks for the default database location, `.hegel/examples`, even under a profile that disables the database, such as `ci` or `workload`.

Settings profiles are now reachable from Java:

```java
Settings.registerProfile("nightly", Settings.fromProfile("ci").testCases(10_000));
Settings.setDefaultProfile("nightly");

@HegelTest(profile = "ci")
void property(TestCase tc) { ... }
```

`Settings.fromProfile(name)` resolves the named profile instead of the default one, `Settings.registerProfile` registers a profile process-wide, and `Settings.setDefaultProfile` changes which profile `new Settings()` resolves.

Stored failures are replayed differently:

- `Settings.reproduceFailure` takes any number of blobs (`reproduceFailure(String...)`), and `@HegelTest(reproduceFailure = ...)` is now a `String[]`; a single blob is still written `reproduceFailure = "..."`. Every blob is replayed, and the test fails with every failure they reproduce.
- When none of them fails, the run throws the new `DidNotReproduceException` (a `HegelException`) rather than a plain `HegelException`.
- A replay the engine aborts, such as on a failed health check, raises the same typed `HegelRunException` as any other run, rather than a plain `HegelException`.
- The reproducer printed with a failure names the right place for the blob: `reproduceFailure = "..."` for an `@HegelTest`, and `.reproduceFailure("...")` on the test's `Settings` for `Hegel.test` and `Hegel.run`.

This release also fixes several native memory leaks. Every list a test drew left its engine-side collection allocated, every `Pool` and `ConcurrentPool` stayed allocated after its test case ended, every thread that called into the engine, such as each worker thread of a concurrent stateful run, left its engine error context behind when it exited, and each stateful rule and each `repeat` repetition held engine memory until its test case ended. A thread's context is now freed once the thread has ended, including a thread of yours that draws through `TestCase.clone`. Long runs, and long state machines and repeated test bodies in particular, now hold steady memory. A `TestCase` a stateful rule was given can no longer be used once the rule has ended: drawing through it fails the run with an `IllegalArgumentException`.

An argument the engine rejects while a test case runs, such as `text().codec("nonsense")`, now fails the run at once with an `IllegalArgumentException` carrying the engine's explanation. Before, it was treated as a failure of the property, shrunk and reported as a counterexample. An `IllegalArgumentException` the test itself throws is still a failure of the property.

An errored run now raises an exception typed by the engine's classification of the error rather than by its message. `HegelRunException` (a `HegelException`) is the new base type for a run the engine aborted, with subtypes `HealthCheckFailure` (which now says which check failed through `healthCheck()`), `FlakyTestException` (nondeterminism under `NondeterminismStrictness.ERROR`) and `UnsatisfiableException` (no valid test case was ever generated). Code that caught `HegelException` still catches all of them. `RunReport` gains `errorKind()` and `failedHealthCheck()`, and `healthCheckFailed()` no longer depends on the message's wording.

`Label.of` and `Label.combine` are now computed by the engine, and the labels of the standard generators (`Label.LIST`, `Label.ONE_OF`, `Label.OPTIONAL`, `Label.FILTER` and so on) now use the same names as the other Hegel frontends, so their values change. Labels are only identities, so this changes nothing but the values of those constants. The constants are fixed values and need no engine, so when the engine cannot be loaded, building generators still works and the run fails with a `LibhegelException` saying why.

`Generator` gains `label()`, the label identifying a generator to the engine, as in the other Hegel frontends. A composite generator such as `lists(integers())` or `optional(text())` combines its own kind with its components' labels, so a list of integers and a list of strings are told apart. A generator that does not override `label()` is labelled by the name of its class (`Label.of(getClass().getName())`), so two hand-written generators shrink apart; a lambda, whose class has no stable name, is labelled `Label.GENERATOR`. Each attempt of a filter now draws in a `Label.FILTER_ATTEMPT` span.

Every draw made through the test case, with `draw`, `drawSilent` or `drawAndPrint`, now runs its generator inside a span with the generator's label, and the generators open none of their own: `lists`, `sets`, `maps`, `arrays`, `tuples`, `records`, `oneOf`, `optional`, `permutations`, `recursive`, `map`, `flatMap`, `composite`, the pool draws and a mixed `ipAddresses()` used to open a span of their own around their draws. A generator of your own that draws its components through `tc.drawSilent` or `tc.drawAndPrint` gets a span for each of them with no code of its own, so `TestCase.span` is only for a group of draws that is not a generator in itself. The spans a test case records are part of its failure blob, so a blob printed by an earlier version, or a failure the database saved under one, no longer replays. `Label` gains those constants and `DEFERRED` and `FROM_LARK`, and loses `LIST_ELEMENT`, `SET_ELEMENT`, `MAP_ENTRY` and `ENUM_VARIANT`, which no generator used.

`dev.hegel.lowlevel.Libhegel` gains a method for each newly bound C function: `collectionFree`, `poolFree`, `releaseThreadContext`, `settingsNewForProfile`, `settingsRegisterProfile`, `setDefaultProfile`, `settingsGetVerbosity`, `settingsGetSeed`, `settingsGetDerandomize`, `settingsGetDatabase`, `settingsGetSuppressHealthCheck`, `settingsGetStopOnFirstFailure`, `settingsGetShowStatistics`, `settingsGetUnboundedChoices`, `settingsGetBackend`, `settingsStopOnFirstFailure`, `settingsShowStatistics`, `settingsUnboundedChoices`, `settingsTestLocation`, `runResultErrorKind`, `labelFromName` and `labelCombine`. A third-party binding needs to implement them.

All output a test case prints now goes through the engine, as in the other Hegel frontends, and printing a drawn value is now the generator's job rather than the value's. `TestCase.note` hands the note to the engine, and a top-level draw prints as a declaration, `var x_1 = 11;` rather than `x = 11;`, into the engine's document for the case, which lays out a long list, map, array or record over several lines, one element per line, instead of on one long line. In a stateful test each rule's draws and notes are indented under its `Step N: rule {` line and closed by `}`, and each rule names its draws afresh, so a rule that draws `x` prints `var x_1 = ...;` every time it runs rather than `x_2`, `x_3` and so on, while the repetitions of `repeat` share the test case's names, so a draw named `x` prints `var x_1 = ...;` under `// Repetition #1`, `var x_2 = ...;` under `// Repetition #2` and so on. Each use of a label is numbered in turn, as in every other Hegel frontend: `tc.draw(integers(), "x")` prints `var x_1 = 0;` the first time and `var x_2 = 0;` the second, where before the first use printed bare (`var x = 0;`), and `Failure.draws()` and `Example.with` use these printed names (`Example.of().with("x_1", 5)`); and in a concurrent one the engine stamps each worker's lines with `[worker N +X.XXXms]`, timed from the start of the test case rather than of the machine.

The generator describes each value as it draws it. The new `PrintableGenerator` interface draws and prints in one step, and every built-in generator implements it:

- Lists, sets, maps, arrays, tuples, optionals, records (`records` and `forType`), `oneOf`, `filter`, `flatMap`, `recursive` and `deferred` print as they draw, element by element and component by component, so an element's own printing shows up inside its container. A rejected filter attempt or duplicate element prints nothing.
- The leaf generators, and `map`, `just`, `sampledFrom` and `composite`, print the value they produce as Java: strings and characters as escaped literals, so a drawn string containing a newline stays on its line, records (including `Tuple2` to `Tuple8`) as a call of their constructor, `new Tuple2("a b", "")`, and optionals as `Optional.of("a b")` or `Optional.empty()`, rather than as their `toString()`; collections print as `List.of(a, b)` and maps as `Map.of(k, v)`. Generated records, tuples and optionals print the same way, each component as its own generator prints it. A composite's own draws are not printed, only what it returns.

`TestCase.draw` now needs a printable generator. A hand-written `Generator`, such as `tc -> 1`, draws silently: drawing it with `draw`, or drawing a list, record override or other structure containing it, now fails the run with an `IllegalArgumentException` explaining how to fix it, where before its value was printed through `toString()`. Make it printable, or draw it with `drawSilent`:

```java
Generator<Point> points = tc -> new Point(tc.drawSilent(integers()), tc.drawSilent(integers()));

tc.draw(points.printAsRepr(), "p");                                         // var p_1 = new Point(0, 0);
tc.draw(points.printWith((p, printer) -> printer.text("origin()")), "p");   // var p_2 = origin();
tc.draw(integers().map(Key::of).printAsCall("Key.of"), "k");                // var k_1 = Key.of(3);
```

To print a value as it is built, implement `PrintableGenerator` and draw each part with the new `TestCase.drawAndPrint`, so that it prints itself in place:

```java
PrintableGenerator<Point> points = (tc, p) -> {
    p.beginGroup("Point.of(");
    int x = tc.drawAndPrint(integers(), p);
    p.separator();
    int y = tc.drawAndPrint(integers(), p);
    p.endGroup(")");
    return Point.of(x, y);
};

Point point = tc.draw(points, "point");   // var point_1 = Point.of(3, -1);
```

`PrettyPrinter` is the engine's layout engine: `text`, `repr`, `reflow`, `breakable`, `ifBreak`, `hardBreak`, `beginGroup`/`endGroup` and `group`, `seq`, `separator`, `shiftIndent`, `comment`, `speculate` (print an attempt and commit or abort it), `deferred` (a region filled in after the draw, for a value whose description is only known once it is used) and `shouldPrint`. `PrettyPrinter.noop()` discards everything, and `Document` lays out a standalone document, for trying printing code outside a test.

Other API changes that come with this:

- `Generator.doDraw` is now public API, the silent draw a hand-written generator implements, and `Generator` is a functional interface.
- `Generator.map` returns `MappedGenerator`, and `filter` and `flatMap` return `PrintableGenerator`. The `Generators` factories that returned `Generator`, and `Pool.reusable()`, `Pool.consuming()` and their `ConcurrentPool` counterparts, now return `PrintableGenerator`. Code is source-compatible but must be recompiled.
- The constructors of `OptionalGenerator` and the typed-tuple form of `TupleGenerator` take the name of the type they print.
- A draw that throws now uses up its name, so the next draw with the same label is numbered as if it had succeeded.

With several distinct failures, the `AssertionError` that aggregates them now begins `Property-based test failed with N distinct failures.`, the wording of the header printed above them and of the other Hegel frontends, rather than `Hegel found N distinct failing examples:`. Under `Verbosity.QUIET` that header, and the blank line between failures, are no longer printed.

The `Reporter` and `Failure` APIs change to match:

- `Reporter.draw(label, value, finalReplay)` and `Reporter.note(message, finalReplay)` are replaced by `Reporter.caseOutput(line, finalReplay)`, which receives the case's rendered output one line at a time. Under `Verbosity.VERBOSE` the engine prints a generated case's lines itself, through `Reporter.engineOutput`, once its body has finished rather than as each draw is made; `caseOutput` then receives only an explicit example's lines.
- `Failure.notes()` is replaced by `Failure.output()`, the counterexample's printed report as a list of lines. `Failure.draws()` still gives the drawn values.

`dev.hegel.lowlevel.Libhegel` gains `testCaseBlock`, `note`, `testCasePrinter`, `printerNew`, `printerFree`, `printerText`, `printerBreakable`, `printerHardBreak`, `printerBeginGroup`, `printerEndGroup`, `printerReflow`, `printerBeginSpeculative`, `printerCommitSpeculative`, `printerAbortSpeculative`, `printerResolve`, `printerValue`, `printerIfBreak`, `printerComment`, `printerShiftIndent`, `printerDeferred`, `printerIsLive`, `printerOptionsNew`, `printerOptionsSetMaxWidth`, `printerOptionsFree` and `printerNew(options)`, for the engine's printer. A third-party binding needs to implement them.

A filtered consuming pool draw, `pool.consuming().filter(...)` on a `Pool` or `ConcurrentPool`, now consumes only the value it yields. Before, every value an attempt drew and the filter rejected was consumed too, and lost from the pool. Each attempt still consumes its value, so no attempt draws a value an earlier one rejected, and once the attempts are over the engine puts every rejected value back (`hegel_pool_restore`). Sets and maps now also free their engine-side collection after each draw, as lists already did.

`TestCase` gains the rest of the test-case API the other Hegel frontends have:

- `event(label)` and `eventValue(label, value)` record events and numeric observations for the engine's end-of-run statistics report, printed when `showStatistics` is on.
- `reject()` rejects the test case unconditionally, like `assume(false)`.
- `drawSilent(generator)` draws a value without printing it in the counterexample.
- `clone()` returns a handle with its own independent stream of choices, for drawing from another thread, and `setWorker(worker)` makes the engine attribute a handle's output to worker `worker`.
- `repeat(body)` runs `body` until the engine decides the test case is long enough, so a test that is logically an infinite loop shrinks repetition by repetition.

`Generators.recursive(base, extend)` generates recursively defined data, such as trees or JSON documents, through the engine's recursion support: `base` generates the leaves and `extend` builds a branch from a generator of sub-values. The engine decides where the value branches, steers each value toward a size drawn from across its leaf budget, and lets the shrinker replace a tree with one of its subtrees. Limit the shape with `maxDepth` (default 32) and `maxLeaves` (default 100). `Generators.deferred()` remains for mutually recursive generators.

`dev.hegel.lowlevel.Libhegel` gains `poolRestore`, `newRecursion`, `recursionBranch`, `recursionLeaf`, `recursionRetry`, `recursionFinish`, `recursionFree`, `event`, `eventValue`, `generateIntegerBig`, `settingsGetPhases` and `settingsGetReportMultipleFailures`. A third-party binding needs to implement them.

New generators, matching the other Hegel frontends:

- `Generators.bigIntegers()` generates `BigInteger` values, narrowed with `min` and `max`, which may be of any magnitude. An unset bound reaches `2^127` values beyond the other bound, or beyond zero when that is further, so `bigIntegers()` alone draws from `[-2^127, 2^127)`, as in the other Hegel frontends. `Generators.forType(BigInteger.class)` derives it.
- `lists(...).unique()` and `lists(...).uniqueBy(key)` generate lists whose elements, or their keys, are distinct, comparing arrays by their contents.
- `Generators.permutations(elements)` generates reorderings of a fixed list, shrinking toward the original order.
- `Generators.subsequences(elements)` generates sublists of a fixed list that keep its order, and `Generators.samples(elements)` lists of elements chosen from it, with replacement by default or without it after `.withoutReplacement()`. Both take `.minSize(n)` and `.maxSize(n)`, and shrink toward fewer elements from earlier in the list.
- `Generators.weightedBooleans(p)` generates `true` with probability `p`, which must be between 0 and 1.
- `Generators.arrays(element, length, newArray)` generates arrays of a fixed length, such as `arrays(integers(), 3, Integer[]::new)`.
- `Generators.nulls()` always generates `null`.
- `text().alphabet(chars)` draws only from the given characters, and `text().codec(name)` restricts to the characters `"ascii"`, `"latin-1"` (or `"iso-8859-1"`) or `"utf-8"` can encode. An alphabet cannot be combined with the other character restrictions.
- `fromRegex(pattern).alphabet(characters)` restricts every character of a generated string, padding included, to those `characters` can generate, such as `characters().codec("ascii")`.

`Generators.forType(cls)` and `records(cls)` now reject a record that refers back to itself through its components, directly or through other records and collections, such as `record Node(int value, List<Node> children)`. Deriving a generator for one recursed without bound; it now fails with a `HegelException` naming the record and the cycle, and pointing at `Generators.recursive`, `Generators.deferred()` and `records(Node.class).with(...)`, which remain the ways to build such a generator.

`text()` now leaves character validation to the engine. `text().categories("Cs")` and `text().categories("C")` were rejected when the generator was built because they name surrogates; the engine never generates surrogates, so `categories("C")` now generates the other control, format, private-use and unassigned characters, and a set of categories that leaves no characters fails when drawn from with an `IllegalArgumentException`, as an unknown codec does.

`optional`, `optionalInts`, `optionalLongs` and `optionalDoubles` now draw under the engine's standard `hegel.optional` label, as the other frontends' optional generators do, rather than as a `oneOf`. Values still shrink toward empty, but stored failures involving optional values may no longer replay.

Explicit examples are now supported, so `Phase.EXPLICIT` is no longer reserved. `Settings.examples(Example...)`, or `@HegelTest(examples = {"methodName", ...})` naming methods that return an `Example` or an `Iterable` of them, gives values a test runs with before any are generated:

```java
Hegel.test(tc -> {
    List<Integer> xs = tc.draw(lists(integers()), "xs");
    assertEquals(xs, reverse(reverse(xs)));
}, new Settings().examples(Example.of(List.of()), Example.of().with("xs_1", List.of(1, 1))));
```

A draw takes the value `Example.with` gives for its name, or otherwise the example's next positional value. A failing example is reported before any generated failure; with `reportMultipleFailures` off it ends the run, and with it on it is reported alongside the engine's failures, merged by origin. An example that lacks a value for a draw, has values no draw takes, or fails an assumption (`assume` or `reject`, inside `repeat` or not) is a usage error: explicit test cases must not be rejected. Inside an example a clone draws from the same example, `setWorker` does nothing and `repeat` runs its body once; targets and events are ignored, and a silent draw, which the example has no value for, is a usage error. Under `Verbosity.QUIET` a failing example's `Failure.output()` is empty, as a generated failure's is. When an explicit example fails and the engine's run then errors (a health check, say), the run is `FAILED` and `RunReport.error()` and `errorKind()` also describe the error.

`Generators.fromLark(grammar)` generates strings matching a grammar written in the syntax of the [Lark](https://lark-parser.readthedocs.io/en/stable/grammar.html) parsing library, as the other Hegel frontends' grammar generators do:

```java
String expression = tc.draw(fromLark("""
        ?start: sum
        ?sum: product | sum "+" product
        ?product: atom | product "*" atom
        ?atom: NUMBER | "(" sum ")"
        %import common.NUMBER
        %import common.WS
        %ignore WS
        """).maxSize(200));
```

`LarkGenerator` configures it: `start(rule)` picks the start rule, `explicit(name, generator)` draws a terminal's values from a generator of yours (required for a terminal the grammar `%declare`s), `alphabet(characters)` constrains the characters terminals draw from their patterns, `maxSize` and `maxDepth` bound the strings, and `importPath(dir)` sets the directory `%import`ed grammars are read from. The engine splices explicit terminals' values in, keeps the whole string under `maxSize`, and rejects the test case when the values cannot be made to fit.

Text and binary generators with no `maxSize` now leave the maximum length to the engine, which applies the same default as before (100, or `minSize + 100` for a larger minimum), and `filter` takes its number of attempts from the engine, so both stay in step with the other Hegel frontends. `Abi` gains `MAX_SIZE_DEFAULT`, `FILTER_ATTEMPTS` and `E_NOT_FOUND`.

`dev.hegel.lowlevel.Libhegel` gains `grammarBuilderNew`, `grammarBuilderFile`, `grammarBuilderProvide`, `grammarBuilderFree`, `grammarNew`, `grammarFree`, `grammarDrawNew`, `grammarDrawNext`, `grammarDrawProvide`, `grammarDrawResult` and `grammarDrawFree`. A third-party binding needs to implement them.

A draw label containing a newline now fails the run with an `IllegalArgumentException`. Errors the engine reports while printing a test case's output, or for `TestCase.note`, are now raised instead of ignored, except that an error abandoning the output of a draw that failed is attached to the test's own exception as a suppressed exception rather than replacing it.

An explicit example is no longer introduced with a `Running explicit Example(...)` line through `Reporter.caseOutput`: its drawn values and notes are reported like a generated case's.

This release also replaces the `excludeMin(boolean)` and `excludeMax(boolean)` methods of `DoubleGenerator` and `FloatGenerator` with `minValueExclusive(v)` and `maxValueExclusive(v)`, which take the bound directly, as the other Hegel frontends do:

```java
// before
doubles().min(0).max(1).excludeMin(true).excludeMax(true)

// after
doubles().minValueExclusive(0).maxValueExclusive(1)
```

`min` and `minValueExclusive` set the same bound, so whichever is called last wins (likewise `max` and `maxValueExclusive`). An exclusive bound can no longer be set without a bound value, so that `IllegalArgumentException` no longer exists; the remaining validation (an exclusive `+Infinity` minimum, an exclusive `-Infinity` maximum, or exclusive bounds on a single-point range) is unchanged, and its messages now name the new methods. The public six-argument constructors of `DoubleGenerator` and `FloatGenerator` are replaced by no-argument ones; `Generators.doubles()` and `Generators.floats()` are the usual way to get one.

Every value Hegel has a Java form for now prints as that expression, and only a value it has none for prints through its `toString()`. A `java.util.List`, or any other collection that is not a set, prints as `List.of(1, 2)`, a `java.util.Set` as `Set.of(1, 2)`, a `Map` as `Map.of("a", 1, "b", 2)`, an array as `new int[] {1, 2}`, named for its component type (`new String[] {"a"}`, `new int[][] {new int[] {1}}`), and a `UUID` as `UUID.fromString("f47ac10b-58cc-4372-a567-0e02b2c3d479")`. A `Long` prints as `42L`, a `Float` as `1.5f`, a non-finite float or double as `Float.NaN`, `Double.POSITIVE_INFINITY` and so on, a `Short` or `Byte` as `(short) 1` or `(byte) 1` (bare inside a `short[]` or `byte[]`), a `BigInteger` as `new BigInteger("…")` and an enum constant as `Suit.HEARTS`. Before, lists, sets and arrays all printed as `[1, 2]`, maps as `{"a": 1, "b": 2}`, UUIDs bare and every number as its `toString()`. (`List.of` and `Set.of` reject a null element and `Map.of` has no form for more than ten entries, so such a printed value does not compile as written.) This applies to the values `lists()`, `sets()`, `maps()`, `arrays()`, the variadic `tuples(...)` and `uuids()` draw and to such values inside any other printed value; records (`new Point(1, 2)`) and optionals (`Optional.of(1)`) print as they did. A long list, set or array still breaks one element per line, and a long map one entry per line.

`TestCase.repeat` now has the engine decide how many repetitions run and which one failed, through libhegel's new `hegel_repeat_t` functions, rather than drawing those choices itself; `dev.hegel.lowlevel.Libhegel` gains `newRepeat`, `repeatMore`, `repeatFailed` and `repeatFree` for them, which a third-party binding needs to implement. A reproduce blob printed by an earlier version no longer replays, as the spans note above says.

**Stateful testing.** `Stateful.run` now finds `@Rule` and `@Invariant` methods declared in a machine's superclasses, not only in its own class, so a machine can extend a base machine. A method that takes a `TestCase` hides a method of the same name declared further up the hierarchy, so an override is a rule only if it repeats the annotation; rules and invariants are still ordered by name. A failing test's report now names the rule or invariant the failure escaped from (`Rule pop failed:`, `Invariant sizesAgree failed:`) right before the failure itself, and an invariant's draws and notes are indented like a rule's, as in the other Hegel frontends.

`Hegel.main(args, body, settings)` runs with the values `settings` resolved when it was created, so `--profile` now changes only what `Hegel.main(args, body)` runs with; every other option still overrides `settings`. A `--failure-blob` replay that the engine aborts, such as on a failed health check, now reports the engine's error as any other run does, without the `the failure blob replay ended in an error:` prefix.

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
