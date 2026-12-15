package dev.hegel;

/**
 * One record of what a run did, as the engine reports it to an {@link Observability} listener and
 * writes it to the files {@link Settings#observability(boolean)} turns on: a {@link
 * TestCaseObservation} for each observed test case, then one {@link InfoObservation} with the
 * run's statistics.
 */
public sealed interface Observation permits TestCaseObservation, InfoObservation {
    /**
     * The test the run belongs to.
     *
     * @return the test's name
     */
    String property();

    /**
     * When the run started, in seconds since the Unix epoch. Records with the same {@link
     * #property()} and start belong to one run.
     *
     * @return the start of the run
     */
    double runStart();

    /**
     * The record as the engine wrote it: one JSON object, as on a line of the observation files.
     *
     * @return the record's JSON
     */
    String json();
}
