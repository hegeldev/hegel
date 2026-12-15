package dev.hegel;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dev.hegel.lowlevel.Abi;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

class TestCaseTest {
    /** A TestCase over a fake binding, stamped for capture as {@code captured} and not verbose. */
    private static TestCase newCase(FakeLibhegel fake, boolean captured) {
        return new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), captured);
    }

    @Test
    void drawPrintsTopLevelWithLabelAndDefaultName() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        tc.draw(constant(1), "x");
        tc.draw(constant(2));
        assertEquals(List.of("var x_1 = 1;", "var draw_1 = 2;"), fake.output());
        tc.releaseAll();
        assertEquals(List.copyOf(fake.printerOwners.keySet()), fake.freedPrinters);
        assertEquals(1, fake.freedPrinters.size());
    }

    @Test
    void nothingIsPrintedWhenTheCaseIsNeitherCapturedNorVerbose() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, false);
        assertFalse(tc.wantsOutput());
        assertEquals(5, tc.draw(constant(5), "x"));
        tc.note("nope");
        assertEquals(List.of(), fake.output());
        assertTrue(tc.draws().isEmpty());
        assertTrue(fake.notes.isEmpty());
        assertTrue(fake.printerOwners.isEmpty());
    }

    @Test
    void nestedDrawsAreNotPrinted() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        Generator<Integer> nested = new Generator<>() {
            @Override
            public Integer doDraw(TestCase inner) {
                int a = inner.draw(constant(10), "inner");
                return a + 1;
            }
        };
        tc.draw(nested.printAsRepr(), "top");
        assertEquals(List.of("var top_1 = 11;"), fake.output());
        assertEquals(Map.of("top_1", 11), tc.draws());
    }

    @Test
    void notesGoToTheEngine() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        tc.note("hello\nworld");
        assertEquals(List.of("hello\nworld"), fake.notes);
        assertEquals(List.of("hello", "world"), fake.output());
    }

    @Test
    void capturedCaseRecordsDrawsInOrder() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        assertTrue(tc.wantsOutput());
        tc.draw(constant(1), "x");
        tc.note("first");
        tc.draw(constant(2));
        assertEquals(List.of("x_1", "draw_1"), List.copyOf(tc.draws().keySet()));
        assertEquals(Map.of("x_1", 1, "draw_1", 2), tc.draws());
        assertEquals(List.of("var x_1 = 1;", "first", "var draw_1 = 2;"), fake.output());
    }

    @Test
    void everyUseOfANameIsNumberedInTurn() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        for (int i = 1; i <= 3; i++) {
            tc.draw(constant(i), "x");
        }
        tc.draw(constant(8));
        tc.draw(constant(9));
        assertEquals(
                List.of("x_1", "x_2", "x_3", "draw_1", "draw_2"),
                List.copyOf(tc.draws().keySet()));
        assertEquals(
                List.of("var x_1 = 1;", "var x_2 = 2;", "var x_3 = 3;", "var draw_1 = 8;", "var draw_2 = 9;"),
                fake.output());
    }

    @Test
    void notesMadeMidDrawFollowTheDrawLine() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        Generator<Integer> noisy = new Generator<>() {
            @Override
            public Integer doDraw(TestCase inner) {
                inner.note("inside");
                return 7;
            }
        };
        tc.note("before");
        tc.draw(noisy.printAsRepr(), "v");
        tc.note("after");
        assertEquals(List.of("before", "var v_1 = 7;", "inside", "after"), fake.output());
    }

    @Test
    void aFailingDrawPrintsNothingButKeepsItsNotes() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        Generator<Integer> failing = new Generator<>() {
            @Override
            public Integer doDraw(TestCase inner) {
                inner.note("about to fail");
                throw new IllegalStateException("inside");
            }
        };
        assertThrows(IllegalStateException.class, () -> tc.draw(failing.printAsRepr(), "v"));
        assertEquals(List.of("about to fail"), fake.output());
        assertTrue(tc.draws().isEmpty());
    }

    @Test
    void verboseCasesPrintWithoutRecording() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = new TestCase(new LiveDataSource(fake, FakeLibhegel.TC), false, true);
        assertFalse(tc.wantsOutput());
        tc.draw(constant(1), "x");
        tc.note("n");
        assertEquals(List.of("var x_1 = 1;", "n"), fake.output());
        assertTrue(tc.draws().isEmpty());
    }

    @Test
    void anUnreadableDocumentIsABindingError() {
        FakeLibhegel fake = new FakeLibhegel();
        fake.printerValueRc = Abi.E_INVALID_ARG;
        PrettyPrinter printer = new LiveDataSource(fake, FakeLibhegel.TC).printer(new PrettyPrinter.Regions());
        HegelException e = assertThrows(HegelException.class, printer::read);
        assertTrue(e.getMessage().contains("hegel_printer_value failed"), e.getMessage());
    }

    @Test
    void blocksIndentTheirOutputAndNameTheirDrawsInAFreshScope() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        tc.draw(constant(1), "x");
        tc.note("Step 1: rule {");
        TestCase block = tc.block(2);
        block.draw(constant(2), "x");
        block.draw(constant(3), "x");
        block.note("inner");
        block.endBlock();
        tc.note("}");
        tc.draw(constant(4), "x");
        assertEquals(
                List.of(
                        "var x_1 = 1;",
                        "Step 1: rule {",
                        "  var x_1 = 2;",
                        "  var x_2 = 3;",
                        "  inner",
                        "}",
                        "var x_2 = 4;"),
                fake.output());
        assertEquals(Map.of("x_1", 1, "x_1_2", 2, "x_2", 3, "x_2_2", 4), tc.draws());
        assertEquals(List.of(FakeLibhegel.BLOCK_BASE), fake.freedBlocks);
        tc.releaseAll();
        assertEquals(List.of(FakeLibhegel.BLOCK_BASE), fake.freedBlocks);
        assertEquals(fake.printerOwners.size(), fake.freedPrinters.size());
    }

    @Test
    void aPinnedBlockLivesUntilTheCaseIsOver() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        TestCase block = tc.block(2);
        block.pin();
        block.pin();
        block.endBlock();
        assertTrue(fake.freedBlocks.isEmpty());
        tc.pin();
        tc.releaseAll();
        assertEquals(List.of(FakeLibhegel.BLOCK_BASE), fake.freedBlocks);
    }

    @Test
    void anEndedBlockCannotBeUsed() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        TestCase block = tc.block(2);
        block.endBlock();
        assertThrows(InvalidArgument.class, () -> block.draw(constant(1)));
        assertThrows(InvalidArgument.class, () -> block.draw(Generators.integers()));
        assertThrows(InvalidArgument.class, () -> block.note("late"));
    }

    @Test
    void blocksShareTheStreamsAbortState() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, false);
        TestCase block = tc.block(2);
        fake.generateIntegerRc = Abi.E_STOP_TEST;
        assertThrows(StopTest.class, () -> block.draw(Generators.integers()));
        assertTrue(tc.isAborted());
        block.endBlock();
    }

    @Test
    void aFailedBlockOrPrinterIsABindingError() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, true);
        fake.testCaseBlockRc = Abi.E_INVALID_HANDLE;
        assertThrows(HegelException.class, () -> tc.block(2));
        fake.testCasePrinterRc = Abi.E_INVALID_HANDLE;
        assertThrows(HegelException.class, () -> tc.draw(constant(1)));
    }

    @Test
    void aNegativeWorkerIndexIsAUsageError() {
        TestCase tc = newCase(new FakeLibhegel(), false);
        IllegalArgumentException e = assertThrows(IllegalArgumentException.class, () -> tc.setWorker(-1));
        assertEquals("setWorker: worker must be >= 0, got -1", e.getMessage());
    }

    @Test
    void spanOpensAndClosesAroundTheBody() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, false);
        assertEquals(7, tc.span(Label.of("test.pair"), () -> 7));
        assertEquals(List.of(Label.of("test.pair")), fake.startedSpans);
        assertEquals(1, fake.stoppedSpans.get());
        // The span is closed on the exceptional path too.
        assertThrows(
                IllegalStateException.class,
                () -> tc.span(Label.TUPLE, () -> {
                    throw new IllegalStateException("inside");
                }));
        assertEquals(2, fake.stoppedSpans.get());
    }

    @Test
    void assumeAndTarget() {
        FakeLibhegel fake = new FakeLibhegel();
        TestCase tc = newCase(fake, false);
        tc.assume(true);
        assertThrows(AssumeRejected.class, () -> tc.assume(false));
        tc.target(3.5);
        tc.target(9.0, "score");
        fake.targetRc = Abi.E_STOP_TEST;
        assertThrows(StopTest.class, () -> tc.target(1.0));
    }

    private static Generator<Integer> constant(int v) {
        return Generators.just(v);
    }
}
