package dev.hegel;

/**
 * Control-flow signal: a precondition ({@code assume}) or a {@code filter} predicate rejected the
 * current test case. Unwinds the test body; the runner marks the case INVALID and the engine
 * discards it without counting it against the test-case budget. Never a property failure.
 *
 * @hidden
 */
public final class AssumeRejected extends RuntimeException {
    /** Where the test's own {@code assume} or {@code reject} call was made, when that was recorded. */
    final String location;

    public AssumeRejected() {
        this(null);
    }

    AssumeRejected(String location) {
        super(null, null, false, false);
        this.location = location;
    }
}
