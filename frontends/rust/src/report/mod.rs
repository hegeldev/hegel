//! Summarise the observability records of a run.
//!
//! Hegel's [`observability`](crate::Settings::observability) setting writes
//! one JSON line per test case. This module reads those files and turns them
//! into a report: what the run found, why test cases gave up, what the
//! generator produced, how long it took, and what changed since the previous
//! run of the same property. The `hegel-report` binary prints it.
//!
//! A report is one data model ([`Report`]) shown three ways: as JSON, or
//! through a template as text or Markdown, at two levels of detail. The
//! templates are [MiniJinja](https://docs.rs/minijinja) files; a directory
//! holding any of `brief.md`, `brief.txt`, `full.md` or `full.txt` replaces
//! the built-in ones (see [`Options::templates`]).
//!
//! ```no_run
//! use hegel::report::{Detail, Format, Options, Report};
//! use std::path::Path;
//!
//! let report = Report::from_dir(Path::new(".hegel/observed"), None, &[]).unwrap();
//! let options = Options { detail: Detail::Brief, format: Format::Markdown, templates: None };
//! println!("{}", report.render(&options).unwrap());
//! ```

mod cli;
mod model;

pub use cli::run_cli;
pub use model::{Count, DataPresent, Failure, Inputs, Run, Summary, Timing, load_runs};

use serde::Serialize;
use std::path::{Path, PathBuf};

const TEMPLATES: [(&str, &str); 4] = [
    ("brief.md", include_str!("templates/brief.md")),
    ("brief.txt", include_str!("templates/brief.txt")),
    ("full.md", include_str!("templates/full.md")),
    ("full.txt", include_str!("templates/full.txt")),
];

/// How much a report says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    /// Flags, the change since the previous run, and the failures.
    Brief,
    /// Everything: outcome, failures, gave-up analysis, features, inputs,
    /// timing and what was not recorded.
    Full,
}

/// How a report is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Plain text for a terminal.
    Text,
    /// Markdown.
    Markdown,
    /// The [`Report`] as JSON; [`Detail`] and templates do not apply.
    Json,
}

/// How to render a [`Report`].
#[derive(Clone, Debug)]
pub struct Options {
    /// How much to say.
    pub detail: Detail,
    /// How to write it.
    pub format: Format,
    /// A directory whose `brief.md`, `brief.txt`, `full.md` or `full.txt`
    /// replace the built-in templates of the same name.
    pub templates: Option<PathBuf>,
}

/// Something in a run worth acting on.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Flag {
    /// The kind: `FAIL`, `GAVE_UP`, `REPEATS`, `LABEL`, `SLOW`, `LOOK` or
    /// `CHANGE`.
    pub kind: String,
    /// One line saying what was seen.
    pub message: String,
}

/// A measure in the previous run and in this one.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Change {
    /// What was measured.
    pub measure: String,
    /// Its value in the previous run.
    pub before: String,
    /// Its value in this run.
    pub after: String,
    /// The difference, if the measure is a share.
    pub delta: Option<f64>,
}

/// The report on one property: its latest run, the run before it, and
/// what is worth acting on.
#[derive(Serialize, Clone, Debug)]
pub struct PropertyReport {
    /// The latest run.
    pub current: Summary,
    /// The previous run of the same property, if one was found.
    pub previous: Option<Summary>,
    /// Measures that differ between the two runs.
    pub changes: Vec<Change>,
    /// What is worth acting on, most important first.
    pub flags: Vec<Flag>,
    /// What the records do not contain, and how to get it.
    pub missing: Vec<String>,
}

/// A report on every property found in a directory of observability files.
#[derive(Serialize, Clone, Debug)]
pub struct Report {
    /// The directory the records were read from.
    pub source: String,
    /// The directory the previous runs were read from, if it differs.
    pub against: Option<String>,
    /// One report per property, failing properties first.
    pub properties: Vec<PropertyReport>,
}

