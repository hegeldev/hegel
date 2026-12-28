namespace Hegel.Tests.Support;

/// <summary>
/// A stand-in for Antithesis's fault-control program, named by <c>ANTITHESIS_FAULT_CONTROL</c> for
/// as long as it is not disposed: a script that appends its argument to <see cref="Log"/>, then
/// exits with status 3 when that argument is the rejected flag, and with 0 otherwise. The engine
/// runs the program only on Unix.
/// </summary>
internal sealed class FaultControl : IDisposable
{
    private const string Script = "#!/bin/sh\necho \"$1\" >> \"$(dirname \"$0\")/log\"\n[ \"$1\" = \"$(cat \"$(dirname \"$0\")/rejected\")\" ] && exit 3\nexit 0\n";

    private readonly string _dir;
    private readonly IDisposable _env;

    private FaultControl(string rejected)
    {
        _dir = Directory.CreateTempSubdirectory("hegel-fault-control-").FullName;
        Program = Path.Combine(_dir, "fault-control");
        File.WriteAllText(Program, Script);
        File.WriteAllText(Path.Combine(_dir, "rejected"), rejected);
        File.WriteAllText(Path.Combine(_dir, "log"), "");
        if (!OperatingSystem.IsWindows())
        {
            File.SetUnixFileMode(Program, UnixFileMode.UserRead | UnixFileMode.UserWrite | UnixFileMode.UserExecute);
        }
        _env = NativeEnv.Set("ANTITHESIS_FAULT_CONTROL", Program);
    }

    internal static bool Supported => !OperatingSystem.IsWindows();

    internal static FaultControl Rejecting(string flag) => new(flag);

    internal string Program { get; }

    internal string Log => File.ReadAllText(Path.Combine(_dir, "log"));

    public void Dispose()
    {
        _env.Dispose();
        Directory.Delete(_dir, true);
    }
}
