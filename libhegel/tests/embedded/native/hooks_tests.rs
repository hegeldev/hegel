use super::*;
use crate::antithesis::Rollouts;
use alloc::string::ToString;
use alloc::sync::Arc;
use std::path::{Path, PathBuf};

pub(crate) fn lifecycle(
    output_dir: Option<&Path>,
    fault_control: Option<&Path>,
    rollouts_dir: &Path,
) -> Lifecycle {
    let output_dir = output_dir.map(|dir| dir.to_str().unwrap().to_string());
    let fault_control = fault_control.map(|program| program.to_str().unwrap().to_string());
    let env = move |name: &str| match name {
        "ANTITHESIS_OUTPUT_DIR" => output_dir.clone(),
        "ANTITHESIS_FAULT_CONTROL" => fault_control.clone(),
        _ => None,
    };
    Lifecycle::from_env(
        env,
        rollouts_dir.to_str().unwrap(),
        Arc::new(Rollouts::default()),
    )
}

pub(crate) fn outside_antithesis() -> Lifecycle {
    lifecycle(None, None, Path::new("/unused"))
}

/// A fault-control program in `dir` that logs each flag it is run with to
/// the returned log file. A child shell writes it, so no sibling test's
/// fork can hold it open for writing when it runs.
pub(crate) fn fault_control_program(dir: &Path) -> (PathBuf, PathBuf) {
    let program = dir.join("fault-control");
    let log = dir.join("faults.log");
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$1\" >> {}", log.display());
    let write = "printf '%s\\n' \"$2\" > \"$1\" && chmod 755 \"$1\"";
    let args = ["-c", write, "sh", program.to_str().unwrap(), &script];
    assert_eq!(crate::sys::process::run("/bin/sh", &args).unwrap(), 0);
    (program, log)
}

pub(crate) fn read_or_empty(path: &Path) -> std::string::String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Touch `rollout_file` once `sdk_file` reports setup complete, as
/// Antithesis starts the first rollout after the snapshot.
pub(crate) fn start_rollout_after_setup_complete(
    sdk_file: PathBuf,
    rollout_file: PathBuf,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !read_or_empty(&sdk_file).contains("antithesis_setup") {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::fs::write(&rollout_file, b"").unwrap();
    })
}

fn hooks(names: &[&str]) -> Hooks {
    let mut hooks = Hooks::new();
    for name in names {
        hooks.add(name, "callback").unwrap();
    }
    hooks
}

fn hand_out_all(hooks: &mut Hooks, lifecycle: &Lifecycle) -> Vec<i64> {
    let mut order = Vec::new();
    while let Some(index) = hooks.next(lifecycle).unwrap() {
        order.push(index);
    }
    order
}

#[test]
fn hooks_are_handed_out_run_setup_first_then_timeline_setup() {
    let mut hooks = hooks(&[TIMELINE_SETUP, RUN_SETUP, TIMELINE_SETUP, RUN_SETUP]);
    assert!(!hooks.finished());
    let lifecycle = outside_antithesis();
    assert_eq!(hand_out_all(&mut hooks, &lifecycle), [1, 3, 0, 2]);
    assert!(hooks.finished());
    assert_eq!(hooks.next(&lifecycle).unwrap(), None);
}

#[test]
fn no_hooks_are_finished_before_they_start() {
    let mut hooks = Hooks::new();
    assert!(hooks.finished());
    assert_eq!(hooks.next(&outside_antithesis()).unwrap(), None);
}

#[test]
fn an_unknown_hook_name_is_rejected_with_the_known_names() {
    let mut hooks = hooks(&[RUN_SETUP]);
    let Err(EngineError::InvalidArgument(message)) = hooks.add("antithesis:run:setpu", "connect")
    else {
        panic!("an unknown hook name was accepted");
    };
    assert!(message.contains("\"antithesis:run:setpu\" for callback 1 (connect)"));
    assert!(message.contains("antithesis:run:setup, antithesis:timeline:setup"));
}

