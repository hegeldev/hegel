//! The [Antithesis](https://antithesis.com/) integration: detecting that the
//! process runs inside Antithesis, drawing entropy from its fuzzer, and
//! reporting each test's verdict to it.
//!
//! Antithesis sets `ANTITHESIS_OUTPUT_DIR` for every process it runs and
//! collects assertions from the `sdk.jsonl` file inside that directory, one
//! JSON object per line in the format its language SDKs write. libhegel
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
use crate::sys::sync::{Lazy, Mutex};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;

/// The environment variable Antithesis sets for every process it runs.
const OUTPUT_DIR_VAR: &str = "ANTITHESIS_OUTPUT_DIR";

/// The file inside the output directory that Antithesis reads assertions
/// from.
const SDK_FILE: &str = "sdk.jsonl";

/// Where Antithesis installs its instrumentation library, and where its
/// language SDKs load it from.
const VOIDSTAR_PATH: &str = "/usr/lib/libvoidstar.so";

/// The library's function returning 64 fuzzer-controlled bits per call,
/// the one every Antithesis SDK draws its randomness from.
const FUZZ_GET_RANDOM: &str = "fuzz_get_random";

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
        report_with(crate::sys::env_var, &self.location, passed, &self.output);
    }
}

/// [`Reporter::report`] with the environment read injected, so the
/// inside-Antithesis path can be unit-tested without mutating the process
/// environment.
fn report_with(
    env: impl Fn(&str) -> Option<String>,
    location: &TestLocation,
    passed: bool,
    output: &Output,
) {
    let Some(output_dir) = antithesis_output_dir_from(env) else {
        return;
    };
    let path = format!("{output_dir}/{SDK_FILE}");
    if append(&path, &assertion_lines(location, passed)).is_err() {
        output.line(&format!(
            "Failed to write the Antithesis assertion for {} to {path}",
            location.assertion_id()
        ));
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

#[cfg(not(target_family = "wasm"))]
/// The directory Antithesis mounts in every container, holding the files
/// that report its rollouts.
const ROLLOUTS_DIR: &str = "/opt/antithesis/rollouts";

/// The file in [`ROLLOUTS_DIR`] that Antithesis touches (opens for
/// writing, sets its modification time and closes) at the start of every
/// rollout. Antithesis sets its modification time to 0 at boot, so a
/// later one means the setup complete snapshot has been taken.
const ROLLOUT_FILE: &str = "new";

#[cfg(not(target_family = "wasm"))]
/// The lifecycle event telling Antithesis that setup is over, so it may
/// snapshot the system and start timelines from it.
const SETUP_COMPLETE_LINE: &str =
    "{\"antithesis_setup\":{\"status\":\"complete\",\"details\":null}}\n";

/// The rollouts this process has seen, shared by every state machine in it.
static PROCESS_ROLLOUTS: Lazy<Arc<Rollouts>> = Lazy::new(|| Arc::new(Rollouts::default()));

/// Tell Antithesis that setup is over, then block until Antithesis starts
/// the first rollout from the snapshot it takes. Outside Antithesis nothing
/// is reported, and without the rollouts directory (as under
/// `snouty validate`) there is no wait.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn setup_complete() -> Result<(), String> {
    let output_dir = antithesis_output_dir_from(crate::sys::env_var);
    PROCESS_ROLLOUTS.setup_complete(output_dir.as_deref(), ROLLOUTS_DIR)
}

#[cfg(target_family = "wasm")]
pub(crate) fn setup_complete() -> Result<(), String> {
    Ok(())
}

/// A watch on the rollout file, armed by the first [`setup_complete`], and
/// a number that changes whenever a rollout has started.
pub(crate) struct Rollouts {
    state: Mutex<RolloutState>,
}

impl Default for Rollouts {
    fn default() -> Rollouts {
        Rollouts {
            state: Mutex::new(RolloutState::default()),
        }
    }
}

#[derive(Default)]
struct RolloutState {
    watch: Option<crate::sys::DirWatch>,
    generation: u64,
}

/// The message for a failure to watch, or read the watch on, `dir`.
#[cfg(not(target_family = "wasm"))]
fn watch_failed(dir: &str) -> impl FnOnce(crate::sys::Error) -> String + '_ {
    move |_| format!("Could not watch {dir} for Antithesis rollouts")
}

