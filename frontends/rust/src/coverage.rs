//! Coverage of each observed test case, read from the LLVM profile counters
//! of a binary built with `-C instrument-coverage` (the `coverage` feature).
//!
//! Before an observed test case the counters of the tracked functions are
//! copied, and after it they are compared. Each counter's increase is put in
//! one of eight buckets (1, 2, 3, 4–7, 8–15, 16–31, 32–127, 128+). A bucket
//! no earlier test case of the run reached is a new feature, recorded under
//! the case's `metadata.coverage`. The run writes its cumulative profile to
//! `<observability dir>/coverage/` every few seconds and at its end, and
//! adds a `Hegel Coverage` info record when it starts and when it finishes,
//! so a run that crashed is one with no finished record.
//!
//! Counters belong to the process, so the coverage of a test case is only its
//! own when nothing else runs in the process: one test per process (cargo
//! nextest) or one test thread.

use crate::ffi::RunHandle;
use crate::observability::push_json_string;
use std::fmt::Write;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const TITLE: &str = "Hegel Coverage";
const NEW_IDS: usize = 16;
const NEVER_REACHED: usize = 50;
const CHECKPOINT_CASES: u64 = 1000;
const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(5);

/// Crates whose code is hegel's own or one of its dependencies'; their
/// counters move with the engine, not with the code under test.
const ENGINE_CRATES: &[&str] = &[
    "adler2",
    "alloc",
    "bitflags",
    "cfg_if",
    "core",
    "dashu_base",
    "dashu_int",
    "errno",
    "hashbrown",
    "hegel",
    "hegel_c",
    "hegel_macros",
    "itoa",
    "libc",
    "libm",
    "lock_api",
    "memchr",
    "miniz_oxide",
    "num_modular",
    "once_cell",
    "parking_lot",
    "parking_lot_core",
    "rand",
    "rand_core",
    "rustc_demangle",
    "rustc_hash",
    "rustix",
    "scopeguard",
    "serde",
    "serde_core",
    "serde_json",
    "smallvec",
    "std",
    "toml",
    "toml_datetime",
    "toml_parser",
    "winnow",
    "zmij",
];

/// How the counters of this process are shared with other tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Isolation {
    /// cargo nextest runs this test alone in its process.
    ProcessPerTest,
    /// The test harness runs one test at a time.
    SingleThread,
    /// Other tests may run in this process at the same time.
    Shared,
}

impl Isolation {
    pub(crate) fn detect(env: impl Fn(&str) -> Option<String>, args: &[String]) -> Isolation {
        if env("NEXTEST_EXECUTION_MODE").as_deref() == Some("process-per-test") {
            return Isolation::ProcessPerTest;
        }
        let threads = args
            .iter()
            .enumerate()
            .find_map(|(i, arg)| {
                arg.strip_prefix("--test-threads=")
                    .map(str::to_string)
                    .or_else(|| (arg == "--test-threads").then(|| args.get(i + 1).cloned())?)
            })
            .or_else(|| env("RUST_TEST_THREADS"));
        if threads.as_deref() == Some("1") {
            Isolation::SingleThread
        } else {
            Isolation::Shared
        }
    }

    fn name(self) -> &'static str {
        match self {
            Isolation::ProcessPerTest => "process-per-test",
            Isolation::SingleThread => "single-thread",
            Isolation::Shared => "shared",
        }
    }
}

/// The bucket bit for a counter that went up by `delta` (non-zero).
pub(crate) fn bucket(delta: u64) -> u8 {
    match delta {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 4,
        4..=7 => 8,
        8..=15 => 16,
        16..=31 => 32,
        32..=127 => 64,
        _ => 128,
    }
}

