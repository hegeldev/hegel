//! The [Antithesis](https://antithesis.com/) integration: detecting that the
//! process runs inside Antithesis, drawing entropy from its fuzzer, and
//! reporting each test's verdict to it.
//!
//! Antithesis sets `ANTITHESIS_OUTPUT_DIR` for every process it runs.
//! libhegel sends it events (assertions, and setup complete) as its
//! language SDKs do: through libvoidstar's `fuzz_json_data`, or, when that
//! cannot be loaded, as the fallback SDK does, appended to the `sdk.jsonl`
//! file inside that directory, one JSON object per line. libhegel
//! reports every run whose settings carry a test location (see
//! `hegel_settings_set_test_location`) as one `always` assertion named
//! after the test — declared once and evaluated once, with the run's verdict
//! as its condition — so Antithesis lists the property alongside the
//! assertions in the system under test and flags it when it fails.
//!
//! Antithesis also installs its instrumentation library, libvoidstar, in
//! every image it runs, and its language SDKs resolve their randomness
//! from it rather than from `/dev/urandom`: a call into the library is a
//! request the fuzzer sees as such, where a read of the random device is
//! only a side effect it has to infer. The urandom backend does the same
//! ([`fuzz_source`]), falling back to `/dev/urandom` when the library is
//! not there.
//!
//! Antithesis can also set `ANTITHESIS_FAULT_CONTROL` to a program that
//! holds and resumes fault injection when run with `--pause` and
//! `--unpause`. [`pause_faults`] and [`unpause_faults`] run it for the
//! stateful invariants a frontend declares with `pause_faults`, so no fault
//! lands in the middle of such a check; when the variable is unset or names
//! nothing that exists they do nothing.

use crate::backend::RunError;
use crate::settings::Output;
use crate::sys::FuzzSource;
use alloc::format;
use alloc::string::String;

/// The environment variable Antithesis sets for every process it runs.
const OUTPUT_DIR_VAR: &str = "ANTITHESIS_OUTPUT_DIR";

/// The file inside the output directory that Antithesis reads events from
/// when they cannot be sent through libvoidstar.
const SDK_FILE: &str = "sdk.jsonl";

/// Where Antithesis installs its instrumentation library, and where its
/// language SDKs load it from.
const VOIDSTAR_PATH: &str = "/usr/lib/libvoidstar.so";

/// The library's function returning 64 fuzzer-controlled bits per call,
/// the one every Antithesis SDK draws its randomness from.
const FUZZ_GET_RANDOM: &str = "fuzz_get_random";

/// The library's functions the Antithesis SDKs send each JSON event to,
/// then flush it with.
const FUZZ_JSON_DATA: &str = "fuzz_json_data";
const FUZZ_FLUSH: &str = "fuzz_flush";

/// The environment variable naming Antithesis's fault-control program.
#[cfg(any(unix, test))]
const FAULT_CONTROL_VAR: &str = "ANTITHESIS_FAULT_CONTROL";

/// The fault-control program's flag to hold fault injection.
const PAUSE_FLAG: &str = "--pause";

/// The fault-control program's flag to resume fault injection.
const UNPAUSE_FLAG: &str = "--unpause";

/// Ask Antithesis to stop injecting faults until [`unpause_faults`], by
/// running the program `ANTITHESIS_FAULT_CONTROL` names with `--pause`.
/// Does nothing when the variable is unset or names nothing that exists.
/// `Err` carries the message to report when the program fails.
pub(crate) fn pause_faults() -> Result<(), String> {
    fault_control(PAUSE_FLAG)
}

/// Resume fault injection held by [`pause_faults`], by running the program
/// `ANTITHESIS_FAULT_CONTROL` names with `--unpause`. Does nothing when the
/// variable is unset or names nothing that exists. `Err` carries the
/// message to report when the program fails.
pub(crate) fn unpause_faults() -> Result<(), String> {
    fault_control(UNPAUSE_FLAG)
}

#[cfg(unix)]
fn fault_control(flag: &str) -> Result<(), String> {
    fault_control_from(crate::sys::env_var, crate::sys::process::run, flag)
}

/// Antithesis runs only on Unix, so elsewhere the variable is ignored.
#[cfg(not(unix))]
fn fault_control(_flag: &str) -> Result<(), String> {
    Ok(())
}

