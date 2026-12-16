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
use alloc::string::{String, ToString};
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

/// The directory Antithesis mounts in every container, holding the files
/// that report its rollouts.
const ROLLOUTS_DIR: &str = "/opt/antithesis/rollouts";

/// The file in [`ROLLOUTS_DIR`] that Antithesis touches (opens for
/// writing and closes) at the start of every rollout.
const ROLLOUT_FILE: &str = "new";

/// The file in [`ROLLOUTS_DIR`] that Antithesis creates, once, when it has
/// taken the setup complete snapshot and starts the first rollout. Older
/// releases do not create it, so the first touch of [`ROLLOUT_FILE`] also
/// counts.
const FIRST_ROLLOUT_FILE: &str = "first";

/// The first Antithesis release that provides [`ROLLOUTS_DIR`].
const ROLLOUTS_MIN_ANTITHESIS_VERSION: &str = "69.2";

/// The lifecycle event telling Antithesis that run setup is over, so it
/// may snapshot the system and start timelines from it.
const SETUP_COMPLETE_LINE: &str =
    "{\"antithesis_setup\":{\"status\":\"complete\",\"details\":null}}\n";

/// The rollouts this process has seen, shared by every state machine in it.
static PROCESS_ROLLOUTS: Lazy<Arc<Rollouts>> = Lazy::new(|| Arc::new(Rollouts::default()));

/// A watch on the rollout file, armed once, and its generation.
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
    dir: String,
    generation: u64,
}

/// Whether Antithesis has created [`FIRST_ROLLOUT_FILE`] in `dir`.
#[cfg(not(target_family = "wasm"))]
fn first_rollout_started(dir: &str) -> bool {
    crate::sys::fs::exists(&format!("{dir}/{FIRST_ROLLOUT_FILE}"))
}

#[cfg(target_family = "wasm")]
fn first_rollout_started(_dir: &str) -> bool {
    false
}

/// The message for a failure to watch, or read the watch on, `dir`.
fn watch_failed(dir: &str) -> impl FnOnce(crate::sys::Error) -> String + '_ {
    move |_| format!("Could not watch {dir} for Antithesis rollouts")
}

impl Rollouts {
    /// Watch `dir` for rollouts, unless an earlier machine already does.
    fn arm(&self, dir: &str) -> Result<(), String> {
        let mut state = self.state.lock();
        if state.watch.is_none() {
            let watch = crate::sys::DirWatch::new(dir).map_err(watch_failed(dir))?;
            state.watch = Some(watch);
            state.dir = dir.to_string();
        }
        Ok(())
    }

    /// Block until the first rollout, unless one has already been seen or
    /// nothing is watching. Antithesis creating [`FIRST_ROLLOUT_FILE`] ends
    /// the wait, as does, on older releases, its first touch of
    /// [`ROLLOUT_FILE`]. When the file already exists, as for a process
    /// started after the snapshot, there is no wait.
    fn wait_for_first(&self) -> Result<(), String> {
        let mut state = self.state.lock();
        if state.generation > 0 {
            return Ok(());
        }
        let Some(watch) = &state.watch else {
            return Ok(());
        };
        if !first_rollout_started(&state.dir) {
            watch
                .wait(&[FIRST_ROLLOUT_FILE, ROLLOUT_FILE])
                .map_err(watch_failed(&state.dir))?;
        }
        state.generation += 1;
        Ok(())
    }

    /// A number that changes whenever a rollout has started since the last
    /// call. It is not a count of rollouts: the kernel merges identical
    /// queued events, so rollouts that start between two calls advance it
    /// once. `None` while another thread holds the state, such as one
    /// blocked waiting for the first rollout, so that a machine never waits
    /// behind it; any rollout stays queued for a later call.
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

/// What a state machine's hooks need from Antithesis: whether the process
/// runs inside it, where to report setup complete, how to pause faults,
/// and the rollouts. Read from the environment when the machine is
/// created.
#[derive(Clone)]
pub(crate) struct Lifecycle {
    output_dir: Option<String>,
    #[cfg(unix)]
    fault_control: Option<String>,
    rollouts_dir: String,
    rollouts: Arc<Rollouts>,
    generation_seen: u64,
}

impl Lifecycle {
    /// The lifecycle of this process.
    pub(crate) fn from_process() -> Lifecycle {
        Lifecycle::from_env(crate::sys::env_var, ROLLOUTS_DIR, PROCESS_ROLLOUTS.clone())
    }