/// MD5 of `data`, which LLVM uses to name functions in the profile data.
#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
pub(crate) fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32)
        .collect();
    let mut message = data.to_vec();
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_le_bytes());
    let mut state: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in message.chunks_exact(64) {
        let m: Vec<u32> = chunk
            .chunks_exact(4)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .collect();
        let [mut a, mut b, mut c, mut d] = state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated = a
                .wrapping_add(f)
                .wrapping_add(k[i])
                .wrapping_add(m[g])
                .rotate_left(S[i]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(rotated);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

/// The 64-bit reference the profile data uses for the function `name`.
#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
pub(crate) fn name_ref(name: &str) -> u64 {
    let digest = md5(name.as_bytes());
    u64::from_le_bytes(digest[..8].try_into().unwrap())
}

#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
fn uleb128(bytes: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0;
    loop {
        let byte = *bytes.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
        if shift >= 64 {
            return None;
        }
    }
}

/// The function names of a profile names section: chunks of a length, a
/// compressed length (zero when stored as is) and the names, separated by
/// `\x01` and zlib-compressed when the compressed length is not zero.
#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
pub(crate) fn parse_names(section: &[u8]) -> Option<Vec<String>> {
    let mut names = Vec::new();
    let mut at = 0;
    while at < section.len() {
        if section[at] == 0 {
            at += 1;
            continue;
        }
        let length = uleb128(section, &mut at)? as usize;
        let compressed = uleb128(section, &mut at)? as usize;
        let stored = if compressed == 0 { length } else { compressed };
        let chunk = section.get(at..at.checked_add(stored)?)?;
        at += stored;
        let text = if compressed == 0 {
            chunk.to_vec()
        } else {
            miniz_oxide::inflate::decompress_to_vec_zlib(chunk).ok()?
        };
        names.extend(
            String::from_utf8_lossy(&text)
                .split('\x01')
                .filter(|name| !name.is_empty())
                .map(str::to_string),
        );
    }
    Some(names)
}

/// One record of the profile data section: the function's name reference
/// and the counters that belong to it, as indices into the counter section.
#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Record {
    pub(crate) name_ref: u64,
    pub(crate) counters: Range<usize>,
}

/// Record layouts as `(size, offset of NumCounters)`. Every layout starts
/// with `NameRef`, `FuncHash` and `CounterPtr`, the counters' address
/// relative to the record's own. LLVM 18 to 22 records are 64 bytes, LLVM
/// 23 added a field, and LLVM 17 and before had no bitmap fields.
#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
const LAYOUTS: [(usize, usize); 3] = [(72, 56), (64, 48), (48, 40)];

/// Split the data section at address `data_at` into records, given the
/// address range of the counter section. A layout is used only if every
/// record's counters lie inside the counter section.
#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
pub(crate) fn parse_records(
    data: &[u8],
    data_at: usize,
    counters_at: Range<usize>,
) -> Option<Vec<Record>> {
    LAYOUTS.iter().find_map(|&(size, num_counters_at)| {
        if data.is_empty() || data.len() % size != 0 {
            return None;
        }
        data.chunks_exact(size)
            .enumerate()
            .map(|(i, record)| {
                let word = |at: usize| u64::from_le_bytes(record[at..at + 8].try_into().unwrap());
                let relative = word(16) as i64;
                let count = u32::from_le_bytes(
                    record[num_counters_at..num_counters_at + 4]
                        .try_into()
                        .unwrap(),
                ) as usize;
                let start = (data_at + i * size).checked_add_signed(relative as isize)?;
                let end = start.checked_add(count * 8)?;
                (count > 0
                    && start >= counters_at.start
                    && end <= counters_at.end
                    && (start - counters_at.start) % 8 == 0)
                    .then(|| Record {
                        name_ref: word(0),
                        counters: (start - counters_at.start) / 8..(end - counters_at.start) / 8,
                    })
            })
            .collect()
    })
}

/// A function's name as people read it: Rust names demangled without their
/// hash, other names as they are.
#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
pub(crate) fn demangle(name: &str) -> String {
    format!("{:#}", rustc_demangle::demangle(name))
}

/// The crate a demangled Rust name belongs to, or `""` for a name that is
/// not a Rust path (a C function, say).
pub(crate) fn crate_of(name: &str) -> &str {
    let path = name.trim_start_matches('<').trim_start_matches('&');
    match path.find("::") {
        Some(end) => &path[..end],
        None => "",
    }
}

/// Whether to track the function named `name`: one whose name contains a
/// `filter` entry, or, with no filter, any function outside hegel and its
/// dependencies.
pub(crate) fn tracked(name: &str, filter: &[String]) -> bool {
    if filter.is_empty() {
        !ENGINE_CRATES.contains(&crate_of(name))
    } else {
        filter.iter().any(|entry| name.contains(entry.as_str()))
    }
}

/// `HEGEL_COVERAGE_FILTER`: comma-separated parts of function names.
pub(crate) fn parse_filter(value: Option<String>) -> Vec<String> {
    value
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_string)
        .collect()
}

/// Append the JSON array of `strings`, whose opening `[` `out` ends with.
fn push_json_strings(out: &mut String, strings: &[impl AsRef<str>]) {
    for (i, string) in strings.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_string(out, string.as_ref());
    }
    out.push(']');
}

