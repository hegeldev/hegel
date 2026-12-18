#![cfg(unix)]

use hegel::antithesis::setup_complete;
use tempfile::TempDir;

#[test]
fn setup_complete_does_nothing_outside_antithesis_and_panics_when_it_cannot_report() {
    setup_complete();

    let output = TempDir::new().unwrap();
    std::fs::create_dir(output.path().join("sdk.jsonl")).unwrap();
    unsafe { std::env::set_var("ANTITHESIS_OUTPUT_DIR", output.path()) };
    let message = *std::panic::catch_unwind(setup_complete)
        .unwrap_err()
        .downcast::<String>()
        .unwrap();
    assert!(
        message.contains("Failed to report setup complete to Antithesis"),
        "{message}"
    );
}
