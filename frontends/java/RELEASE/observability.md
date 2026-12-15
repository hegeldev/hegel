RELEASE_TYPE: minor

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