/// An instrumented function and its counters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Function {
    pub(crate) name: String,
    pub(crate) counters: Range<usize>,
}

/// Match records to their names, dropping records with no name.
#[cfg_attr(not(hegel_instrumented), allow(dead_code))]
pub(crate) fn functions(records: Vec<Record>, names: &[String]) -> Vec<Function> {
    let by_ref: std::collections::HashMap<u64, &String> =
        names.iter().map(|name| (name_ref(name), name)).collect();
    records
        .into_iter()
        .filter_map(|record| {
            by_ref.get(&record.name_ref).map(|name| Function {
                name: demangle(name),
                counters: record.counters,
            })
        })
        .collect()
}

/// The counters a run watches: the tracked functions, laid out one after
/// another, and what earlier test cases reached.
pub(crate) struct Tracker {
    functions: Vec<Function>,
    /// For each tracked counter, its function's index.
    owner: Vec<usize>,
    before: Vec<u64>,
    seen: Vec<u8>,
    new_features: u64,
}

/// What one test case reached.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CaseCoverage {
    pub(crate) hit: usize,
    pub(crate) new_features: usize,
    pub(crate) new_ids: Vec<String>,
}

impl CaseCoverage {
    pub(crate) fn to_json(&self) -> String {
        let mut out = format!(
            "{{\"hit\":{},\"new_features\":{},\"new_ids\":[",
            self.hit, self.new_features
        );
        push_json_strings(&mut out, &self.new_ids);
        out.push('}');
        out
    }
}

impl Tracker {
    pub(crate) fn new(all: Vec<Function>, filter: &[String]) -> Tracker {
        let functions: Vec<Function> = all
            .into_iter()
            .filter(|f| tracked(&f.name, filter))
            .collect();
        let owner: Vec<usize> = functions
            .iter()
            .enumerate()
            .flat_map(|(i, f)| std::iter::repeat_n(i, f.counters.len()))
            .collect();
        let width = owner.len();
        Tracker {
            functions,
            owner,
            before: vec![0; width],
            seen: vec![0; width],
            new_features: 0,
        }
    }

    fn read(&self, counters: &[u64], out: &mut Vec<u64>) {
        out.clear();
        for function in &self.functions {
            out.extend_from_slice(&counters[function.counters.clone()]);
        }
    }

    pub(crate) fn before_case(&mut self, counters: &[u64]) {
        let mut before = std::mem::take(&mut self.before);
        self.read(counters, &mut before);
        self.before = before;
    }

    pub(crate) fn after_case(&mut self, counters: &[u64]) -> CaseCoverage {
        let mut after = Vec::with_capacity(self.before.len());
        self.read(counters, &mut after);
        let mut hit = 0;
        let mut new_ids = Vec::new();
        let mut new_features = 0;
        for (i, (before, after)) in self.before.iter().zip(&after).enumerate() {
            let bit = bucket(after.saturating_sub(*before));
            if bit == 0 {
                continue;
            }
            hit += 1;
            if self.seen[i] & bit == 0 {
                self.seen[i] |= bit;
                new_features += 1;
                if new_ids.len() < NEW_IDS {
                    let function = &self.functions[self.owner[i]];
                    let first = self.owner.partition_point(|&o| o < self.owner[i]);
                    new_ids.push(format!("{}#{}", function.name, i - first));
                }
            }
        }
        self.new_features += new_features as u64;
        CaseCoverage {
            hit,
            new_features,
            new_ids,
        }
    }

    /// The `Hegel Coverage` record's totals, from the process's counters.
    pub(crate) fn summary(&self, counters: &[u64]) -> String {
        let mut reached = 0;
        let mut hit = 0;
        let mut never = Vec::new();
        for function in &self.functions {
            let values = &counters[function.counters.clone()];
            let nonzero = values.iter().filter(|&&v| v > 0).count();
            hit += nonzero;
            if nonzero > 0 {
                reached += 1;
            } else if never.len() < NEVER_REACHED {
                never.push(function.name.as_str());
            }
        }
        let mut out = format!(
            "\"functions\":{{\"tracked\":{},\"reached\":{reached}}},\"counters\":{{\"tracked\":{},\"hit\":{hit}}},\"new_features\":{},\"never_reached\":[",
            self.functions.len(),
            self.owner.len(),
            self.new_features
        );
        push_json_strings(&mut out, &never);
        out
    }
}