#[test]
fn hooks_cannot_be_added_once_they_have_begun_to_run() {
    let mut hooks = hooks(&[RUN_SETUP]);
    hooks.next(&outside_antithesis()).unwrap();
    assert!(matches!(
        hooks.add(RUN_SETUP, "late"),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn faults_are_paused_once_around_all_timeline_setup_hooks() {
    let dir = tempfile::TempDir::new().unwrap();
    let (program, log) = fault_control_program(dir.path());
    let lifecycle = lifecycle(None, Some(&program), Path::new("/unused"));
    let mut hooks = hooks(&[TIMELINE_SETUP, RUN_SETUP, TIMELINE_SETUP]);
    assert_eq!(hooks.next(&lifecycle).unwrap(), Some(1));
    assert_eq!(read_or_empty(&log), "");
    assert_eq!(hooks.next(&lifecycle).unwrap(), Some(0));
    assert_eq!(read_or_empty(&log), "--pause\n");
    assert_eq!(hooks.next(&lifecycle).unwrap(), Some(2));
    assert_eq!(read_or_empty(&log), "--pause\n");
    assert_eq!(hooks.next(&lifecycle).unwrap(), None);
    assert_eq!(read_or_empty(&log), "--pause\n--unpause\n");
}

#[test]
fn run_setup_hooks_alone_never_pause_faults() {
    let dir = tempfile::TempDir::new().unwrap();
    let (program, log) = fault_control_program(dir.path());
    let lifecycle = lifecycle(None, Some(&program), Path::new("/unused"));
    let mut hooks = hooks(&[RUN_SETUP]);
    assert_eq!(hand_out_all(&mut hooks, &lifecycle), [0]);
    hooks.abandon(&lifecycle);
    assert_eq!(read_or_empty(&log), "");
}

#[test]
fn abandoning_a_timeline_setup_hook_unpauses_faults_once() {
    let dir = tempfile::TempDir::new().unwrap();
    let (program, log) = fault_control_program(dir.path());
    let lifecycle = lifecycle(None, Some(&program), Path::new("/unused"));
    let mut hooks = hooks(&[TIMELINE_SETUP]);
    assert_eq!(hooks.next(&lifecycle).unwrap(), Some(0));
    hooks.abandon(&lifecycle);
    hooks.abandon(&lifecycle);
    assert_eq!(read_or_empty(&log), "--pause\n--unpause\n");
}

#[test]
fn a_failing_fault_control_program_fails_the_hooks() {
    let dir = tempfile::TempDir::new().unwrap();
    let program = dir.path().join("fault-control");
    std::fs::write(&program, b"").unwrap();
    let lifecycle = lifecycle(None, Some(&program), Path::new("/unused"));
    assert!(matches!(
        hooks(&[TIMELINE_SETUP]).next(&lifecycle),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn timeline_setup_hooks_need_rollouts_inside_antithesis() {
    let output = tempfile::TempDir::new().unwrap();
    let lifecycle = lifecycle(
        Some(output.path()),
        None,
        Path::new("/no/such/rollouts/dir/for/hegel/tests"),
    );
    let Err(EngineError::InvalidArgument(message)) = hooks(&[TIMELINE_SETUP]).next(&lifecycle)
    else {
        panic!("timeline setup hooks ran without rollouts");
    };
    assert!(message.starts_with("Hegel's antithesis:timeline:setup hooks require Antithesis"));
}

#[test]
fn hooks_that_fail_to_start_stay_failed() {
    let output = tempfile::TempDir::new().unwrap();
    let lifecycle = lifecycle(
        Some(output.path()),
        None,
        Path::new("/no/such/rollouts/dir/for/hegel/tests"),
    );
    let mut hooks = hooks(&[TIMELINE_SETUP]);
    assert!(hooks.next(&lifecycle).is_err());
    let Err(EngineError::InvalidArgument(message)) = hooks.next(&lifecycle) else {
        panic!("failed hooks handed out a callback");
    };
    assert!(message.contains("failed to start"));
    assert!(hooks.add(RUN_SETUP, "late").is_err());
    assert!(!hooks.finished());
}

#[test]
fn an_unwritable_sdk_file_fails_the_hooks() {
    let rollouts = tempfile::TempDir::new().unwrap();
    let lifecycle = lifecycle(
        Some(Path::new("/no/such/output/dir/for/hegel/tests")),
        None,
        rollouts.path(),
    );
    let mut hooks = hooks(&[RUN_SETUP]);
    assert_eq!(hooks.next(&lifecycle).unwrap(), Some(0));
    assert!(matches!(
        hooks.next(&lifecycle),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn inside_antithesis_timeline_setup_waits_for_the_first_rollout() {
    let output = tempfile::TempDir::new().unwrap();
    let rollouts = tempfile::TempDir::new().unwrap();
    let lifecycle = lifecycle(Some(output.path()), None, rollouts.path());
    let mut hooks = hooks(&[RUN_SETUP, TIMELINE_SETUP]);
    let sdk_file = output.path().join("sdk.jsonl");
    assert_eq!(hooks.next(&lifecycle).unwrap(), Some(0));
    assert_eq!(read_or_empty(&sdk_file), "");
    let antithesis =
        start_rollout_after_setup_complete(sdk_file.clone(), rollouts.path().join("new"));
    assert_eq!(hooks.next(&lifecycle).unwrap(), Some(1));
    antithesis.join().unwrap();
    assert_eq!(
        read_or_empty(&sdk_file),
        "{\"antithesis_setup\":{\"status\":\"complete\",\"details\":null}}\n"
    );
    assert_eq!(hooks.next(&lifecycle).unwrap(), None);
}
