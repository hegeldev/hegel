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
    events: BTreeMap<String, usize>,
}

pub(crate) struct Statistics {
    phase: Option<Phase>,
    started: Option<Instant>,
    phases: BTreeMap<Phase, PhaseStatistics>,
    origins: BTreeSet<String>,
    targets: BTreeMap<String, f64>,
    pub shrinks: usize,
    pub stop_reason: Option<String>,
}

impl Statistics {
    pub fn new(phase: Option<Phase>, started: Option<Instant>) -> Box<Self> {
        Box::new(Self {
            phase: Self::report_phase(phase),
            started,
            phases: BTreeMap::new(),
            origins: BTreeSet::new(),
            targets: BTreeMap::new(),
            shrinks: 0,
            stop_reason: None,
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
        drawtime: f64,
        events: &[(String, Option<f64>)],
        targets: &HashMap<String, f64>,
    ) {
        let Some(key) = self.phase else {
            return;
        };
        let phase = self.phases.entry(key).or_default();
        phase.runtimes.push(runtime);
        phase.drawtimes.push(drawtime);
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
        if self.phase == Some(Phase::Generate) {
            // Event percentages count cases. A repeated label contributes only its last value.
            let by_label: BTreeMap<_, _> = events.iter().map(|(k, v)| (k, v)).collect();
            for (label, value) in by_label {
                let event = match value {
                    None => label.clone(),
                    Some(value) => format!("{label}: {value:?}"),
                };
                *phase.events.entry(event).or_default() += 1;
            }
        }
    }

    pub fn describe(mut self, error: Option<&str>, end: Option<Instant>) -> String {
        self.finish_phase(end);
        let mut report = String::new();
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
            let _ = writeln!(
                report,
                "    - Typical runtimes: {}, of which {} in data generation",
                format_ms(&mut phase.runtimes),
                format_ms(&mut phase.drawtimes)
            );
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
            if !phase.events.is_empty() {
                report.push_str("    - Events:\n");
                let mut events: Vec<_> = phase.events.iter().collect();
                events.sort_by_key(|&(label, count)| (core::cmp::Reverse(count), label));
                for (event, &count) in events {
                    let _ = writeln!(
                        report,
                        "      * {:.2}%, {event}",
                        100.0 * count as f64 / total as f64
                    );
                }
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
