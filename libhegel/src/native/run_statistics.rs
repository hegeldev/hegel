use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::native::HashMap;
use crate::native::core::Status;
use crate::settings::Phase;
use crate::sys::Instant;

#[derive(Default)]
struct PhaseStatistics {
    seconds: f64,
    runtimes: Vec<f64>,
    drawtimes: Vec<f64>,
    passed: usize,
    failed: usize,
    invalid: usize,
    discoveries: usize,
    shrinks: usize,
}

#[derive(Default)]
pub(crate) struct RunStatistics {
    /// Test cases folded in, the denominator for event percentages.
    event_cases: u64,
    /// Per label: the number of recorded cases in which the label was
    /// observed at least once.
    counts: BTreeMap<String, u64>,
    /// Per label: every numeric observation from recorded cases.
    values: BTreeMap<String, Vec<f64>>,
    /// Executions the nondeterministic machinery made to measure
    /// reproduction (confirmation batches, gauntlet reruns, boost, replay
    /// until failure), and how many failed. Under quiet strictness this
    /// line is the only sub-Debug sign of what ND handling cost.
    measurement_calls: u64,
    measurement_fails: u64,
    pub nondeterministic: bool,
    pub printed: Option<String>,
    phase: Option<Phase>,
    started: Option<Instant>,
    phases: BTreeMap<Phase, PhaseStatistics>,
    origins: BTreeSet<String>,
    targets: BTreeMap<String, f64>,
    pub shrinks: usize,
    pub stop_reason: Option<String>,
}

impl RunStatistics {
    pub fn new(phase: Option<Phase>, started: Option<Instant>) -> Box<Self> {
        Box::new(Self {
            phase: Self::report_phase(phase),
            started,
            ..Self::default()
        })
    }

    // Targeted cases keep their own phase label but count toward generation totals.
    fn report_phase(phase: Option<Phase>) -> Option<Phase> {
        if phase == Some(Phase::Target) {
            Some(Phase::Generate)
        } else {
            phase
        }
    }

    pub fn shrinker_finished(&mut self, improvements: usize, limit: usize) {
        if improvements >= limit {
            self.stop_reason = Some(format!("shrunk test case {improvements} times"));
        }
    }

    pub fn enter(&mut self, phase: Option<Phase>, now: Option<Instant>) {
        self.finish_phase(now);
        self.started = now;
        self.phase = Self::report_phase(phase);
    }

    fn finish_phase(&mut self, now: Option<Instant>) {
        let Some(key) = self.phase else {
            return;
        };
        let phase = self.phases.entry(key).or_default();
        if let (Some(started), Some(now)) = (self.started, now) {
            phase.seconds += now.duration_since(started).as_secs_f64();
        }
        phase.shrinks = self.shrinks;
    }

    pub fn record(
        &mut self,
        status: Status,
        origin: Option<&str>,
        runtime: f64,
        events: Option<&[(String, Option<f64>)]>,
        targets: &HashMap<String, f64>,
    ) {
        let Some(key) = self.phase else {
            return;
        };
        let phase = self.phases.entry(key).or_default();
        phase.runtimes.push(runtime);
        match status {
            Status::Valid => phase.passed += 1,
            Status::Interesting => phase.failed += 1,
            Status::Invalid | Status::EarlyStop => phase.invalid += 1,
        }
        if let Some(origin) = origin {
            phase.discoveries += usize::from(self.origins.insert(origin.into()));
        }
        if status >= Status::Valid {
            for (label, &score) in targets {
                let best = self.targets.entry(label.clone()).or_insert(score);
                *best = best.max(score);
            }
        }
        if key == Phase::Generate && status >= Status::Valid {
            if let Some(events) = events {
                self.record_events(events);
            }
        }
    }

    pub fn record_draw_time(&mut self, seconds: f64) {
        if let Some(key) = self.phase {
            self.phases.entry(key).or_default().drawtimes.push(seconds);
        }
    }

    /// Fold in one test case's observations. Bare events are deduplicated
    /// per case (the report says "in what fraction of cases did this
    /// happen"); numeric observations all count.
    pub(crate) fn record_events(&mut self, events: &[(String, Option<f64>)]) {
        self.event_cases += 1;
        let mut seen: Vec<&str> = Vec::new();
        for (label, value) in events {
            match value {
                None => {
                    if !seen.contains(&label.as_str()) {
                        seen.push(label);
                        *self.counts.entry(label.clone()).or_insert(0) += 1;
                    }
                }
                Some(v) => self.values.entry(label.clone()).or_default().push(*v),
            }
        }
    }

    /// Fold in one measurement execution — a replay the nondeterministic
    /// machinery made — and whether it reproduced a failure.
    pub(crate) fn record_measurement(&mut self, failed: bool) {
        self.measurement_calls += 1;
        self.measurement_fails += u64::from(failed);
    }

