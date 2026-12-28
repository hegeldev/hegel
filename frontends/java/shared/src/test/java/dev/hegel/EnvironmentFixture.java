package dev.hegel;

import static dev.hegel.Generators.integers;
import static dev.hegel.Generators.just;

import java.util.Arrays;

/**
 * The child-process side of {@link EnvironmentTest}. The engine reads the {@code HEGEL_*} and
 * {@code ANTITHESIS_*} variables and {@code hegel.toml} from its own process, so what they produce
 * can only be observed from a JVM launched with them. Prints one line per outcome:
 *
 * <ul>
 *   <li>{@code count}: {@code valid=N}, the number of cases a passing property ran under settings
 *       that leave the budget to the engine;
 *   <li>{@code count-explicit}: the same with an explicit {@code testCases(4)};
 *   <li>{@code strictness}: {@code strictness=<value>}, the nondeterminism strictness the engine
 *       resolved for settings that leave it unset;
 *   <li>{@code observe}: {@code observability=<value> phases=<mask>}, the observability settings the
 *       engine resolved for settings that leave them unset, after a run of two cases;
 *   <li>{@code observe-explicit}: the same for settings that turn observability off;
 *   <li>{@code fail}: the printing reporter's output for a property that always fails, followed by
 *       {@code done};
 *   <li>{@code no-engine}: {@code labels=<hex>} once {@link Label} and a generator are in use, then
 *       {@code run=<exception>} for a run, which the caller arranges to have no engine to load;
 *   <li>{@code antithesis}: calls {@link Antithesis#setupComplete()}, then prints {@code drawn=7}
 *       for a draw inside {@link Antithesis#withFaultsPaused}, or {@code run=<exception>};
 *   <li>{@code antithesis-throws}: {@code run=<exception> suppressed=<exceptions>} for a run whose
 *       callback to {@link Antithesis#withFaultsPaused} throws;
 *   <li>{@code error=<message>} when constructing the settings failed on a malformed variable.
 * </ul>
 */
public final class EnvironmentFixture {
    private EnvironmentFixture() {}

    /**
     * Entry point.
     *
     * @param args the mode: {@code count}, {@code count-explicit}, {@code strictness}, {@code observe},
     *     {@code observe-explicit}, {@code no-engine}, {@code antithesis}, {@code antithesis-throws} or
     *     {@code fail}
     */
    public static void main(String[] args) {
        try {
            switch (args[0]) {
                case "count":
                    System.out.println("valid=" + count(new Settings()));
                    break;
                case "count-explicit":
                    System.out.println("valid=" + count(new Settings().testCases(4)));
                    break;
                case "strictness":
                    Settings[] effective = new Settings[1];
                    Hegel.run(tc -> {}, new Settings().testCases(1), new Reporter() {
                        @Override
                        public void runStarted(Settings settings) {
                            effective[0] = settings;
                        }
                    });
                    System.out.println("strictness=" + effective[0].nondeterminismStrictness);
                    break;
                case "observe":
                    System.out.println(observe(new Settings().testCases(2)));
                    break;
                case "observe-explicit":
                    System.out.println(observe(new Settings().testCases(2).observability(false)));
                    break;
                case "no-engine":
                    Generator<?> generator = Generators.lists(integers()).unique();
                    System.out.println("labels=" + Long.toHexString(Label.LIST) + " generator=" + (generator != null));
                    try {
                        Hegel.test(tc -> tc.draw(generator));
                    } catch (RuntimeException e) {
                        System.out.println("run=" + e.getClass().getName() + ": " + e.getMessage());
                    }
                    break;
                case "antithesis":
                    Antithesis.setupComplete();
                    try {
                        Hegel.test(
                                tc -> System.out.println(
                                        "drawn=" + Antithesis.withFaultsPaused(tc, t -> t.draw(just(7)))),
                                new Settings().testCases(1),
                                Reporter.silent());
                    } catch (RuntimeException e) {
                        System.out.println("run=" + e.getClass().getSimpleName() + ": " + e.getMessage());
                    }
                    break;
                case "antithesis-throws":
                    try {
                        Hegel.test(
                                tc -> Antithesis.withFaultsPaused(tc, t -> {
                                    throw new IllegalStateException("boom");
                                }),
                                new Settings().testCases(1).database(Database.disabled()),
                                Reporter.silent());
                    } catch (RuntimeException e) {
                        System.out.println("run=" + e.getClass().getSimpleName() + ": " + e.getMessage()
                                + " suppressed=" + Arrays.toString(e.getSuppressed()));
                    }
                    break;
                default:
                    Hegel.run(
                            tc -> {
                                tc.draw(integers(), "x");
                                throw new AssertionError("always");
                            },
                            new Settings().testCases(5),
                            Reporter.printing(System.out));
                    System.out.println("done");
                    break;
            }
        } catch (IllegalArgumentException e) {
            System.out.println("error=" + e.getMessage());
        }
    }

    private static String observe(Settings settings) {
        Settings[] effective = new Settings[1];
        Hegel.run(tc -> tc.draw(integers()), settings, new Reporter() {
            @Override
            public void runStarted(Settings started) {
                effective[0] = started;
            }
        });
        return "observability=" + effective[0].observability + " phases=" + effective[0].observabilityPhasesMask;
    }

    private static long count(Settings settings) {
        return Hegel.run(tc -> tc.draw(integers()), settings, Reporter.silent())
                .statistics()
                .valid();
    }
}