impl Report {
    /// Read the runs in `dir` and report on the latest run of each property.
    ///
    /// The previous run of a property is the latest one in `against`, or,
    /// without it, the second latest in `dir`. A feature whose label
    /// contains one of `look` is flagged.
    pub fn from_dir(dir: &Path, against: Option<&Path>, look: &[String]) -> Result<Report, String> {
        let runs = load_runs(dir)?;
        let earlier = match against {
            Some(path) => load_runs(path)?,
            None => Vec::new(),
        };
        let mut names: Vec<&str> = runs.iter().map(|run| run.property.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        let mut properties: Vec<PropertyReport> = names
            .into_iter()
            .map(|name| {
                let mine: Vec<&Run> = runs.iter().filter(|run| run.property == name).collect();
                let current = mine[mine.len() - 1].summarise();
                let previous = if against.is_some() {
                    earlier.iter().rev().find(|run| run.property == name)
                } else if mine.len() > 1 {
                    Some(mine[mine.len() - 2])
                } else {
                    None
                };
                build(current, previous.map(Run::summarise), look)
            })
            .collect();
        properties.sort_by_key(|p| p.current.outcome != "failed");
        Ok(Report {
            source: dir.display().to_string(),
            against: against.map(|path| path.display().to_string()),
            properties,
        })
    }

    /// Write the report in the form `options` asks for.
    pub fn render(&self, options: &Options) -> Result<String, String> {
        let extension = match options.format {
            Format::Json => return Ok(serde_json::to_string_pretty(self).unwrap()),
            Format::Text => "txt",
            Format::Markdown => "md",
        };
        let name = format!(
            "{}.{extension}",
            if options.detail == Detail::Brief {
                "brief"
            } else {
                "full"
            }
        );
        let mut env = minijinja::Environment::new();
        env.set_trim_blocks(true);
        env.set_lstrip_blocks(true);
        env.add_filter("pct", |value: f64| format!("{value:.1}%"));
        env.add_filter("ms", |value: f64| format!("{value:.1} ms"));
        env.add_filter("num", group_digits);
        env.add_filter("clip", |value: String, width: usize| clip(&value, width));
        env.add_filter("signed", |value: f64| format!("{value:+.1} pts"));
        env.add_filter("dp1", |value: f64| format!("{value:.1}"));
        env.add_filter("lpad", |value: String, width: usize| {
            format!("{value:>width$}")
        });
        env.add_filter("rpad", |value: String, width: usize| {
            format!("{value:<width$}")
        });
        let source = template_source(&name, options.templates.as_deref())?;
        env.add_template_owned(name.clone(), source)
            .map_err(|e| format!("template {name}: {e:#}"))?;
        env.get_template(&name)
            .and_then(|template| template.render(minijinja::context! { report => self }))
            .map_err(|e| format!("template {name}: {e:#}"))
    }
}

fn template_source(name: &str, dir: Option<&Path>) -> Result<String, String> {
    if let Some(dir) = dir {
        let path = dir.join(name);
        if path.exists() {
            return std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read {}: {e}", path.display()));
        }
    }
    let (_, source) = TEMPLATES.iter().find(|(n, _)| *n == name).unwrap();
    Ok(source.to_string())
}

fn group_digits(value: usize) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn clip(value: &str, width: usize) -> String {
    let line = value.lines().next().unwrap_or("");
    if line.chars().count() <= width && !value.contains('\n') {
        line.to_string()
    } else {
        let mut out: String = line.chars().take(width).collect();
        out.push('…');
        out
    }
}

fn feature_share(summary: &Summary, label: &str) -> f64 {
    summary
        .features
        .iter()
        .find(|row| row.label == label)
        .map_or(0.0, |row| row.share)
}

fn build(current: Summary, previous: Option<Summary>, look: &[String]) -> PropertyReport {
    let mut flags = Vec::new();
    for failure in &current.failures {
        flags.push(Flag {
            kind: "FAIL".into(),
            message: format!("{}: {}", failure.origin, clip(&failure.message, 200)),
        });
    }
    for pattern in look {
        for row in current
            .features
            .iter()
            .filter(|row| row.label.contains(pattern.as_str()))
        {
            flags.push(Flag {
                kind: "LOOK".into(),
                message: format!(
                    "`{}` in {} test cases ({:.1}%), matching `{pattern}`",
                    row.label,
                    group_digits(row.count),
                    row.share
                ),
            });
        }
    }
    if current.gave_up_share >= 1.0 {
        let reason = &current.gave_up_reasons[0];
        let mut message = format!(
            "{:.1}% of test cases gave up; most common reason: {} ({})",
            current.gave_up_share,
            reason.label,
            group_digits(reason.count)
        );
        let common = &current.gave_up_features[0];
        if common.count == current.gave_up {
            message.push_str(&format!(
                "; all of them carry exactly the features `{}`",
                common.label
            ));
        }
        flags.push(Flag {
            kind: "GAVE_UP".into(),
            message,
        });
    }
    if let Some(inputs) = current
        .inputs
        .as_ref()
        .filter(|inputs| inputs.repeat_share >= 10.0)
    {
        flags.push(Flag {
            kind: "REPEATS".into(),
            message: format!(
                "{:.1}% of inputs repeat an earlier one; the most common occurred {} times",
                inputs.repeat_share, inputs.max_repeat
            ),
        });
    }
    let opaque: Vec<&str> = current
        .features
        .iter()
        .filter(|row| row.label.contains("Discriminant("))
        .map(|row| row.label.as_str())
        .collect();
    if !opaque.is_empty() {
        flags.push(Flag {
            kind: "LABEL".into(),
            message: format!(
                "{} feature labels print an enum discriminant (`{}`); label them with the variant's name",
                opaque.len(),
                opaque[0]
            ),
        });
    }
    for timing in current
        .timing
        .iter()
        .filter(|t| t.p50 > 0.0 && t.max > 50.0 * t.p50)
    {
        flags.push(Flag {
            kind: "SLOW".into(),
            message: format!(
                "`{}`: the slowest test case took {:.1} ms against a median of {:.1} ms",
                timing.key, timing.max, timing.p50
            ),
        });
    }

    let mut changes = Vec::new();
    if let Some(previous) = &previous {
        changes.push(Change {
            measure: "test cases".into(),
            before: group_digits(previous.cases),
            after: group_digits(current.cases),
            delta: None,
        });
        changes.push(Change {
            measure: "outcome".into(),
            before: previous.outcome.clone(),
            after: current.outcome.clone(),
            delta: None,
        });
        if previous.gave_up > 0 || current.gave_up > 0 {
            changes.push(Change {
                measure: "gave up".into(),
                before: format!("{:.1}%", previous.gave_up_share),
                after: format!("{:.1}%", current.gave_up_share),
                delta: Some(current.gave_up_share - previous.gave_up_share),
            });
        }
        let mut labels: Vec<&str> = current
            .features
            .iter()
            .chain(previous.features.iter())
            .map(|row| row.label.as_str())
            .collect();
        labels.sort_unstable();
        labels.dedup();
        let mut moved: Vec<Change> = labels
            .into_iter()
            .map(|label| {
                let before = feature_share(previous, label);
                let after = feature_share(&current, label);
                Change {
                    measure: format!("`{label}`"),
                    before: format!("{before:.1}%"),
                    after: format!("{after:.1}%"),
                    delta: Some(after - before),
                }
            })
            .filter(|change| change.delta.unwrap().abs() >= 2.0)
            .collect();
        moved.sort_by(|a, b| b.delta.unwrap().abs().total_cmp(&a.delta.unwrap().abs()));
        moved.truncate(8);
        for change in moved.iter().filter(|c| c.delta.unwrap().abs() >= 5.0) {
            flags.push(Flag {
                kind: "CHANGE".into(),
                message: format!(
                    "{} went from {} to {} of test cases",
                    change.measure, change.before, change.after
                ),
            });
        }
        changes.extend(moved);
    }

    let mut missing = Vec::new();
    if previous.is_none() {
        missing.push(
            "No previous run of this property, so no comparison: pass `--against DIR` or keep both runs in one directory."
                .to_string(),
        );
    }
    if !current.data.coverage {
        missing.push("Coverage: not recorded.".to_string());
    }
    if !current.data.choice_spans {
        missing.push("Shrink steps: choice spans were not recorded.".to_string());
    }
    if !current.data.representations {
        missing.push(
            "Repeated inputs: fewer than half the test cases recorded a representation."
                .to_string(),
        );
    }
    PropertyReport {
        current,
        previous,
        changes,
        flags,
        missing,
    }
}

#[cfg(test)]
#[path = "../../tests/embedded/report_tests.rs"]
mod tests;
