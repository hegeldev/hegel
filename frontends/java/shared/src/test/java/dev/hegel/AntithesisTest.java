package dev.hegel;

import static dev.hegel.Generators.integers;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.hegel.lowlevel.Abi;
import java.util.List;
import org.junit.jupiter.api.Test;

class AntithesisTest {
    private static TestCase fakeTestCase(FakeLibhegel fake) {
        return new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), false);
    }

    @Test
    void setupCompleteReturnsOutsideAntithesis() {
        Antithesis.setupComplete();
    }

    @Test
    void withFaultsPausedRunsBetweenAPauseAndAnUnpause() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = fakeTestCase(fake);
        TestCase[] seen = new TestCase[1];
        String result = Antithesis.withFaultsPaused(tc, t -> {
            seen[0] = t;
            fake.faultEvents.add("f");
            return "done";
        });
        assertEquals("done", result);
        assertSame(tc, seen[0]);
        assertEquals(List.of("pause", "f", "unpause"), fake.faultEvents);
    }

    @Test
    void withFaultsPausedUnpausesWhenItsCallbackThrows() {
        FakeLibhegel fake = new FakeLibhegel();
        IllegalStateException boom = new IllegalStateException("boom");
        IllegalStateException thrown = assertThrows(
                IllegalStateException.class,
                () -> Antithesis.withFaultsPaused(fakeTestCase(fake), t -> {
                    throw boom;
                }));
        assertSame(boom, thrown);
        assertEquals(0, thrown.getSuppressed().length);
        assertEquals(List.of("pause", "unpause"), fake.faultEvents);
    }

    @Test
    void withFaultsPausedUnpausesAfterTheCaseIsAborted() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = fakeTestCase(fake);
        fake.generateIntegerRc = Abi.E_STOP_TEST;
        assertThrows(StopTest.class, () -> Antithesis.withFaultsPaused(tc, t -> t.draw(integers())));
        assertEquals(List.of("pause", "unpause"), fake.faultEvents);
    }

    @Test
    void aFailingPauseIsAUsageErrorAndSkipsTheCallback() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.pauseFaultsRc = Abi.E_INVALID_ARG;
        boolean[] ran = new boolean[1];
        InvalidArgument e = assertThrows(
                InvalidArgument.class,
                () -> Antithesis.withFaultsPaused(fakeTestCase(fake), t -> {
                    ran[0] = true;
                    return null;
                }));
        assertEquals(fake.lastError, e.getMessage());
        assertFalse(ran[0]);
        assertEquals(List.of(), fake.faultEvents);
    }

    @Test
    void aFailingUnpauseIsAUsageErrorAfterTheCallbackReturns() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.unpauseFaultsRc = Abi.E_INVALID_ARG;
        boolean[] ran = new boolean[1];
        assertThrows(
                InvalidArgument.class,
                () -> Antithesis.withFaultsPaused(fakeTestCase(fake), t -> {
                    ran[0] = true;
                    return null;
                }));
        assertTrue(ran[0]);
        assertEquals(List.of("pause"), fake.faultEvents);
    }

    @Test
    void anExceptionInTheCallbackWinsOverAFailingUnpause() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.unpauseFaultsRc = Abi.E_INVALID_ARG;
        AssertionError thrown = assertThrows(
                AssertionError.class,
                () -> Antithesis.withFaultsPaused(fakeTestCase(fake), t -> {
                    throw new AssertionError("boom");
                }));
        assertEquals("boom", thrown.getMessage());
        assertEquals(1, thrown.getSuppressed().length);
        assertInstanceOf(InvalidArgument.class, thrown.getSuppressed()[0]);
    }

    @Test
    void anExplicitTestCaseCannotPauseFaults() {
        boolean[] ran = new boolean[1];
        IllegalArgumentException e = assertThrows(
                IllegalArgumentException.class,
                () -> Hegel.run(
                        tc -> Antithesis.withFaultsPaused(tc, t -> ran[0] = true),
                        new Settings().database(Database.disabled()).examples(Example.of()),
                        Reporter.silent()));
        assertEquals("pauseFaults is not supported in explicit test cases", e.getMessage());
        assertFalse(ran[0]);
    }
}
