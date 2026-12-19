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

    [Fact]
    public void AnExplicitTestCaseCannotPauseFaults()
    {
        var ran = false;
        var e = Assert.Throws<InvalidExampleException>(() => Property.Run(tc =>
            Antithesis.WithFaultsPaused(tc, _ => ran = true), Engines.Quiet with { Examples = [Example.Of()], Phases = Phase.Explicit }, Reporter.Silent));
        Assert.Equal("PauseFaults is not supported in explicit test cases", e.Message);
        Assert.False(ran);
    }
}
