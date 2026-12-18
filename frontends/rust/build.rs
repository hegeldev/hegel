fn main() {
    println!("cargo::rustc-check-cfg=cfg(hegel_instrumented)");
    println!("cargo::rerun-if-env-changed=CARGO_ENCODED_RUSTFLAGS");
    println!("cargo::rerun-if-env-changed=HEGEL_COVERAGE_FORCE");
    println!("cargo::rerun-if-env-changed=__CARGO_LLVM_COV_RUSTC_WRAPPER_RUSTFLAGS");
    let forced = std::env::var("HEGEL_COVERAGE_FORCE").is_ok_and(|v| !v.is_empty() && v != "0");
    let flags = std::env::var("CARGO_ENCODED_RUSTFLAGS").unwrap_or_default();
    let wrapped = std::env::var("__CARGO_LLVM_COV_RUSTC_WRAPPER_RUSTFLAGS")
        .is_ok_and(|v| v.contains("instrument-coverage"));
    if std::env::var_os("CARGO_FEATURE_COVERAGE").is_some()
        && (forced || wrapped || instrumented(&flags))
    {
        println!("cargo::rustc-cfg=hegel_instrumented");
    }
}

fn instrumented(encoded: &str) -> bool {
    let flags: Vec<&str> = encoded.split('\x1f').collect();
    let mut enabled = false;
    let mut i = 0;
    while i < flags.len() {
        let value = if let Some(rest) = flags[i].strip_prefix("-Cinstrument-coverage") {
            Some(rest)
        } else if flags[i] == "-C" && i + 1 < flags.len() {
            i += 1;
            flags[i].strip_prefix("instrument-coverage")
        } else {
            None
        };
        if let Some(value) = value {
            let value = value.trim_start_matches('=').to_ascii_lowercase();
            enabled = !matches!(value.as_str(), "no" | "off" | "false" | "n" | "0");
        }
        i += 1;
    }
    enabled
}
