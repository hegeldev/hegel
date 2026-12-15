package dev.hegel;

/**
 * A message about a run as a whole. The engine sends one when a run ends, titled {@code Hegel
 * Statistics}, whose content is the statistics report {@link Settings#showStatistics(boolean)}
 * prints.
 *
 * @param property the test the run belongs to
 * @param runStart when the run started, in seconds since the Unix epoch
 * @param title the message's title
 * @param content the message's body
 * @param json the record as the engine wrote it
 */
public record InfoObservation(String property, double runStart, String title, String content, String json)
        implements Observation {}
