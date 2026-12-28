use std::io::IsTerminal;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let preset = std::env::var("HEGEL_REPORT").ok();
    let templates = std::env::var_os("HEGEL_REPORT_TEMPLATES").map(Into::into);
    let (text, code) = hegel::report::run_cli(
        &args,
        preset.as_deref(),
        templates,
        std::io::stdout().is_terminal(),
    );
    if code == 0 {
        println!("{text}");
    } else {
        eprintln!("{text}");
    }
    std::process::exit(code);
}
