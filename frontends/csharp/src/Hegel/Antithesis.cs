namespace Hegel;

/// <summary>
/// Running under <see href="https://antithesis.com/">Antithesis</see>. A driver starts the system
/// under test, calls <see cref="SetupComplete"/>, then runs a single test case that does its
/// per-timeline setup with faults paused, so the setup itself is not interrupted, and runs its
/// state machines:
/// <code>
/// public static void Main()
/// {
///     // Start the system under test: this runs once, before Antithesis takes its snapshot.
///     Antithesis.SetupComplete();
///     // Everything from here runs afresh in every timeline.
///     Property.Test(tc =>
///     {
///         var db = Antithesis.WithFaultsPaused(tc, tc =>
///         {
///             var db = Db.Connect("db:5432");
///             var rows = tc.Draw(Generators.Integers().Min(0).Max(10));
///             for (var key = 0; key &lt; rows; key++)
///             {
///                 db.Insert(key, tc.Draw(Generators.Text()));
///             }
///             return db;
///         });
///         // Run the state machines against db.
///     }, new Settings { TestCases = 1 });
/// }
/// </code>
/// </summary>
public static class Antithesis
{
    /// <summary>
    /// Tell Antithesis that setup is over, then wait for the fuzzing campaign to start.
    /// <para>
    /// On tenants running Antithesis 69 or later this returns once the first Antithesis rollout
    /// starts, which marks the start of the fuzzing campaign. A later call, or one from a process
    /// started after the first rollout, returns at once. On older tenants, or under
    /// <c>snouty validate</c>, it reports setup complete and returns at once. Outside Antithesis it
    /// does nothing.
    /// </para>
    /// <para>
    /// A failure to report setup complete, or to watch for the first rollout, is logged to standard
    /// error, and the call returns without waiting.
    /// </para>
    /// </summary>
    public static void SetupComplete() => Engine.Get().AntithesisSetupComplete();

    /// <summary>
    /// Run <paramref name="f"/> with fault injection paused, as for per-timeline setup or a check
    /// that must observe the system under test without a fault landing in the middle of it, and
    /// return its result. <paramref name="f"/> gets <paramref name="tc"/> to draw from. Faults
    /// resume when <paramref name="f"/> returns or throws, so <paramref name="f"/> must finish its
    /// work before returning: a <see cref="System.Threading.Tasks.Task"/> it returns is not awaited
    /// under the pause. Outside Antithesis it just runs <paramref name="f"/>, but an explicit test
    /// case cannot pause faults.
    /// <para>
    /// Pausing stops new faults and heals ongoing ones, but the system under test may still take a
    /// while to recover: nodes may be restarting and connections retrying. Write
    /// <paramref name="f"/> to wait for the system to be ready, for example by retrying its first
    /// request, rather than assuming it already is.
    /// </para>
    /// <code>
    /// var db = Antithesis.WithFaultsPaused(tc, tc =>
    /// {
    ///     // The database may still be recovering from a healed fault.
    ///     Db db;
    ///     while (!Db.TryConnect("db:5432", out db))
    ///     {
    ///         Thread.Sleep(100);
    ///     }
    ///     var rows = tc.Draw(Generators.Integers().Min(0).Max(10));
    ///     for (var key = 0; key &lt; rows; key++)
    ///     {
    ///         db.Insert(key, tc.Draw(Generators.Text()));
    ///     }
    ///     return db;
    /// });
    /// // Run the state machines against db.
    /// </code>
    /// </summary>
    /// <exception cref="HegelUsageException">
    /// Antithesis's fault-control program failed to pause or resume faults. When pausing fails,
    /// <paramref name="f"/> does not run; when <paramref name="f"/> throws, its exception wins.
    /// </exception>
    /// <exception cref="InvalidExampleException"><paramref name="tc"/> is an explicit test case.</exception>
    public static T WithFaultsPaused<T>(TestCase tc, Func<TestCase, T> f)
    {
        ArgumentNullException.ThrowIfNull(tc);
        ArgumentNullException.ThrowIfNull(f);
        tc.PauseFaults();
        T result;
        try
        {
            result = UserCode.Call(f, tc);
        }
        catch
        {
            try
            {
                tc.UnpauseFaults();
            }
            catch (Exception)
            {
            }
            throw;
        }
        tc.UnpauseFaults();
        return result;
    }

    /// <summary>
    /// Run <paramref name="f"/> with fault injection paused, as
    /// <see cref="WithFaultsPaused{T}(TestCase, Func{TestCase, T})"/> does, for a callback that
    /// returns nothing.
    /// </summary>
    /// <exception cref="HegelUsageException">
    /// Antithesis's fault-control program failed to pause or resume faults.
    /// </exception>
    public static void WithFaultsPaused(TestCase tc, Action<TestCase> f)
    {
        ArgumentNullException.ThrowIfNull(f);
        WithFaultsPaused(tc, tc =>
        {
            UserCode.Call(f, tc);
            return true;
        });
    }
}