    /// Render the end-of-run statistics block.
    pub(crate) fn event_lines(&self, nondeterministic: bool) -> Vec<String> {
        let mut lines = Vec::new();
        if self.counts.is_empty() && self.values.is_empty() {
            lines.push(format!(
                "Statistics (over {} test cases): no events were recorded; \
                 record them with tc.event(..) or tc.event_value(..)",
                self.event_cases
            ));
            self.render_measurement(&mut lines, nondeterministic);
            return lines;
        }
        lines.push(format!(
            "Statistics (over {} test cases):",
            self.event_cases
        ));
        for (label, count) in &self.counts {
            let percent = 100.0 * *count as f64 / self.event_cases.max(1) as f64;
            lines.push(format!("  * {label}: {percent:.1}% of test cases"));
        }
        for (label, values) in &self.values {
            let mut sorted = values.clone();
            sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let count = sorted.len();
            let min = sorted[0];
            let max = sorted[count - 1];
            let median = if count % 2 == 1 {
                sorted[count / 2]
            } else {
                (sorted[count / 2 - 1] + sorted[count / 2]) / 2.0
            };
            let mean = sorted.iter().sum::<f64>() / count as f64;
            let p90 = sorted[nearest_rank_index(count, 0.9)];
            lines.push(format!(
                "  * {label}: count {count}, min {min}, median {median}, \
                 mean {mean:.2}, p90 {p90}, max {max}"
            ));
        }
        self.render_measurement(&mut lines, nondeterministic);
        lines
    }

    fn render_measurement(&self, lines: &mut Vec<String>, nondeterministic: bool) {
        if nondeterministic && self.measurement_calls > 0 {
            lines.push(format!(
                "  * nondeterministic handling: measurement replays {}, failing {}",
                self.measurement_calls, self.measurement_fails
            ));
        }
    }

    pub fn describe(&mut self, error: Option<&str>, end: Option<Instant>) -> String {
        self.finish_phase(end);
        let mut report = self.event_lines(self.nondeterministic).join("\n");
        report.push('\n');
        let mut previous_errors = 0;
        for key in [Phase::Reuse, Phase::Generate, Phase::Shrink] {
            let name = key.name();
            let Some(phase) = self.phases.get_mut(&key).filter(|p| !p.runtimes.is_empty()) else {
                continue;
            };
            let total = phase.runtimes.len();
            let _ = writeln!(
                report,
                "  - during {name} phase ({:.4} seconds):",
                phase.seconds
            );
            let _ = write!(
                report,
                "    - Typical runtimes: {}",
                format_ms(&mut phase.runtimes)
            );
            if phase.drawtimes.len() == total {
                let _ = write!(
                    report,
                    ", of which {} in data generation",
                    format_ms(&mut phase.drawtimes)
                );
            }
            report.push('\n');
            let _ = writeln!(
                report,
                "    - {} passing, {} failing, and {} invalid test cases",
                phase.passed, phase.failed, phase.invalid
            );
            if phase.discoveries > 0 {
                let more = if previous_errors == 0 { "" } else { " more" };
                let plural = if phase.discoveries == 1 { "" } else { "s" };
                let _ = writeln!(
                    report,
                    "    - Found {}{more} distinct error{plural} in this phase",
                    phase.discoveries
                );
                previous_errors += phase.discoveries;
            }
            if key == Phase::Shrink {
                let _ = writeln!(
                    report,
                    "    - Tried {total} shrinks of which {} were successful",
                    phase.shrinks
                );
            }
            report.push('\n');
        }
        let mut targets: Vec<_> = self.targets.iter().collect();
        targets.sort_by(|(_, x), (_, y)| x.partial_cmp(y).unwrap_or(core::cmp::Ordering::Equal));
        if targets.len() > 1 {
            report.push_str("  - Highest target scores:\n");
        }
        for (label, score) in targets {
            if self.targets.len() == 1 {
                let _ = writeln!(
                    report,
                    "  - Highest target score: {score}  (label={label:?})"
                );
            } else {
                let _ = writeln!(report, "    {score:>16}  (label={label:?})");
            }
        }
        report.push_str("  - Stopped because ");
        let search_stop = self.stop_reason.as_deref();
        // A final replay can reveal flakiness after the search has already hit its budget.
        let reason = if self.phase.is_none() {
            error.or(search_stop)
        } else {
            search_stop.or(error)
        };
        report.push_str(reason.unwrap_or("nothing left to do"));
        report
    }
}

/// Nearest-rank index of quantile `q` in a sorted list of `count`
/// observations: the smallest index whose rank covers `q` of the list.
/// Distribution tails are where generation problems hide (a collapse can
/// move a high percentile long before it moves the maximum), so the report
/// includes p90 alongside the extremes.
fn nearest_rank_index(count: usize, q: f64) -> usize {
    let rank = libm::ceil(count as f64 * q) as usize;
    rank.max(1) - 1
}

fn format_ms(samples: &mut [f64]) -> String {
    samples.sort_by(f64::total_cmp);
    let last = samples.len() - 1;
    // Trim about 5% from each end so outliers do not dominate the typical range.
    let lower = (samples[last / 20] * 1000.0) as u64;
    let upper = (samples[last - last / 20] * 1000.0) as u64;
    if upper == 0 {
        "< 1ms".into()
    } else if lower == upper {
        format!("~ {lower}ms")
    } else {
        format!("~ {lower}-{upper} ms")
    }
}

#[cfg(test)]
#[path = "../../tests/embedded/native/run_statistics_tests.rs"]
mod tests;
