package dev.hegel;

import java.util.Map;

/**
 * What one test case of a run did. JSON values appear in the maps as follows: an
 * object as a {@link Map}, an array as a {@link java.util.List}, a string as a {@link String}, a
 * boolean as a {@link Boolean}, an integer as a {@link Long} (or a {@link java.math.BigInteger}
 * beyond its range), any other number as a {@link Double}, and {@code null} as {@code null}. The
 * maps are unmodifiable.
 *
 * @param property the test the run belongs to
 * @param runStart when the run started, in seconds since the Unix epoch
 * @param status how the test case ended
 * @param statusReason why it failed or was abandoned, or {@code ""}
 * @param representation the test case as the failure report would print it: its draws and notes
 * @param arguments the values the test case drew, by name
 * @param howGenerated where the test case came from, such as {@code during generate phase}, or
 *     {@code minimal failing test case} for the final replay of a reported failure
 * @param features what the test case recorded about itself: its {@link TestCase#target} scores and
 *     its {@link TestCase#event} and {@link TestCase#eventValue} labels
 * @param coverage always {@code null}: Hegel does not collect code coverage
 * @param timing the seconds spent in each part of the test case, by part
 * @param metadata everything else the engine knows about the test case, such as its {@code phase},
 *     its {@code notes}, and for a failure its {@code traceback} and {@code reproduction_blob}
 * @param json the record as the engine wrote it
 */
public record TestCaseObservation(
        String property,
        double runStart,
        Status status,
        String statusReason,
        String representation,
        Map<String, Object> arguments,
        String howGenerated,
        Map<String, Object> features,
        Map<String, Object> coverage,
        Map<String, Double> timing,
        Map<String, Object> metadata,
        String json)
        implements Observation {

    /** How an observed test case ended. */
    public enum Status {
        /** The test body returned normally. */
        PASSED,
        /** The test body threw: a failure of the property. */
        FAILED,
        /**
         * The test case was abandoned before it finished, because an assumption rejected it or it
         * ran out of data. Its arguments and features may be incomplete.
         */
        GAVE_UP
    }
}
