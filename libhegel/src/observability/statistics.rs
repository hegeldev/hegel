use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write;

use crate::native::HashMap;
use crate::native::core::Status;
use crate::settings::Phase as SearchPhase;
use crate::sys::Instant;

#[derive(Default)]
struct Phase {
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
    phase: Option<SearchPhase>,
    started: Option<Instant>,
    phases: BTreeMap<Option<SearchPhase>, Phase>,
    origins: BTreeSet<String>,
    targets: BTreeMap<String, f64>,
    pub shrinks: usize,
    pub stop_reason: Option<String>,
}

impl Statistics {
    pub fn new(phase: Option<SearchPhase>, started: Option<Instant>) -> Box<Self> {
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
    fn report_phase(phase: Option<SearchPhase>) -> Option<SearchPhase> {
        if phase == Some(SearchPhase::Target) {
            Some(SearchPhase::Generate)
        } else {
            phase
        }
    }

    pub fn shrinker_finished(&mut self, improvements: usize, limit: usize) {
        if improvements >= limit {
            self.stop_reason = Some(format!("shrunk test case {improvements} times"));
        }
    }

    pub fn enter(&mut self, phase: Option<SearchPhase>, now: Option<Instant>) {
        self.finish_phase(now);
        self.started = now;
        self.phase = Self::report_phase(phase);
    }

    fn finish_phase(&mut self, now: Option<Instant>) {
        let phase = self.phases.entry(self.phase).or_default();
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
        let phase = self.phases.entry(self.phase).or_default();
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
        if self.phase == Some(SearchPhase::Generate) {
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
        for key in [
            SearchPhase::Reuse,
            SearchPhase::Generate,
            SearchPhase::Shrink,
        ] {
            let name = key.name();
            let Some(phase) = self
                .phases
                .get_mut(&Some(key))
                .filter(|p| !p.runtimes.is_empty())
            else {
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
            if name == "shrink" {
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
            let score = general_format(*score);
            let label = quoted_label(label);
            if self.targets.len() == 1 {
                let _ = writeln!(report, "  - Highest target score: {score}  (label={label})");
            } else {
                let _ = writeln!(report, "    {score:>16}  (label={label})");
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

fn general_format(value: f64) -> String {
    // Display target scores with six significant digits, switching notation at exponents -5 and 6.
    let scientific = format!("{value:.5e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or_default();
    if !(-4..6).contains(&exponent) {
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        format!("{mantissa}e{exponent:+03}")
    } else {
        let fixed = format!("{value:.precision$}", precision = (5 - exponent) as usize);
        if fixed.contains('.') {
            fixed
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        } else {
            fixed
        }
    }
}

fn quoted_label(label: &str) -> String {
    let quote = if label.contains('\'') && !label.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut result = String::from(quote);
    for ch in label.chars() {
        match ch {
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            '\\' => result.push_str("\\\\"),
            c if c == quote => {
                result.push('\\');
                result.push(c);
            }
            c if c.is_control() => {
                let _ = write!(result, "\\x{:02x}", c as u32);
            }
            c => result.push(c),
        }
    }
    result.push(quote);
    result
}
