using Hegel.Native;
using Hegel.Tests.Support;
using Xunit;

namespace Hegel.Tests;

public class AntithesisTests
{
    private static Settings Once => Engines.Quiet with { TestCases = 1 };

    [Fact]
    public void SetupCompleteReturnsOutsideAntithesis()
    {
        Assert.Null(Environment.GetEnvironmentVariable("ANTITHESIS_OUTPUT_DIR"));
        Antithesis.SetupComplete();
        Antithesis.SetupComplete();
    }

    [Fact]
    public void WithFaultsPausedRunsTheCallbackOutsideAntithesis()
    {
        Property.Test(tc =>
        {
            var drawn = Antithesis.WithFaultsPaused(tc, tc => tc.Draw(Generators.Just(7)));
            Assert.Equal(7, drawn);
        }, Once);
    }

    [Fact]
    public void WithFaultsPausedRunsBetweenAPauseAndAnUnpauseAndCanDraw()
    {
        if (!FaultControl.Supported)
        {
            return;
        }
        using var control = FaultControl.Rejecting("none");
        Property.Test(tc =>
        {
            var drawn = Antithesis.WithFaultsPaused(tc, tc =>
            {
                Assert.Equal("--pause\n", control.Log);
                return tc.Draw(Generators.Just(7));
            });
            Assert.Equal(7, drawn);
            Assert.Equal("--pause\n--unpause\n", control.Log);
        }, Once);
    }

    [Fact]
    public void TheActionFormRunsBetweenAPauseAndAnUnpauseAndCanDraw()
    {
        if (!FaultControl.Supported)
        {
            return;
        }
        using var control = FaultControl.Rejecting("none");
        var drawn = 0;
        Property.Test(tc =>
        {
            Antithesis.WithFaultsPaused(tc, tc =>
            {
                Assert.Equal("--pause\n", control.Log);
                drawn = tc.Draw(Generators.Just(7));
            });
            Assert.Equal("--pause\n--unpause\n", control.Log);
        }, Once);
        Assert.Equal(7, drawn);
    }

    [Fact]
    public void WithFaultsPausedUnpausesWhenTheCallbackThrows()
    {
        if (!FaultControl.Supported)
        {
            return;
        }
        using var control = FaultControl.Rejecting("none");
        var e = Assert.Throws<InvalidOperationException>(() => Property.Test(tc =>
            Antithesis.WithFaultsPaused(tc, _ => throw new InvalidOperationException("boom")), Once));
        Assert.Equal("boom", e.Message);
        var log = control.Log.Split('\n', StringSplitOptions.RemoveEmptyEntries);
        Assert.NotEmpty(log);
        Assert.Equal(Enumerable.Range(0, log.Length).Select(i => i % 2 == 0 ? "--pause" : "--unpause"), log);
    }

    [Fact]
    public void AFailingPauseIsAUsageErrorAndSkipsTheCallback()
    {
        if (!FaultControl.Supported)
        {
            return;
        }
        using var control = FaultControl.Rejecting("--pause");
        var ran = false;
        var e = Assert.Throws<HegelUsageException>(() => Property.Test(tc =>
            Antithesis.WithFaultsPaused(tc, _ => ran = true), Once));
        Assert.Equal($"hegel_pause_faults: ANTITHESIS_FAULT_CONTROL={control.Program} --pause exited with status 3", e.Message);
        Assert.False(ran);
        Assert.Equal("--pause\n", control.Log);
    }

    [Fact]
    public void AFailingUnpauseIsAUsageErrorOnceTheCallbackReturns()
    {
        if (!FaultControl.Supported)
        {
            return;
        }
        using var control = FaultControl.Rejecting("--unpause");
        var ran = false;
        var e = Assert.Throws<HegelUsageException>(() => Property.Test(tc =>
            Antithesis.WithFaultsPaused(tc, _ => ran = true), Once));
        Assert.Equal($"hegel_unpause_faults: ANTITHESIS_FAULT_CONTROL={control.Program} --unpause exited with status 3", e.Message);
        Assert.True(ran);
        Assert.Equal("--pause\n--unpause\n", control.Log);
    }

    [Fact]
    public void TheCallbacksExceptionWinsOverAFailingUnpause()
    {
        if (!FaultControl.Supported)
        {
            return;
        }
        using var control = FaultControl.Rejecting("--unpause");
        var e = Assert.Throws<InvalidOperationException>(() => Property.Test(tc =>
            Antithesis.WithFaultsPaused(tc, _ => throw new InvalidOperationException("boom")), Once));
        Assert.Equal("boom", e.Message);
        Assert.StartsWith("--pause\n--unpause\n", control.Log);
    }

    private sealed class AbortingLib() : DelegatingLibhegel(Engines.Real)
    {
        internal int Pauses;
        internal int Unpauses;

        public override int PauseFaults(nint testCase)
        {
            Pauses++;
            return base.PauseFaults(testCase);
        }

        public override int UnpauseFaults(nint testCase)
        {
            Unpauses++;
            return base.UnpauseFaults(testCase);
        }

        public override int GenerateInteger(nint testCase, long min, long max, out long value)
        {
            value = 0;
            return Abi.EStopTest;
        }
    }

    [Fact]
    public void WithFaultsPausedUnpausesWhenTheCaseIsAborted()
    {
        var lib = new AbortingLib();
        using (Engines.Override(lib))
        {
            Property.Run(tc => Antithesis.WithFaultsPaused(tc, tc => tc.Draw(Generators.Integers())), Once, Reporter.Silent);
        }
        Assert.True(lib.Pauses > 0);
        Assert.Equal(lib.Pauses, lib.Unpauses);
    }
}
