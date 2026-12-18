#![cfg(unix)]

use hegel::antithesis::setup_complete;
use tempfile::TempDir;

#[test]
fn setup_complete_returns_when_it_cannot_report() {
    let output = TempDir::new().unwrap();
    std::fs::create_dir(output.path().join("sdk.jsonl")).unwrap();
    unsafe { std::env::set_var("ANTITHESIS_OUTPUT_DIR", output.path()) };
    setup_complete();
}