/// The instrumented functions of this binary, read once per process.
fn all_functions() -> &'static [Function] {
    static FUNCTIONS: OnceLock<Vec<Function>> = OnceLock::new();
    FUNCTIONS.get_or_init(runtime::functions)
}

fn isolation() -> Isolation {
    static ISOLATION: OnceLock<Isolation> = OnceLock::new();
    *ISOLATION.get_or_init(|| {
        let args: Vec<String> = std::env::args().collect();
        let isolation = Isolation::detect(|key| std::env::var(key).ok(), &args);
        warn_if_shared(isolation);
        isolation
    })
}

fn warn_if_shared(isolation: Isolation) {
    if isolation == Isolation::Shared {
        eprintln!(
            "hegel: coverage counters are shared by every test running in this process; \
             run under cargo nextest, or with --test-threads=1, for per-test coverage"
        );
    }
}

fn profile_path(dir: &Path) -> PathBuf {
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    dir.join("coverage").join(format!(
        "{}.{}.profraw",
        std::process::id(),
        RUNS.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Write `bytes` to `path` through a temporary file, so a crash mid-write
/// leaves the previous checkpoint in place.
fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension("profraw.tmp");
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)
}

/// Coverage collection for one run.
pub(crate) struct RunCoverage {
    tracker: Tracker,
    filter: Vec<String>,
    isolation: Isolation,
    profile: PathBuf,
    cases: u64,
    checkpoints: u64,
    last_checkpoint: Instant,
    counters: Vec<u64>,
}

impl RunCoverage {
    /// Start collecting for `run` when it writes observations to `dir` and
    /// the binary is instrumented.
    pub(crate) fn start(run: &RunHandle, dir: Option<&str>) -> Option<RunCoverage> {
        let dir = dir.filter(|_| runtime::available())?;
        let filter = parse_filter(std::env::var("HEGEL_COVERAGE_FILTER").ok());
        let coverage = RunCoverage {
            tracker: Tracker::new(all_functions().to_vec(), &filter),
            filter,
            isolation: isolation(),
            profile: profile_path(Path::new(dir)),
            cases: 0,
            checkpoints: 0,
            last_checkpoint: Instant::now(),
            counters: Vec::new(),
        };
        run.add_observation_info(TITLE, &coverage.record("running", None));
        Some(coverage)
    }

    fn record(&self, status: &str, totals: Option<String>) -> String {
        let mut out = format!("{{\"status\":\"{status}\",\"profraw\":");
        push_json_string(&mut out, &self.profile.to_string_lossy());
        write!(
            out,
            ",\"isolation\":\"{}\",\"filter\":[",
            self.isolation.name()
        )
        .unwrap();
        push_json_strings(&mut out, &self.filter);
        if let Some(totals) = totals {
            write!(out, ",\"checkpoints\":{},{totals}", self.checkpoints).unwrap();
        }
        out.push('}');
        out
    }

    pub(crate) fn before_case(&mut self) {
        runtime::counters(&mut self.counters);
        self.tracker.before_case(&self.counters);
    }

    /// The case's coverage as JSON, for its `metadata.coverage`.
    pub(crate) fn after_case(&mut self) -> String {
        runtime::counters(&mut self.counters);
        let coverage = self.tracker.after_case(&self.counters);
        self.cases += 1;
        if self.cases.is_power_of_two()
            || self.cases % CHECKPOINT_CASES == 0
            || self.last_checkpoint.elapsed() >= CHECKPOINT_INTERVAL
        {
            self.checkpoint();
        }
        coverage.to_json()
    }

    fn checkpoint(&mut self) {
        self.last_checkpoint = Instant::now();
        if write_atomically(&self.profile, &runtime::profile()).is_ok() {
            self.checkpoints += 1;
        }
    }

    pub(crate) fn finish(mut self, run: &RunHandle) {
        self.checkpoint();
        runtime::counters(&mut self.counters);
        let totals = self.tracker.summary(&self.counters);
        run.add_observation_info(TITLE, &self.record("finished", Some(totals)));
    }
}

thread_local! {
    static ACTIVE: std::cell::RefCell<Vec<Option<RunCoverage>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The coverage of the runs this thread is driving, innermost last, each
/// popped when its guard drops.
pub(crate) struct Active(());

impl Drop for Active {
    fn drop(&mut self) {
        ACTIVE.with_borrow_mut(|stack| stack.pop());
    }
}

/// Make `coverage` the coverage of the cases this thread runs next.
pub(crate) fn activate(coverage: Option<RunCoverage>) -> Active {
    ACTIVE.with_borrow_mut(|stack| stack.push(coverage));
    Active(())
}

pub(crate) fn before_case() {
    ACTIVE.with_borrow_mut(|stack| {
        if let Some(Some(coverage)) = stack.last_mut() {
            coverage.before_case();
        }
    });
}

pub(crate) fn after_case() -> Option<String> {
    ACTIVE.with_borrow_mut(|stack| match stack.last_mut() {
        Some(Some(coverage)) => Some(coverage.after_case()),
        _ => None,
    })
}

/// Finish the innermost run's coverage, if it collects any.
pub(crate) fn finish(run: &RunHandle) {
    if let Some(coverage) = ACTIVE.with_borrow_mut(|stack| stack.last_mut().and_then(Option::take))
    {
        coverage.finish(run);
    }
}

#[cfg(hegel_instrumented)]
mod runtime {
    use super::Function;
    use std::sync::atomic::{AtomicU64, Ordering};

    pub(super) fn available() -> bool {
        true
    }

    unsafe extern "C" {
        fn __llvm_profile_begin_counters() -> *mut u8;
        fn __llvm_profile_end_counters() -> *mut u8;
        fn __llvm_profile_begin_data() -> *const u8;
        fn __llvm_profile_end_data() -> *const u8;
        fn __llvm_profile_begin_names() -> *const u8;
        fn __llvm_profile_end_names() -> *const u8;
        fn __llvm_profile_get_size_for_buffer() -> u64;
        fn __llvm_profile_write_buffer(buffer: *mut u8) -> i32;
    }

    fn counter_section() -> (*const AtomicU64, usize) {
        // SAFETY: the profile runtime's section bounds are valid for the
        // process's lifetime; the section starts at the next multiple of 8.
        unsafe {
            let begin = __llvm_profile_begin_counters();
            let end = __llvm_profile_end_counters();
            let first = begin.add(begin.align_offset(8));
            let count = (end as usize).saturating_sub(first as usize) / 8;
            (first.cast::<AtomicU64>(), count)
        }
    }

    pub(super) fn counters(out: &mut Vec<u64>) {
        let (first, count) = counter_section();
        // SAFETY: `count` counters lie from `first`; the instrumented code
        // increments them in place, so they are read atomically.
        let section = unsafe { std::slice::from_raw_parts(first, count) };
        out.clear();
        out.extend(
            section
                .iter()
                .map(|counter| counter.load(Ordering::Relaxed)),
        );
    }

    pub(super) fn functions() -> Vec<Function> {
        let (first, count) = counter_section();
        let counters_at = first as usize..first as usize + count * 8;
        // SAFETY: the data and names sections are immutable for the
        // process's lifetime.
        let (data, names) = unsafe {
            let data_begin = __llvm_profile_begin_data();
            let data_end = __llvm_profile_end_data();
            let names_begin = __llvm_profile_begin_names();
            let names_end = __llvm_profile_end_names();
            (
                std::slice::from_raw_parts(data_begin, data_end as usize - data_begin as usize),
                std::slice::from_raw_parts(names_begin, names_end as usize - names_begin as usize),
            )
        };
        let records =
            super::parse_records(data, data.as_ptr() as usize, counters_at).unwrap_or_default();
        let names = super::parse_names(names).unwrap_or_default();
        super::functions(records, &names)
    }

    pub(super) fn profile() -> Vec<u8> {
        // SAFETY: write_buffer fills exactly get_size_for_buffer bytes.
        unsafe {
            let mut buffer = vec![0u8; __llvm_profile_get_size_for_buffer() as usize];
            __llvm_profile_write_buffer(buffer.as_mut_ptr());
            buffer
        }
    }
}

#[cfg(not(hegel_instrumented))]
mod runtime {
    use super::Function;

    pub(super) fn available() -> bool {
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| {
            eprintln!(
                "hegel: the coverage feature is on, but this binary was not built with \
                 -C instrument-coverage, so no coverage is recorded"
            );
        });
        false
    }

    pub(super) fn counters(out: &mut Vec<u64>) {
        out.clear();
    }

    pub(super) fn functions() -> Vec<Function> {
        Vec::new()
    }

    pub(super) fn profile() -> Vec<u8> {
        Vec::new()
    }
}

#[cfg(test)]
#[path = "../tests/embedded/coverage_tests.rs"]
mod tests;