/// Whether Antithesis has started the first rollout: it has touched
/// [`ROLLOUT_FILE`] in `dir` since setting its modification time to 0 at
/// boot.
#[cfg(unix)]
fn first_rollout_started(dir: &str) -> bool {
    crate::sys::fs::modified_at_epoch(&format!("{dir}/{ROLLOUT_FILE}")) == Ok(false)
}

#[cfg(all(not(unix), not(target_family = "wasm")))]
fn first_rollout_started(_dir: &str) -> bool {
    true
}

impl Rollouts {
    /// [`setup_complete`] with the output directory and the rollouts
    /// directory `dir` injected, for tests. The watch is armed before
    /// setup complete is reported, so the first rollout cannot be missed.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn setup_complete(&self, output_dir: Option<&str>, dir: &str) -> Result<(), String> {
        let Some(output_dir) = output_dir else {
            return Ok(());
        };
        if !crate::sys::fs::exists(dir) {
            return report_setup_complete(output_dir);
        }
        let mut state = self.state.lock();
        let watch = match state.watch.take() {
            Some(watch) => watch,
            None => crate::sys::DirWatch::new(dir).map_err(watch_failed(dir))?,
        };
        let result = report_setup_complete(output_dir).and_then(|()| {
            while !first_rollout_started(dir) {
                watch.wait(&[ROLLOUT_FILE]).map_err(watch_failed(dir))?;
            }
            Ok(())
        });
        state.watch = Some(watch);
        result
    }

    /// A number that changes whenever a rollout has started since the last
    /// call. It is not a count of rollouts: the kernel merges identical
    /// queued events, so rollouts that start between two calls advance it
    /// once. `None` while another thread holds the state, such as one
    /// blocked in [`setup_complete`], so that a machine never waits behind
    /// it; any rollout stays queued for a later call.
    fn generation(&self) -> Option<u64> {
        let mut state = self.state.try_lock()?;
        let rolled_out = state
            .watch
            .as_ref()
            .is_some_and(|watch| watch.drain(ROLLOUT_FILE).unwrap_or(false));
        if rolled_out {
            state.generation += 1;
        }
        Some(state.generation)
    }
}

/// Append the setup complete event to the SDK file in `output_dir`.
#[cfg(not(target_family = "wasm"))]
fn report_setup_complete(output_dir: &str) -> Result<(), String> {
    let path = format!("{output_dir}/{SDK_FILE}");
    append(&path, SETUP_COMPLETE_LINE)
        .map_err(|_| format!("Failed to report setup complete to Antithesis in {path}"))
}

/// One state machine's view of the process's rollouts.
pub(crate) struct NewRollouts {
    rollouts: Arc<Rollouts>,
    generation_seen: u64,
}

impl NewRollouts {
    /// A view of this process's rollouts.
    pub(crate) fn of_process() -> NewRollouts {
        NewRollouts::of(PROCESS_ROLLOUTS.clone())
    }

    /// A view of `rollouts`.
    pub(crate) fn of(rollouts: Arc<Rollouts>) -> NewRollouts {
        NewRollouts {
            rollouts,
            generation_seen: 0,
        }
    }

    /// Whether a rollout has started since the last call. The first call
    /// reports any rollout seen so far.
    pub(crate) fn take(&mut self) -> bool {
        let Some(generation) = self.rollouts.generation() else {
            return false;
        };
        let changed = generation != self.generation_seen;
        self.generation_seen = generation;
        changed
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
#[path = "../tests/embedded/antithesis_tests.rs"]
mod tests;