    /// [`Lifecycle::from_process`] with the environment read, the rollouts
    /// directory and the rollout state injected, for tests.
    pub(crate) fn from_env(
        env: impl Fn(&str) -> Option<String>,
        rollouts_dir: &str,
        rollouts: Arc<Rollouts>,
    ) -> Lifecycle {
        Lifecycle {
            output_dir: antithesis_output_dir_from(&env),
            #[cfg(unix)]
            fault_control: env(FAULT_CONTROL_VAR),
            rollouts_dir: rollouts_dir.to_string(),
            rollouts,
            generation_seen: 0,
        }
    }

    /// Get ready to run hooks: inside Antithesis, start watching for
    /// rollouts. Without the rollouts directory, as outside Antithesis or
    /// under `snouty validate`, there is a single timeline: nothing is
    /// watched, and the timeline setup hooks run right after the run setup
    /// hooks. Inside Antithesis that gets a warning when `timeline_hooks`
    /// are declared, since every timeline then shares their effects.
    pub(crate) fn prepare(&self, timeline_hooks: bool) -> Result<(), String> {
        if self.output_dir.is_none() {
            return Ok(());
        }
        if !self.rollouts_available() {
            if timeline_hooks {
                crate::sys::stderr_line(&self.missing_rollouts_warning());
            }
            return Ok(());
        }
        self.rollouts.arm(&self.rollouts_dir)
    }

    /// The warning for timeline setup hooks inside an Antithesis without
    /// the rollouts directory.
    fn missing_rollouts_warning(&self) -> String {
        format!(
            "warning: {} does not exist, so Hegel runs the antithesis:timeline:setup hooks \
             once, before Antithesis starts any timeline, and every timeline shares their \
             effects. Antithesis provides it from version {ROLLOUTS_MIN_ANTITHESIS_VERSION}; \
             `snouty validate` does not provide it.",
            self.rollouts_dir
        )
    }

    #[cfg(not(target_family = "wasm"))]
    fn rollouts_available(&self) -> bool {
        crate::sys::fs::exists(&self.rollouts_dir)
    }

    #[cfg(target_family = "wasm")]
    fn rollouts_available(&self) -> bool {
        false
    }

    /// Tell Antithesis that run setup is over. Nothing happens outside
    /// Antithesis.
    pub(crate) fn setup_complete(&self) -> Result<(), String> {
        let Some(output_dir) = &self.output_dir else {
            return Ok(());
        };
        let path = format!("{output_dir}/{SDK_FILE}");
        append(&path, SETUP_COMPLETE_LINE)
            .map_err(|_| format!("Failed to report setup complete to Antithesis in {path}"))
    }

    /// Block until the first rollout starts, when [`Lifecycle::prepare`]
    /// started watching for one and none has been seen yet: until
    /// Antithesis creates `rollouts/first`, or on older releases first
    /// touches `rollouts/new`. No wait when `first` already exists.
    pub(crate) fn wait_for_first_rollout(&self) -> Result<(), String> {
        self.rollouts.wait_for_first()
    }

    /// Whether a rollout has started since the last call, so the machine
    /// should re-randomize. The first call reports any rollout seen so far.
    pub(crate) fn take_rerandomize(&mut self) -> bool {
        let Some(generation) = self.rollouts.generation() else {
            return false;
        };
        let changed = generation != self.generation_seen;
        self.generation_seen = generation;
        changed
    }

    /// Ask Antithesis to stop injecting faults; see [`pause_faults`].
    pub(crate) fn pause_faults(&self) -> Result<(), String> {
        self.fault_control(PAUSE_FLAG)
    }

    /// Resume fault injection; see [`unpause_faults`].
    pub(crate) fn unpause_faults(&self) -> Result<(), String> {
        self.fault_control(UNPAUSE_FLAG)
    }

    #[cfg(unix)]
    fn fault_control(&self, flag: &str) -> Result<(), String> {
        let env = |_: &str| self.fault_control.clone();
        fault_control_from(env, crate::sys::process::run, flag)
    }

    #[cfg(not(unix))]
    fn fault_control(&self, _flag: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
#[path = "../tests/embedded/antithesis_tests.rs"]
mod tests;
