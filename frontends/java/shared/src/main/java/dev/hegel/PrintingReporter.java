package dev.hegel;

import java.io.PrintStream;

/**
 * The default {@link Reporter}: prints the classic report to a stream, exactly as the runner did
 * before reporters existed.
 */
final class PrintingReporter implements Reporter {
    private final PrintStream out;
    private final boolean standalone;
    private boolean printBlob;
    private boolean annotated;
    private boolean quiet;
    private boolean multiple;

    PrintingReporter(PrintStream out) {
        this(out, false);
    }

    /**
     * A reporter for a program run by {@link Hegel#main}. It prints each failure's stack trace,
     * since no test framework rethrows the exception, and gives {@code --failure-blob} as the way
     * to replay a failure.
     */
    static PrintingReporter forMain(PrintStream out) {
        return new PrintingReporter(out, true);
    }

    private PrintingReporter(PrintStream out, boolean standalone) {
        this.out = out;
        this.standalone = standalone;
    }

    @Override
    public void runStarted(Settings settings) {
        printBlob = settings.printBlob;
        annotated = settings.annotated;
        quiet = settings.verbosity == Verbosity.QUIET;
    }

    @Override
    public void engineOutput(String line) {
        out.println(line);
    }

    @Override
    public void caseStarted(boolean finalReplay) {
        if (finalReplay && multiple && !quiet) {
            out.println();
        }
    }

    @Override
    public void caseOutput(String line, boolean finalReplay) {
        if (!quiet) {
            out.println(line);
        }
    }

    @Override
    public void failuresFound(int count) {
        multiple = count > 1;
        if (multiple && !quiet) {
            out.println("Property-based test failed with " + count + " distinct failures.");
        }
    }

    @Override
    public void runFinished(RunReport report) {
        if (report.status() == RunStatus.FAILED && !quiet) {
            report.error().ifPresent(out::println);
        }
    }

    @Override
    public void failure(Failure failure) {
        if (!quiet) {
            failure.caveat().ifPresent(caveat -> out.println("note: " + caveat));
            if (standalone) {
                String diagnostic = failure.diagnostic();
                if (diagnostic != null) {
                    out.println(diagnostic);
                } else {
                    failure.exception().printStackTrace(out);
                }
            }
        }
        if (printBlob) {
            failure.reproduceBlob().ifPresent(blob -> {
                out.println();
                if (standalone) {
                    out.println("rerun with: --failure-blob " + blob);
                } else if (annotated) {
                    out.println("To reproduce this failure, add this to the test's @HegelTest annotation:");
                    out.println("    reproduceFailure = \"" + blob + "\"");
                } else {
                    out.println("To reproduce this failure, call this on the test's Settings:");
                    out.println("    .reproduceFailure(\"" + blob + "\")");
                }
            });
        }
    }
}
