package dev.hegel;

import static dev.hegel.Generators.just;

import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;

/**
 * The child-process side of {@link AntithesisTest}. The engine reads {@code ANTITHESIS_OUTPUT_DIR}
 * and {@code ANTITHESIS_FAULT_CONTROL} from its own process, so what they do can only be observed
 * from a JVM launched with them. The second argument is the directory holding the fault-control
 * script, which appends each flag it is run with to {@code log} there. Prints one line per outcome:
 *
 * <ul>
 *   <li>{@code setup}: {@code returned} once {@link Antithesis#setupComplete()} returns;
 *   <li>{@code draw}: {@code inside=<log> drawn=<value> after=<log>}, the log as {@code f} saw it,
 *       what it drew, and the log once {@link Antithesis#withFaultsPaused} returned;
 *   <li>{@code throw}: {@code ran=<whether f ran> thrown=<exception> suppressed=<exceptions>
 *       log=<log>}, for an {@code f} that throws;
 *   <li>{@code return}: the same for an {@code f} that returns.
 * </ul>
 */
public final class AntithesisFixture {
    private AntithesisFixture() {}

    /**
     * Entry point.
     *
     * @param args the mode ({@code setup}, {@code draw}, {@code throw} or {@code return}) and the
     *     fault-control script's directory
     */
    public static void main(String[] args) {
        Path log = Path.of(args[1], "log");
        Settings settings = new Settings().testCases(1).database(Database.disabled());
        switch (args[0]) {
            case "setup":
                Antithesis.setupComplete();
                System.out.println("returned");
                break;
            case "draw":
                Hegel.test(
                        tc -> {
                            String[] inside = new String[1];
                            int drawn = Antithesis.withFaultsPaused(tc, t -> {
                                inside[0] = read(log);
                                return t.draw(just(7));
                            });
                            System.out.println("inside=" + inside[0] + " drawn=" + drawn + " after=" + read(log));
                        },
                        settings);
                break;
            default:
                boolean throwing = args[0].equals("throw");
                boolean[] ran = new boolean[1];
                try {
                    Hegel.test(
                            tc -> Antithesis.withFaultsPaused(tc, t -> {
                                ran[0] = true;
                                if (throwing) {
                                    throw new IllegalStateException("boom");
                                }
                                return null;
                            }),
                            settings,
                            Reporter.silent());
                    System.out.println("ran=" + ran[0] + " thrown=none log=" + read(log));
                } catch (RuntimeException e) {
                    StringBuilder suppressed = new StringBuilder();
                    for (Throwable s : e.getSuppressed()) {
                        suppressed
                                .append(s.getClass().getSimpleName())
                                .append(':')
                                .append(s.getMessage());
                    }
                    System.out.println(
                            "ran=" + ran[0] + " thrown=" + e.getClass().getSimpleName() + ":" + e.getMessage()
                                    + " suppressed=" + suppressed + " log=" + read(log));
                }
                break;
        }
    }

    private static String read(Path log) {
        try {
            return Files.exists(log) ? String.join(",", Files.readAllLines(log)) : "";
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    }
}
