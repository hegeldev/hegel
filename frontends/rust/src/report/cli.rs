use super::{Detail, Format, Options, Report};
use std::path::PathBuf;

const USAGE: &str = "\
usage: hegel-report [DIR] [options]

Summarise the observability records in DIR (default .hegel/observed).

  --agent              brief Markdown: flags, changes, failures
  --human              full plain text
  --brief | --full     how much to say
  --format FORMAT      text, md or json
  --against DIR        compare with the latest runs in DIR
  --look TEXT          flag features whose label contains TEXT (repeatable)
  --templates DIR      use brief.md, brief.txt, full.md or full.txt from DIR
  -h, --help           print this message

Without --agent or --human, HEGEL_REPORT=agent or HEGEL_REPORT=human picks the
preset; without either, a terminal gets --human and anything else --agent.
--brief, --full and --format then override the preset. HEGEL_REPORT_TEMPLATES
sets --templates.";

struct Args {
    dir: PathBuf,
    against: Option<PathBuf>,
    look: Vec<String>,
    preset: Option<String>,
    detail: Option<Detail>,
    format: Option<Format>,
    templates: Option<PathBuf>,
}

fn parse(args: &[String]) -> Result<Option<Args>, String> {
    let mut parsed = Args {
        dir: PathBuf::from(".hegel/observed"),
        against: None,
        look: Vec::new(),
        preset: None,
        detail: None,
        format: None,
        templates: None,
    };
    let mut iter = args.iter();
    let mut dir_seen = false;
    while let Some(arg) = iter.next() {
        let mut value = |flag: &str| {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--agent" | "--human" => parsed.preset = Some(arg[2..].to_string()),
            "--brief" => parsed.detail = Some(Detail::Brief),
            "--full" => parsed.detail = Some(Detail::Full),
            "--format" => {
                parsed.format = Some(match value("--format")?.as_str() {
                    "text" | "txt" => Format::Text,
                    "md" | "markdown" => Format::Markdown,
                    "json" => Format::Json,
                    other => return Err(format!("unknown format `{other}`: use text, md or json")),
                })
            }
            "--against" => parsed.against = Some(PathBuf::from(value("--against")?)),
            "--look" => parsed.look.push(value("--look")?),
            "--templates" => parsed.templates = Some(PathBuf::from(value("--templates")?)),
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`")),
            other if !dir_seen => {
                parsed.dir = PathBuf::from(other);
                dir_seen = true;
            }
            other => return Err(format!("unexpected argument `{other}`")),
        }
    }
    Ok(Some(parsed))
}

fn resolve(
    args: &Args,
    env_preset: Option<&str>,
    env_templates: Option<PathBuf>,
    terminal: bool,
) -> Options {
    let preset = args
        .preset
        .as_deref()
        .or(env_preset)
        .unwrap_or(if terminal { "human" } else { "agent" });
    let (detail, format) = if preset == "human" {
        (Detail::Full, Format::Text)
    } else {
        (Detail::Brief, Format::Markdown)
    };
    Options {
        detail: args.detail.unwrap_or(detail),
        format: args.format.unwrap_or(format),
        templates: args.templates.clone().or(env_templates),
    }
}

/// Run `hegel-report` with `args` (without the program name). Returns the
/// text to print and the exit code: 0 when it printed a report or help, 2
/// on an error.
///
/// `env_preset` is the `HEGEL_REPORT` variable, `env_templates` the
/// `HEGEL_REPORT_TEMPLATES` variable, and `terminal` whether standard output
/// is a terminal.
pub fn run_cli(
    args: &[String],
    env_preset: Option<&str>,
    env_templates: Option<PathBuf>,
    terminal: bool,
) -> (String, i32) {
    let parsed = match parse(args) {
        Ok(Some(parsed)) => parsed,
        Ok(None) => return (USAGE.to_string(), 0),
        Err(message) => return (format!("hegel-report: {message}\n\n{USAGE}"), 2),
    };
    let options = resolve(&parsed, env_preset, env_templates, terminal);
    match Report::from_dir(&parsed.dir, parsed.against.as_deref(), &parsed.look)
        .and_then(|report| report.render(&options))
    {
        Ok(text) => (text, 0),
        Err(message) => (format!("hegel-report: {message}"), 2),
    }
}
