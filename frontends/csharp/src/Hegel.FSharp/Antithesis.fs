namespace Hegel.FSharp

/// Running under <see href="https://antithesis.com/">Antithesis</see>. A driver starts the system
/// under test, calls <see cref="setupComplete"/>, then runs a single test case that does its
/// per-timeline setup with faults paused, so the setup itself is not interrupted, and runs its
/// state machines:
/// <code>
/// [&lt;EntryPoint&gt;]
/// let main _ =
///     // Start the system under test: this runs once, before Antithesis takes its snapshot.
///     Antithesis.setupComplete ()
///     // Everything from here runs afresh in every timeline.
///     Hegel.test (
///         Settings(TestCases = 1L),
///         fun tc ->
///             let db =
///                 Antithesis.withFaultsPaused tc (fun tc ->
///                     let db = Db.connect "db:5432"
///                     for key in 1 .. tc.Draw(Gen.int.Min(0).Max(10)) do
///                         db.Insert(key, tc.Draw Gen.string)
///                     db)
///             // Run the state machines against db.
///             ()
///     )
///     |> ignore
///     0
/// </code>
[<RequireQualifiedAccess>]
module Antithesis =
    /// Tell Antithesis that setup is over, then wait for the fuzzing campaign to start.
    ///
    /// On tenants running Antithesis 69 or later this returns once the first Antithesis rollout
    /// starts, which marks the start of the fuzzing campaign. A later call, or one from a process
    /// started after the first rollout, returns at once. On older tenants, or under
    /// <c>snouty validate</c>, it reports setup complete and returns at once. Outside Antithesis it
    /// does nothing.
    ///
    /// A failure to report setup complete, or to watch for the first rollout, is logged to standard
    /// error, and the call returns without waiting.
    let setupComplete () : unit = global.Hegel.Antithesis.SetupComplete()

    /// Run <paramref name="f"/> with fault injection paused, as for per-timeline setup or a check
    /// that must observe the system under test without a fault landing in the middle of it, and
    /// return its result. <paramref name="f"/> gets <paramref name="tc"/> to draw from. Faults resume
    /// when <paramref name="f"/> returns or throws, so <paramref name="f"/> must finish its work
    /// before returning: a task or async it returns is not awaited under the pause. Outside
    /// Antithesis it just runs <paramref name="f"/>, but an explicit test case cannot pause faults.
    ///
    /// Pausing stops new faults and heals ongoing ones, but the system under test may still take a
    /// while to recover: nodes may be restarting and connections retrying. Write
    /// <paramref name="f"/> to wait for the system to be ready, for example by retrying its first
    /// request, rather than assuming it already is.
    /// <code>
    /// let db =
    ///     Antithesis.withFaultsPaused tc (fun tc ->
    ///         // The database may still be recovering from a healed fault.
    ///         let rec connect () =
    ///             match Db.tryConnect "db:5432" with
    ///             | Some db -> db
    ///             | None ->
    ///                 Thread.Sleep 100
    ///                 connect ()
    ///         let db = connect ()
    ///         for key in 1 .. tc.Draw(Gen.int.Min(0).Max(10)) do
    ///             db.Insert(key, tc.Draw Gen.string)
    ///         db)
    /// // Run the state machines against db.
    /// </code>
    /// Throws <see cref="HegelUsageException"/> when Antithesis's fault-control program fails to pause
    /// or resume faults. When pausing fails, <paramref name="f"/> does not run; when
    /// <paramref name="f"/> throws, its exception wins.
    /// Throws <see cref="InvalidExampleException"/> when <paramref name="tc"/> is an explicit test case.
    let withFaultsPaused (tc: TestCase) (f: TestCase -> 'T) : 'T =
        global.Hegel.Antithesis.WithFaultsPaused(tc, UserFunction.toFunc f)
