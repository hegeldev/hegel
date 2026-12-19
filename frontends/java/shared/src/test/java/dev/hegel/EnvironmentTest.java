package dev.hegel;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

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

/**
 * The engine resolves what {@link Settings} leaves unset from its profile ({@code hegel.toml}) and
 * the {@code HEGEL_*} environment variables, and explicit settings win over both. The variables are
 * read from the process environment, which a JVM cannot change for itself, so each case launches
 * {@link EnvironmentFixture} in a child JVM on this test's classpath and reads its one-line verdict.
 */
class EnvironmentTest {
    @TempDir
    Path tmp;

    private static String fixture(String mode, Map<String, String> env) throws IOException, InterruptedException {
        List<String> command = new ArrayList<>();
        command.add(Path.of(System.getProperty("java.home"), "bin", "java").toString());
        command.add("--enable-native-access=ALL-UNNAMED");
        command.add("-cp");
        command.add(System.getProperty("java.class.path"));
        command.add(EnvironmentFixture.class.getName());
        command.add(mode);
        ProcessBuilder pb = new ProcessBuilder(command).redirectErrorStream(true);
        // Start from a clean Hegel environment (keeping the library override this JVM runs with),
        // with the database off so the child leaves no .hegel directory behind.
        pb.environment().keySet().removeIf(k -> k.startsWith("HEGEL_") && !k.equals("HEGEL_LIBHEGEL_PATH"));
        pb.environment().put("HEGEL_DATABASE", "disabled");
        pb.environment().putAll(env);
        Process child = pb.start();
        String output = new String(child.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        assertTrue(child.waitFor(2, TimeUnit.MINUTES), "fixture did not finish: " + output);
        assertEquals(0, child.exitValue(), output);
        return output;
    }

    @Test
    void hegelTestCasesSetsTheBudgetUnlessTheTestSetsItsOwn() throws Exception {
        String unset = fixture("count", Map.of("HEGEL_TEST_CASES", "7"));
        assertTrue(unset.contains("valid=7"), unset);
        // A budget compiled into the test wins over the variable.
        String explicit = fixture("count-explicit", Map.of("HEGEL_TEST_CASES", "7"));
        assertTrue(explicit.contains("valid=4"), explicit);
    }

    @Test
    void malformedVariableIsReportedAsAnIllegalArgument() throws Exception {
        String output = fixture("count", Map.of("HEGEL_TEST_CASES", "lots"));
        assertTrue(output.contains("error=") && output.contains("HEGEL_TEST_CASES"), output);
    }

    @Test
    void hegelTomlProfileSetsTheBudget() throws Exception {
        Path config = tmp.resolve("hegel.toml");
        Files.writeString(config, "[profiles.fixture]\ntest_cases = 9\n");
        String output = fixture("count", Map.of("HEGEL_CONFIG", config.toString(), "HEGEL_DEFAULT_PROFILE", "fixture"));
        assertTrue(output.contains("valid=9"), output);
    }

    private static boolean observed(Path directory) throws IOException {
        if (!Files.exists(directory)) {
            return false;
        }
        try (java.util.stream.Stream<Path> files = Files.list(directory)) {
            return files.anyMatch(f -> f.getFileName().toString().endsWith("_testcases.jsonl"));
        }
    }

    @Test
    void hegelObservabilityReachesTheRunUnlessTheTestSetsItsOwn() throws Exception {
        String unset = fixture("observe", Map.of());
        assertTrue(unset.contains("observability=null phases=" + (Phase.GENERATE.bit | Phase.TARGET.bit)), unset);

        Path fromVariable = tmp.resolve("from-variable");
        String variable = fixture(
                "observe",
                Map.of("HEGEL_OBSERVABILITY", fromVariable.toString(), "HEGEL_OBSERVABILITY_PHASES", "generate"));
        assertTrue(variable.contains("observability=" + fromVariable + " phases=" + Phase.GENERATE.bit), variable);
        assertTrue(observed(fromVariable), variable);

        Path explicit = tmp.resolve("explicit");
        String off = fixture("observe-explicit", Map.of("HEGEL_OBSERVABILITY", explicit.toString()));
        assertTrue(off.contains("observability=null"), off);
        assertFalse(observed(explicit), off);
    }

    @Test
    void hegelTomlProfileTurnsObservabilityOn() throws Exception {
        Path directory = tmp.resolve("from-profile");
        Path config = tmp.resolve("hegel.toml");
        Files.writeString(
                config, "[profiles.fixture]\nobservability = '" + directory + "'\nobservability_phases = ['shrink']\n");
        String output =
                fixture("observe", Map.of("HEGEL_CONFIG", config.toString(), "HEGEL_DEFAULT_PROFILE", "fixture"));
        assertTrue(output.contains("observability=" + directory + " phases=" + Phase.SHRINK.bit), output);
    }

    @Test
    void hegelNondeterminismStrictnessIsResolvedByTheEngine() throws Exception {
        String unset = fixture("strictness", Map.of());
        assertTrue(unset.contains("strictness=QUIET"), unset);
        String error = fixture("strictness", Map.of("HEGEL_NONDETERMINISM_STRICTNESS", "error"));
        assertTrue(error.contains("strictness=ERROR"), error);
        String malformed = fixture("strictness", Map.of("HEGEL_NONDETERMINISM_STRICTNESS", "loud"));
        assertTrue(malformed.contains("error=") && malformed.contains("HEGEL_NONDETERMINISM_STRICTNESS"), malformed);
    }

    @Test
    void hegelPrintBlobDecidesWhetherReproducersArePrinted() throws Exception {
        // The shipped profiles print a reproducer for each failure; the variable turns that off.
        String printed = fixture("fail", Map.of());
        assertTrue(printed.contains("done") && printed.contains(".reproduceFailure(\""), printed);
        String quiet = fixture("fail", Map.of("HEGEL_PRINT_BLOB", "false"));
        assertTrue(quiet.contains("done") && !quiet.contains(".reproduceFailure(\""), quiet);
    }

    @Test
    void aMissingEngineFailsTheRunRatherThanLabelsOrGenerators() throws Exception {
        String output = fixture(
                "no-engine",
                Map.of("HEGEL_LIBHEGEL_PATH", tmp.resolve("missing").toString()));
        assertTrue(output.contains("labels=" + Long.toHexString(Label.LIST) + " generator=true"), output);
        assertTrue(output.contains("run=dev.hegel.lowlevel.LibhegelException: HEGEL_LIBHEGEL_PATH is set to"), output);
    }

    private String antithesis(String mode, String reject) throws IOException, InterruptedException {
        Path program = tmp.resolve("fault-control");
        Files.writeString(
                program,
                "#!/bin/sh\necho \"$1\" >> \"$(dirname \"$0\")/log\"\n[ \"$1\" = \"" + reject
                        + "\" ] && exit 3\nexit 0\n");
        Files.setPosixFilePermissions(program, PosixFilePermissions.fromString("rwxr-xr-x"));
        Path output = Files.createDirectories(tmp.resolve("output"));
        return fixture(
                mode,
                Map.of("ANTITHESIS_OUTPUT_DIR", output.toString(), "ANTITHESIS_FAULT_CONTROL", program.toString()));
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void antithesisSetupCompleteAndFaultControlReachTheEngine() throws Exception {
        String output = antithesis("antithesis", "none");
        assertTrue(output.contains("drawn=7"), output);
        assertEquals("--pause\n--unpause\n", Files.readString(tmp.resolve("log")), output);
        String sdk = Files.readString(tmp.resolve("output").resolve("sdk.jsonl"));
        assertTrue(sdk.contains("{\"antithesis_setup\":{\"status\":\"complete\",\"details\":null}}"), sdk);
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void aFailingAntithesisFaultControlProgramIsAUsageError() throws Exception {
        String output = antithesis("antithesis", "--pause");
        assertTrue(output.contains("run=InvalidArgument: ") && !output.contains("drawn="), output);
        assertTrue(output.contains("fault-control --pause exited with status 3"), output);
        assertEquals("--pause\n", Files.readString(tmp.resolve("log")), output);
    }

    @Test
    @DisabledOnOs(OS.WINDOWS)
    void anExceptionInTheCallbackWinsOverAFailingUnpause() throws Exception {
        String output = antithesis("antithesis-throws", "--unpause");
        assertTrue(output.contains("run=IllegalStateException: boom suppressed=[dev.hegel.InvalidArgument: "), output);
        assertTrue(output.contains("fault-control --unpause exited with status 3"), output);
    }
}
