package dev.hegel;

import static dev.hegel.Generators.integers;
import static dev.hegel.Generators.lists;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Test;
import org.junit.platform.testkit.engine.EngineTestKit;
import org.junit.platform.testkit.engine.Events;

class HegelTestAnnotationTest {

    @HegelTest
    void additionCommutes(TestCase tc) {
        int x = tc.draw(integers());
        int y = tc.draw(integers());
        assertEquals(x + y, y + x);
    }

    @HegelTest(seed = 99)
    void reverseTwiceIsIdentity(TestCase tc) {
        List<Integer> xs = tc.draw(lists(integers().min(0).max(100)));
        List<Integer> twice = reverse(reverse(xs));
        assertEquals(xs, twice);
    }

    private static List<Integer> reverse(List<Integer> xs) {
        List<Integer> out = new ArrayList<>(xs);
        java.util.Collections.reverse(out);
        return out;
    }

    // A nested class with a deliberately failing property, executed via the JUnit test kit so the
    // failure is observed rather than failing this suite.
    static class FailingProperties {
        @HegelTest(seed = 1)
        void alwaysSmall(TestCase tc) {
            int x = tc.draw(integers().min(0).max(1000));
            assertTrue(x < 5, "too big");
        }
    }

    @Test
    void failingHegelTestIsReportedAsFailure() {
        Events tests = EngineTestKit.engine("junit-jupiter")
                .selectors(org.junit.platform.engine.discovery.DiscoverySelectors.selectClass(FailingProperties.class))
                .execute()
                .testEvents();
        tests.assertStatistics(stats -> stats.started(1).failed(1));
    }

    static class ExampleProperties {
        static Example oneExample() {
            return Example.of(12345);
        }

        List<Example> moreExamples() {
            return List.of(Example.of(7), Example.of(8));
        }

        String notAnExample() {
            return "no";
        }

        @HegelTest(examples = {"oneExample", "moreExamples"})
        void failsOnlyOnTheExample(TestCase tc) {
            int x = tc.draw(integers().min(0).max(10));
            assertTrue(x != 12345, "the example");
        }
    }

    @Test
    void anExampleMethodSuppliesExplicitExamples() {
        Events tests = EngineTestKit.engine("junit-jupiter")
                .selectors(org.junit.platform.engine.discovery.DiscoverySelectors.selectMethod(
                        ExampleProperties.class, "failsOnlyOnTheExample", TestCase.class.getName()))
                .execute()
                .testEvents();
        tests.assertStatistics(stats -> stats.started(1).failed(1));
    }

    @Test
    void exampleMethodsAreInvokedOnTheTestInstance() throws Exception {
        Method test = ExampleProperties.class.getDeclaredMethod("failsOnlyOnTheExample", TestCase.class);
        Example[] examples = HegelTestExtension.examplesFrom(
                test.getAnnotation(HegelTest.class), ExampleProperties.class, new ExampleProperties());
        assertEquals("[Example(12345), Example(7), Example(8)]", java.util.Arrays.toString(examples));
    }

    static class BadExampleMethods {
        @HegelTest(examples = "missing")
        void namesAMissingMethod(TestCase tc) {}

        @HegelTest(examples = "notAnExample")
        void namesAWrongMethod(TestCase tc) {}

        static List<Object> mixed() {
            return List.of(Example.of(1), "not an example");
        }

        @HegelTest(examples = "mixed")
        void namesAMixedMethod(TestCase tc) {}
    }

    @Test
    void badExampleMethodsAreUsageErrors() throws Exception {
        Method missing = BadExampleMethods.class.getDeclaredMethod("namesAMissingMethod", TestCase.class);
        assertThrows(
                IllegalArgumentException.class,
                () -> HegelTestExtension.examplesFrom(
                        missing.getAnnotation(HegelTest.class), ExampleProperties.class, new ExampleProperties()));
        Method wrong = BadExampleMethods.class.getDeclaredMethod("namesAWrongMethod", TestCase.class);
        assertThrows(
                IllegalArgumentException.class,
                () -> HegelTestExtension.examplesFrom(
                        wrong.getAnnotation(HegelTest.class), ExampleProperties.class, new ExampleProperties()));
        Method mixed = BadExampleMethods.class.getDeclaredMethod("namesAMixedMethod", TestCase.class);
        IllegalArgumentException e = assertThrows(
                IllegalArgumentException.class,
                () -> HegelTestExtension.examplesFrom(
                        mixed.getAnnotation(HegelTest.class), BadExampleMethods.class, new BadExampleMethods()));
        assertTrue(e.getMessage().contains("not an example"), e.getMessage());
    }

    static class NamedProperties {
        @HegelTest
        void byMethodName(TestCase tc) {}

        @HegelTest
        @DisplayName("custom display name")
        void byDisplayName(TestCase tc) {}
    }

    @Test
    void hegelTestRunIsNamedAfterTheTest() {
        List<String> names = EngineTestKit.engine("junit-jupiter")
                .selectors(org.junit.platform.engine.discovery.DiscoverySelectors.selectClass(NamedProperties.class))
                .execute()
                .testEvents()
                .started()
                .map(e -> e.getTestDescriptor().getDisplayName())
                .sorted()
                .toList();
        assertEquals(List.of("byMethodName(TestCase)", "custom display name"), names);
    }

    static class ObservedProperties {
        @HegelTest(
                observability = "records",
                observabilityPhases = {Phase.SHRINK})
        void observed(TestCase tc) {}

        @HegelTest(
                observability = "default",
                observabilityPhases = {})
        void defaultDirectoryNoPhases(TestCase tc) {}

        @HegelTest(
                observability = "disabled",
                observabilityPhases = {Phase.TARGET, Phase.GENERATE, Phase.TARGET})
        void off(TestCase tc) {}

        @HegelTest
        void unset(TestCase tc) {}
    }

    private static Settings observedSettings(String name) throws NoSuchMethodException {
        Method method = ObservedProperties.class.getDeclaredMethod(name, TestCase.class);
        return HegelTestExtension.settingsFrom(method.getAnnotation(HegelTest.class), method, ObservedProperties.class);
    }

    @Test
    void theObservabilityAttributesSetTheSettings() throws NoSuchMethodException {
        int defaults = Phase.GENERATE.bit | Phase.TARGET.bit;
        Settings observed = observedSettings("observed");
        assertEquals("records", observed.observability);
        assertEquals(Phase.SHRINK.bit, observed.observabilityPhasesMask);

        Settings defaultDirectory = observedSettings("defaultDirectoryNoPhases");
        assertEquals("", defaultDirectory.observability);
        assertEquals(0, defaultDirectory.observabilityPhasesMask);

        Settings off = observedSettings("off");
        assertEquals(null, off.observability);
        assertEquals(defaults, off.observabilityPhasesMask);

        Settings unset = observedSettings("unset");
        Settings resolved = new Settings();
        assertEquals(resolved.observability, unset.observability);
        assertEquals(resolved.observabilityPhasesMask, unset.observabilityPhasesMask);
    }
}