/// [`pause_faults`] and [`unpause_faults`] with the environment read and
/// the program runner injected, so the inside-Antithesis path can be
/// unit-tested without mutating the process environment.
#[cfg(unix)]
fn fault_control_from(
    env: impl Fn(&str) -> Option<String>,
    run: impl Fn(&str, &[&str]) -> Result<i32, crate::sys::Error>,
    flag: &str,
) -> Result<(), String> {
    let Some(program) = env(FAULT_CONTROL_VAR) else {
        return Ok(());
    };
    if !crate::sys::fs::exists(&program) {
        return Ok(());
    }
    match run(&program, &[flag]) {
        Ok(0) => Ok(()),
        Ok(status) => Err(format!(
            "{FAULT_CONTROL_VAR}={program} {flag} exited with status {status}"
        )),
        Err(_) => Err(format!(
            "{FAULT_CONTROL_VAR}={program} {flag} could not be run, or did not exit normally"
        )),
    }
}

/// The fuzzer's entropy when running inside Antithesis: `fuzz_get_random`
/// from libvoidstar. `None` outside Antithesis, or inside it when the
/// library cannot be loaded, in which case the caller reads `/dev/urandom`
/// as before.
pub(crate) fn fuzz_source() -> Option<FuzzSource> {
    fuzz_source_from(crate::sys::env_var, VOIDSTAR_PATH)
}

/// [`fuzz_source`] with the environment read and the library path
/// injected, so the inside-Antithesis path can be unit-tested with a
/// stand-in library.
fn fuzz_source_from(env: impl Fn(&str) -> Option<String>, path: &str) -> Option<FuzzSource> {
    antithesis_output_dir_from(env)?;
    crate::sys::fuzz_source(path, FUZZ_GET_RANDOM)
}

/// Where a property test lives, as reported to Antithesis: the function, the
/// class, module or package enclosing it, and the source position.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TestLocation {
    pub(crate) function: String,
    pub(crate) class: String,
    pub(crate) file: String,
    pub(crate) begin_line: u32,
}

impl TestLocation {
    /// The assertion's identifier, which Antithesis groups evaluations by.
    fn assertion_id(&self) -> String {
        format!("{}::{} passes properties", self.class, self.function)
    }
}

/// Everything needed to report a verdict once it is known: the test's
/// location and the run's output, where a failure to write the report is
/// announced.
pub(crate) struct Reporter {
    location: TestLocation,
    output: Output,
}

impl Reporter {
    pub(crate) fn new(location: TestLocation, output: Output) -> Self {
        Reporter { location, output }
    }

    /// Report the test's verdict to Antithesis when running inside it;
    /// outside Antithesis this does nothing.
    pub(crate) fn report(&self, passed: bool) {
        report_with(sink(), &self.location, passed, &self.output);
    }
}

/// [`Reporter::report`] with the sink injected, so the inside-Antithesis
/// path can be unit-tested without mutating the process environment.
fn report_with(sink: Option<Sink>, location: &TestLocation, passed: bool, output: &Output) {
    let Some(sink) = sink else {
        return;
    };
    if let Err(path) = sink.send(&assertion_lines(location, passed)) {
        output.line(&format!(
            "Failed to write the Antithesis assertion for {} to {path}",
            location.assertion_id()
        ));
    }
}

/// Where events for Antithesis go: libvoidstar's `fuzz_json_data`, as the
/// Antithesis SDKs send them, or, when it cannot be loaded, the fallback
/// SDK's `sdk.jsonl` file at this path.
pub(crate) enum Sink {
    Voidstar(crate::sys::JsonSink),
    File(String),
}

/// This process's sink inside Antithesis; `None` outside it.
fn sink() -> Option<Sink> {
    sink_from(crate::sys::env_var, VOIDSTAR_PATH)
}

/// [`sink`] with the environment read and the library path injected.
fn sink_from(env: impl Fn(&str) -> Option<String>, voidstar_path: &str) -> Option<Sink> {
    let output_dir = antithesis_output_dir_from(env)?;
    Some(
        match crate::sys::json_sink(voidstar_path, FUZZ_JSON_DATA, FUZZ_FLUSH) {
            Some(sink) => Sink::Voidstar(sink),
            None => Sink::File(format!("{output_dir}/{SDK_FILE}")),
        },
    )
}

