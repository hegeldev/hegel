package dev.hegel;

import static dev.hegel.Generators.integers;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.hegel.lowlevel.Abi;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.condition.DisabledOnOs;
import org.junit.jupiter.api.condition.OS;
import org.junit.jupiter.api.io.TempDir;

class AntithesisTest {
    @TempDir
    Path tmp;

    private static TestCase fakeTestCase(FakeLibhegel fake) {
        return new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), false);
    }

    @Test
    void setupCompleteReturnsOutsideAntithesis() {
        Antithesis.setupComplete();
    }

    @Test
    void withFaultsPausedJustRunsItsCallbackOutsideAntithesis() {
        Hegel.test(
                tc -> {
                    int drawn = Antithesis.withFaultsPaused(tc, t -> t.draw(integers()));
                    tc.note("drew " + drawn);
                },
                new Settings().testCases(5).database(Database.disabled()));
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
    void withFaultsPausedUnpausesAfterTheCaseIsAborted() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = fakeTestCase(fake);
        fake.generateIntegerRc = Abi.E_STOP_TEST;
        assertThrows(StopTest.class, () -> Antithesis.withFaultsPaused(tc, t -> t.draw(integers())));
        assertEquals(List.of("pause", "unpause"), fake.faultEvents);
    }

    private static final String SCRIPT =
            "#!/bin/sh\necho \"$1\" >> \"$(dirname \"$0\")/log\"\n[ \"$1\" = \"$FAULT_CONTROL_REJECT\" ] && exit 3\nexit 0\n";

    private String fixture(String mode, String reject) throws IOException, InterruptedException {
        Path program = tmp.resolve("fault-control");
        Files.writeString(program, SCRIPT);
        Files.setPosixFilePermissions(program, PosixFilePermissions.fromString("rwxr-xr-x"));
        Path output = Files.createDirectories(tmp.resolve("output"));
        List<String> command = new ArrayList<>();
        command.add(Path.of(System.getProperty("java.home"), "bin", "java").toString());
        command.add("--enable-native-access=ALL-UNNAMED");
        command.add("-cp");
        command.add(System.getProperty("java.class.path"));
        command.add(AntithesisFixture.class.getName());
        command.add(mode);
        command.add(tmp.toString());
        ProcessBuilder pb = new ProcessBuilder(command).redirectErrorStream(true);
        pb.environment().keySet().removeIf(k -> k.startsWith("HEGEL_") && !k.equals("HEGEL_LIBHEGEL_PATH"));
        pb.environment()
                .putAll(Map.of(
                        "ANTITHESIS_OUTPUT_DIR", output.toString(),
                        "ANTITHESIS_FAULT_CONTROL", program.toString(),
                        "FAULT_CONTROL_REJECT", reject));
        Process child = pb.start();
        String printed = new String(child.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        assertTrue(child.waitFor(2, TimeUnit.MINUTES), "fixture did not finish: " + printed);
        return printed;
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void setupCompleteReportsToAntithesisAndReturns() throws Exception {
        String printed = fixture("setup", "none");
        assertTrue(printed.contains("returned"), printed);
        String sdk = Files.readString(tmp.resolve("output").resolve("sdk.jsonl"));
        assertTrue(sdk.contains("{\"antithesis_setup\":{\"status\":\"complete\",\"details\":null}}"), sdk);
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void withFaultsPausedRunsTheFaultControlProgramAroundItsCallback() throws Exception {
        String printed = fixture("draw", "none");
        assertTrue(printed.contains("inside=--pause drawn=7 after=--pause,--unpause"), printed);
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void withFaultsPausedUnpausesWhenItsCallbackThrowsInsideAntithesis() throws Exception {
        String printed = fixture("throw", "none");
        assertTrue(
                printed.contains("ran=true thrown=IllegalStateException:boom suppressed= log=--pause,--unpause"),
                printed);
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void aFailingFaultControlPauseIsAUsageError() throws Exception {
        String printed = fixture("return", "--pause");
        assertTrue(printed.contains("ran=false thrown=InvalidArgument:"), printed);
        assertTrue(printed.contains("fault-control --pause exited with status 3"), printed);
        assertTrue(printed.endsWith("log=--pause\n"), printed);
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void aFailingFaultControlUnpauseIsAUsageError() throws Exception {
        String printed = fixture("return", "--unpause");
        assertTrue(printed.contains("ran=true thrown=InvalidArgument:"), printed);
        assertTrue(printed.contains("fault-control --unpause exited with status 3"), printed);
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void anExceptionInTheCallbackWinsOverAFailingFaultControlUnpause() throws Exception {
        String printed = fixture("throw", "--unpause");
        assertTrue(printed.contains("ran=true thrown=IllegalStateException:boom suppressed=InvalidArgument:"), printed);
        assertTrue(printed.contains("fault-control --unpause exited with status 3"), printed);
    }
}