impl Sink {
    /// Send `events`, one JSON object per line. Fails with the path of the
    /// file it could not append to.
    fn send(&self, events: &str) -> Result<(), &str> {
        match self {
            Sink::Voidstar(sink) => {
                events.lines().for_each(|event| sink.send(event));
                Ok(())
            }
            Sink::File(path) => append(path, events).map_err(|_| path.as_str()),
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn append(path: &str, text: &str) -> Result<(), crate::sys::Error> {
    crate::sys::fs::append(path, text.as_bytes())
}

#[cfg(target_family = "wasm")]
fn append(_path: &str, _text: &str) -> Result<(), crate::sys::Error> {
    Err(crate::sys::Error)
}

/// The two lines reporting one verdict, each terminated by a newline: the
/// declaration of the assertion (`hit: false`), which registers it with
/// Antithesis whether or not it is ever evaluated, then its evaluation
/// (`hit: true`) with `passed` as the condition.
fn assertion_lines(location: &TestLocation, passed: bool) -> String {
    let id = json_string(&location.assertion_id());
    let location = format!(
        "{{\"class\":{},\"function\":{},\"file\":{},\"begin_line\":{},\"begin_column\":0}}",
        json_string(&location.class),
        json_string(&location.function),
        json_string(&location.file),
        location.begin_line,
    );
    let line = |hit: bool, condition: bool| {
        format!(
            "{{\"antithesis_assert\":{{\"hit\":{hit},\"must_hit\":true,\
             \"assert_type\":\"always\",\"display_type\":\"Always\",\
             \"condition\":{condition},\"id\":{id},\"message\":{id},\
             \"location\":{location}}}}}\n"
        )
    };
    let mut lines = line(false, false);
    lines.push_str(&line(true, passed));
    lines
}

/// `s` as a JSON string literal, quotes included.
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether the process appears to be running inside Antithesis, judged by
/// the presence of `ANTITHESIS_OUTPUT_DIR` alone. Used to pick settings
/// defaults; the directory itself is validated at run start by
/// [`check_environment`].
pub(crate) fn antithesis_env_var_set() -> bool {
    antithesis_env_var_set_from(crate::sys::env_var)
}

/// [`antithesis_env_var_set`] with the environment read injected, for use in
/// profile selection where the whole environment is injected together.
pub(crate) fn antithesis_env_var_set_from(env: impl Fn(&str) -> Option<String>) -> bool {
    antithesis_output_dir_from(env).is_some()
}

/// Fail if the process claims to be inside Antithesis but the output
/// directory it names does not exist. Outside Antithesis this is a no-op.
pub(crate) fn check_environment() -> Result<(), RunError> {
    #[cfg(target_family = "wasm")]
    return Ok(());

    #[cfg(not(target_family = "wasm"))]
    check_environment_from(crate::sys::env_var)
}

/// `ANTITHESIS_OUTPUT_DIR` as seen through `env`, or `None` outside
/// Antithesis. Always `None` on Windows, where Antithesis does not run, so
/// a stray variable there cannot switch on Antithesis behaviour.
fn antithesis_output_dir_from(env: impl Fn(&str) -> Option<String>) -> Option<String> {
    env(OUTPUT_DIR_VAR).filter(|_| !cfg!(windows))
}

/// [`check_environment`] with the environment read injected, so the
/// inside-Antithesis path can be unit-tested without mutating the process
/// environment.
#[cfg(not(target_family = "wasm"))]
fn check_environment_from(env: impl Fn(&str) -> Option<String>) -> Result<(), RunError> {
    match antithesis_output_dir_from(env) {
        Some(output_dir) => check_antithesis_output_dir(&output_dir),
        None => Ok(()),
    }
}

/// Validate the directory `ANTITHESIS_OUTPUT_DIR` points at. A missing
/// directory is a configuration error in how the process was launched —
/// reported as a run-level [`RunError::UsageError`], not an internal
/// invariant. Split from the env read so it can be unit-tested without
/// mutating the process environment.
#[cfg(not(target_family = "wasm"))]
fn check_antithesis_output_dir(output_dir: &str) -> Result<(), RunError> {
    if !crate::sys::fs::exists(output_dir) {
        return Err(RunError::UsageError(format!(
            "Expected {OUTPUT_DIR_VAR}={output_dir} to exist when running inside of Antithesis"
        )));
    }
    Ok(())
}

/// The directory Antithesis mounts in every container, holding the files
/// that report its rollouts.
const ROLLOUTS_DIR: &str = "/opt/antithesis/rollouts";

/// The file in [`ROLLOUTS_DIR`] that Antithesis touches (opens for
/// writing, sets its modification time and closes) at the start of every
/// rollout. Antithesis sets its modification time to 0 at boot, so a
/// later one means the setup complete snapshot has been taken.
const ROLLOUT_FILE: &str = "new";

/// The lifecycle event telling Antithesis that setup is over, so it may
/// snapshot the system and start timelines from it.
#[cfg(unix)]
const SETUP_COMPLETE_LINE: &str =
    "{\"antithesis_setup\":{\"status\":\"complete\",\"details\":null}}\n";

/// Tell Antithesis that setup is over, then block until the first
/// Antithesis rollout starts, which marks the start of the fuzzing
/// campaign (on tenants running Antithesis 69 or later). Outside
/// Antithesis nothing happens, and without [`ROLLOUT_FILE`], as on older
/// tenants or under `snouty validate`, there is no wait. A failure to
/// report or to watch is logged, and ends the call without waiting.
#[cfg(unix)]
pub(crate) fn setup_complete() {
    setup_complete_in(sink(), ROLLOUTS_DIR);
}

#[cfg(not(unix))]
pub(crate) fn setup_complete() {}

/// [`setup_complete`] with the sink and the rollouts directory `dir`
/// injected, for tests.
#[cfg(unix)]
fn setup_complete_in(sink: Option<Sink>, dir: &str) {
    let Some(sink) = sink else {
        return;
    };
    if let Err(path) = sink.send(SETUP_COMPLETE_LINE) {
        crate::sys::stderr_line(&format!(
            "Failed to report setup complete to Antithesis in {path}, so not waiting for \
             the first rollout"
        ));
        return;
    }
    let rollout_file = format!("{dir}/{ROLLOUT_FILE}");
    if modified(&rollout_file).is_none() {
        return;
    }
    let waited = crate::sys::DirWatch::new(dir).and_then(|watch| {
        while modified(&rollout_file) == Some(0) {
            watch.wait()?;
        }
        Ok(())
    });
    waited.unwrap_or_else(|_| crate::sys::stderr_line(&watch_failed(dir)));
}

/// The message for a failure to watch, or read the watch on, `dir`.
#[cfg(unix)]
fn watch_failed(dir: &str) -> String {
    format!("Could not watch {dir} for Antithesis rollouts, so not waiting for the first rollout")
}

/// The modification time of the file at `path` in nanoseconds since the
/// Unix epoch, if it can be read.
#[cfg(unix)]
fn modified(path: &str) -> Option<i128> {
    crate::sys::fs::modified(path).ok()
}

#[cfg(not(unix))]
fn modified(_path: &str) -> Option<i128> {
    None
}

/// One state machine's view of the Antithesis rollouts: the modification
/// time of [`ROLLOUT_FILE`] when it last looked, which Antithesis changes
/// at the start of every rollout.
pub(crate) struct NewRollouts {
    rollout_file: Option<String>,
    modified: Option<i128>,
}

impl NewRollouts {
    /// The rollouts of this process: none outside Antithesis.
    pub(crate) fn of_process() -> NewRollouts {
        NewRollouts::of(
            antithesis_output_dir_from(crate::sys::env_var)
                .map(|_| format!("{ROLLOUTS_DIR}/{ROLLOUT_FILE}")),
        )
    }

    /// The rollouts reported by `rollout_file`, or none.
    pub(crate) fn of(rollout_file: Option<String>) -> NewRollouts {
        NewRollouts {
            rollout_file,
            modified: None,
        }
    }

    /// Whether the rollout file's modification time has changed since the
    /// last call: whether a rollout has started since then. The first call
    /// reports any rollout so far.
    pub(crate) fn take(&mut self) -> bool {
        let Some(rollout_file) = &self.rollout_file else {
            return false;
        };
        let modified = modified(rollout_file);
        let changed = modified != self.modified;
        self.modified = modified;
        changed
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
#[path = "../tests/embedded/antithesis_tests.rs"]
mod tests;
