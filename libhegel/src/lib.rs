#![no_std]
#![allow(clippy::missing_safety_doc)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

#[cfg(target_family = "wasm")]
use alloc::alloc::{alloc as allocate, dealloc as deallocate};
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::ffi::CString;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;
#[cfg(target_family = "wasm")]
use core::alloc::Layout;
use core::ffi::{CStr, c_char, c_void};
use core::future::Future;
use core::pin::Pin;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use core::task::{Context, Poll, Waker};

use crate::sys::sync::{Mutex, MutexGuard};
use crate::unicodedata::UnicodeVersion;

/// cbindgen:ignore
mod antithesis;
/// cbindgen:ignore
mod backend;
/// cbindgen:ignore
mod config;
/// cbindgen:ignore
mod control;
/// cbindgen:ignore
mod embed;
/// cbindgen:ignore
mod exchange;
/// cbindgen:ignore
mod native;
/// cbindgen:ignore
mod observability;
/// cbindgen:ignore
mod profiles;
/// cbindgen:ignore
mod settings;
/// cbindgen:ignore
mod sys;
/// cbindgen:ignore
mod unicodedata;

/// cbindgen:ignore
mod tzdata;

/// cbindgen:ignore
#[cfg(feature = "__bench")]
#[doc(hidden)]
pub mod __bench {
    use alloc::vec::Vec;

    pub use crate::native::bignum::BigInt;
    pub use crate::native::core::choices::{BytesChoice, FloatChoice, IntegerChoice, StringChoice};
    pub use crate::native::core::state::{FloatGenerationParameters, FloatWidth};
    pub use crate::native::core::{ChoiceValue, CloneRecord};
    pub use crate::native::intervalsets::IntervalSet;
    pub use crate::native::rng::EngineRng;

    pub fn blob_is_nd(blob: &str) -> Option<bool> {
        Some(matches!(
            crate::native::blob::decode_blob(blob)?,
            crate::native::blob::DecodedBlob::Nd(_)
        ))
    }

    pub struct BlobEdge {
        pub addr: Vec<(u64, usize)>,
        pub value: ChoiceValue,
        pub target: usize,
    }

    pub struct BlobNode {
        pub ident: alloc::string::String,
        pub edges: Vec<BlobEdge>,
    }

    /// The counterexample graph behind a nondeterministic blob: node 0 is
    /// `Start`, node 1 is `End`.
    pub struct BlobGraph {
        pub nodes: Vec<BlobNode>,
        pub longest: u32,
    }

    pub fn blob_graph(blob: &str) -> Option<BlobGraph> {
        let crate::native::blob::DecodedBlob::Nd(state) = crate::native::blob::decode_blob(blob)?
        else {
            return None;
        };
        Some(BlobGraph {
            longest: state.longest,
            nodes: state
                .graph
                .nodes()
                .iter()
                .map(|n| BlobNode {
                    ident: alloc::format!("{:?}", n.ident),
                    edges: n
                        .edges
                        .iter()
                        .map(|e| BlobEdge {
                            addr: e.addr.clone(),
                            value: e.value.clone(),
                            target: e.target,
                        })
                        .collect(),
                })
                .collect(),
        })
    }

    pub fn biased_integer_sample(ic: &IntegerChoice, rng: &mut EngineRng) -> BigInt {
        crate::native::core::state::biased_integer_sample(
            ic,
            rng,
            crate::native::core::state::IntegerGenerationParameters::default(),
        )
        .unwrap()
    }

    pub fn biased_string_sample(sc: &StringChoice, rng: &mut EngineRng) -> Vec<u32> {
        crate::native::core::state::biased_string_sample(sc, rng).unwrap()
    }

    pub fn biased_bytes_sample(bc: &BytesChoice, rng: &mut EngineRng) -> Vec<u8> {
        crate::native::core::state::biased_bytes_sample(bc, rng).unwrap()
    }

    pub fn biased_float_sample(fc: &FloatChoice, rng: &mut EngineRng) -> f64 {
        biased_float_sample_with(
            fc,
            FloatWidth::F64,
            rng,
            FloatGenerationParameters::default(),
        )
    }

    /// [`biased_float_sample`] for a draw of the given width, under an explicit
    /// set of per-case category weights, e.g. one drawn with
    /// [`FloatGenerationParameters::draw`].
    pub fn biased_float_sample_with(
        fc: &FloatChoice,
        width: FloatWidth,
        rng: &mut EngineRng,
        params: FloatGenerationParameters,
    ) -> f64 {
        crate::native::core::state::biased_float_sample(fc, width, rng, params).unwrap()
    }

    pub use crate::backend::{DataSource, Failure, TestCaseResult};
    pub use crate::native::bignum::ToPrimitive;
    pub use crate::native::core::{Divergence, ExternalReplay};

    /// How `replay_case` builds its test case.
    pub enum ReplayKind<'a> {
        /// Fresh generation under a draw budget.
        Fresh { budget: usize },
        /// One sequence positionally, bare when `extend == 0`, else with up
        /// to `extend` random draws past it (`Rescue::Pun`).
        Sequence {
            choices: &'a [ChoiceValue],
            extend: usize,
        },
        /// A counterexample under the live set, with up to
        /// `extend` random draws past its longest timeline.
        Set {
            timelines: &'a [Vec<ChoiceValue>],
            extend: usize,
        },
        /// Every draw decided by the resolver.
        External {
            resolver: alloc::boxed::Box<dyn ExternalReplay>,
            budget: usize,
        },
    }

    pub struct ReplayOutcome {
        pub interesting: bool,
        pub origin: Option<alloc::string::String>,
        pub realized: Vec<ChoiceValue>,
        pub divergence: Option<Divergence>,
        pub live: Vec<bool>,
    }

    /// Run the caller's body once against a replayed test case and report
    /// what it realized.
    pub fn replay_case(
        kind: ReplayKind<'_>,
        seed: u64,
        run_case: impl FnMut(alloc::boxed::Box<dyn DataSource + Send + Sync>),
    ) -> Result<ReplayOutcome, alloc::string::String> {
        use crate::native::core::{NativeTestCase, flattened_values_len};
        let rng = EngineRng::seeded(seed);
        let ntc = match kind {
            ReplayKind::Fresh { budget } => NativeTestCase::for_probe(&[], rng, budget),
            ReplayKind::Sequence { choices, extend: 0 } => {
                Ok(NativeTestCase::for_choices(choices, None, None))
            }
            ReplayKind::Sequence { choices, extend } => {
                NativeTestCase::for_probe(choices, rng, flattened_values_len(choices) + extend)
            }
            ReplayKind::Set { timelines, extend } => {
                let longest = timelines
                    .iter()
                    .map(|t| flattened_values_len(t))
                    .max()
                    .unwrap_or(0);
                NativeTestCase::for_counterexample(timelines, rng, longest + extend)
            }
            ReplayKind::External { resolver, budget } => {
                NativeTestCase::for_external(resolver, rng, budget)
            }
        };
        let ntc = ntc.map_err(|e| alloc::format!("{e:?}"))?;
        let exchange = crate::exchange::CaseExchange::new();
        let fut = async {
            let (data_source, handle) = crate::native::data_source::NativeDataSource::new(ntc);
            exchange.offer(alloc::boxed::Box::new(data_source)).await;
            let nodes = crate::native::data_source::NativeDataSource::take_nodes(&handle);
            let outcome = crate::native::data_source::NativeDataSource::take_outcome(&handle);
            let (divergence, live) = {
                let tc = handle.lock();
                (tc.divergence(), tc.live_timelines())
            };
            (nodes, outcome, divergence, live)
        };
        let (nodes, outcome, divergence, live) = crate::exchange::drive(&exchange, fut, run_case);
        let outcome = outcome.map_err(|e| alloc::format!("{e}"))?;
        let (interesting, origin) = match outcome {
            TestCaseResult::Interesting(f) => (true, Some(f.origin)),
            _ => (false, None),
        };
        Ok(ReplayOutcome {
            interesting,
            origin,
            realized: nodes.iter().map(|n| n.value()).collect(),
            divergence,
            live,
        })
    }
}

use crate::antithesis::{Reporter, TestLocation};
use crate::backend::{
    DataSource, DataSourceError, Failure, RunError, TestCaseResult, TestRunResult,
};
use crate::control::hegel_internal_unwrap;
use crate::embed::{data_source_for_blob, run_native_async};
use crate::exchange::CaseExchange;
use crate::native::bignum::BigInt;
use crate::native::core::EngineError;
use crate::native::printer::{Printer, PrinterError, Target as PrinterTarget};
use crate::native::reflow::{ReflowOptions, reflow};
use crate::native::zone_source::{ZoneData, ZoneSource};
use crate::settings::{
    Backend, Database, HealthCheck, NondeterminismStrictness, Observability, Output, Phase,
    Settings, Verbosity,
};
use crate::tzdata::tzif::ZoneType;

/// Result of a libhegel call. See "Calling convention" in the header
/// preamble.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
#[must_use]
pub enum hegel_result_t {
    /// Success.
    HEGEL_OK = 0,

    /// libhegel has exhausted its choice budget for this test case and wants
    /// the caller to abort the body and return.
    HEGEL_E_STOP_TEST = -1,

    /// An `assume` / `reject` precondition failed. The current test case is
    /// invalid and should be discarded.
    HEGEL_E_ASSUME = -2,

    /// The underlying backend reported an error. See
    /// `hegel_context_last_error`.
    HEGEL_E_BACKEND = -3,

    /// A handle pointer was NULL where it must be non-NULL.
    HEGEL_E_INVALID_HANDLE = -4,

    /// An argument other than a handle was invalid.
    HEGEL_E_INVALID_ARG = -5,

    /// `hegel_mark_complete` (or a primitive on the same handle) was called
    /// for a test case that has already been completed.
    HEGEL_E_ALREADY_COMPLETE = -6,

    /// Something was read before it was ready: `hegel_next_test_case`
    /// without first completing the previous test case,
    /// `hegel_run_result` before the run finished, or
    /// `hegel_grammar_draw_result` before the string was complete.
    HEGEL_E_NOT_COMPLETE = -7,

    /// An internal invariant failed inside libhegel. Should not happen in
    /// practice. Please file a bug at
    /// <https://github.com/hegeldev/hegel/issues>.
    HEGEL_E_INTERNAL = -8,

    /// A single test-case or grammar draw handle was used from two threads
    /// at once. Clone a test-case handle instead; start a draw per thread.
    HEGEL_E_CONCURRENT_USE = -9,

    /// A recursive generation attempt must be regenerated from the root.
    /// From `hegel_recursion_leaf`, the attempt exceeded its leaf budget:
    /// unwind it — drawing nothing further for it — back to where
    /// `hegel_new_recursion` was called, then call `hegel_recursion_retry`
    /// to discard it. From `hegel_recursion_finish`, the completed value
    /// was mispriced and the engine has already discarded it: drop it and
    /// start again from the root directly.
    HEGEL_E_RETRY = -10,

    /// There is nothing at the index asked for, or nothing left:
    /// `hegel_grammar_builder_file` past the end of the list of files, or
    /// `hegel_grammar_draw_next` once no explicit terminal is left to
    /// supply.
    HEGEL_E_NOT_FOUND = -11,
}

use hegel_result_t::*;

/// cbindgen:ignore
/// Allocates temporary memory for the WebAssembly host. A zero size or an
/// invalid alignment returns NULL. The host must release a non-NULL result
/// with [`hegel_dealloc`], passing the same size and alignment.
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub extern "C" fn hegel_alloc(size: usize, align: usize) -> *mut c_void {
    if size == 0 {
        return ptr::null_mut();
    }
    let Ok(layout) = Layout::from_size_align(size, align) else {
        return ptr::null_mut();
    };
    unsafe { allocate(layout).cast() }
}

/// cbindgen:ignore
/// Releases memory previously returned by [`hegel_alloc`]. NULL is ignored;
/// non-NULL pointers must have the same size and alignment used to allocate
/// them.
#[cfg(target_family = "wasm")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_dealloc(ptr: *mut c_void, size: usize, align: usize) {
    if ptr.is_null() || size == 0 {
        return;
    }
    let Ok(layout) = Layout::from_size_align(size, align) else {
        return;
    };
    unsafe { deallocate(ptr.cast(), layout) };
}

/// Outcome of a single test case. Passed to `hegel_mark_complete`.
#[repr(C)]
#[derive(Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum hegel_status_t {
    /// The test body ran to completion without issues.
    HEGEL_STATUS_VALID = 0,
    /// An assumption was violated in this test case.
    HEGEL_STATUS_INVALID = 1,
    /// libhegel ran out of choice budget mid test case, typically because a
    /// draw returned `HEGEL_E_STOP_TEST`. Treat the case as inconclusive.
    HEGEL_STATUS_OVERRUN = 2,
    /// The property failed and this test case is a counterexample.
    HEGEL_STATUS_INTERESTING = 3,
}

/// Which source of randomness the engine draws from. Set via
/// `hegel_settings_set_backend`.
#[repr(C)]
#[derive(Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum hegel_backend_t {
    /// Expand a single seeded PRNG (the base setting). Runs are
    /// reproducible from the seed and shrinking / replay work as usual.
    HEGEL_BACKEND_DEFAULT = 1,
    /// Take fresh entropy from outside the process on every draw: inside
    /// Antithesis, from its fuzzer through `fuzz_get_random` in
    /// `/usr/lib/libvoidstar.so`; elsewhere, or when that library cannot be
    /// loaded, from `/dev/urandom`, falling back to an OS-seeded PRNG on
    /// platforms without it. Intended for running under Antithesis and
    /// selected by the shipped `workload` profile; you almost certainly
    /// don't want it otherwise.
    HEGEL_BACKEND_URANDOM = 2,
}

/// Aggregate outcome of a finished run, read via `hegel_run_result_status`.
///
/// Value 3 (`HEGEL_RUN_STATUS_FAILED_NONDETERMINISTIC`, removed in the
/// 0.35 ABI break) is retired and must never be reused for a new meaning:
/// bindings built against the old header may still compare against it.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq)]
#[allow(non_camel_case_types)]
pub enum hegel_run_status_t {
    /// The property held across every generated test case.
    HEGEL_RUN_STATUS_PASSED = 0,
    /// The property failed. Inspect each distinct counterexample.
    HEGEL_RUN_STATUS_FAILED = 1,
    /// The run itself failed — a failed health check, a nondeterminism
    /// abort under `error` strictness, a violated engine invariant — and
    /// produced no verdict on the property. There are no failures to
    /// inspect; read the kind with `hegel_run_result_error_kind` and the
    /// message with `hegel_run_result_error`.
    ///
    /// A failing nondeterministic run reports plain
    /// `HEGEL_RUN_STATUS_FAILED`: its failures carry a caveat
    /// (`hegel_failure_caveat`) and, when confirmed, a reproduce blob. A
    /// blobless failure is reported from its output
    /// (`hegel_failure_output`).
    HEGEL_RUN_STATUS_ERROR = 2,
}

/// Why a run ended in `HEGEL_RUN_STATUS_ERROR`, read via
/// `hegel_run_result_error_kind`. The message from `hegel_run_result_error`
/// is for people; this is for the binding to pick which error to raise
/// without parsing it.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_run_error_kind_t {
    /// The run did not error: its status is not `HEGEL_RUN_STATUS_ERROR`.
    HEGEL_RUN_ERROR_NONE = 0,
    /// A health check failed; `hegel_run_result_error_kind` also names
    /// which one as a `hegel_health_check_t` value.
    HEGEL_RUN_ERROR_HEALTH_CHECK = 1,
    /// Under `HEGEL_NONDETERMINISM_ERROR`, the test produced different
    /// outcomes when replayed on identical data.
    HEGEL_RUN_ERROR_FLAKY = 2,
    /// Under `HEGEL_NONDETERMINISM_ERROR`, data generation diverged when
    /// the same choice sequence was replayed.
    HEGEL_RUN_ERROR_NONDETERMINISTIC = 3,
    /// The test's assumptions could not be satisfied: no valid test case
    /// was ever generated.
    HEGEL_RUN_ERROR_UNSATISFIABLE = 4,
    /// The caller misused libhegel at run scope — violated the driving
    /// contract or launched the process with an invalid configuration. The
    /// message says what to fix.
    HEGEL_RUN_ERROR_USAGE = 5,
    /// A violated internal invariant of libhegel: a bug in Hegel, with the
    /// bug-report framing in the message.
    HEGEL_RUN_ERROR_INTERNAL = 6,
}

/// How much libhegel says about a run through the output callback of
/// `hegel_run_start`. Set via `hegel_settings_set_verbosity`. The setting
/// is also the frontend's to read back (`hegel_settings_get_verbosity`)
/// for the output it produces itself — which test cases it prints and
/// how it reports a failure — so each level names the engine's own
/// output and leaves the frontend's to the frontend.
#[repr(C)]
#[derive(Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum hegel_verbosity_t {
    /// The run's notices only: the statistics report when
    /// `show_statistics` is on, a warning when shrinking ran out of time,
    /// the nondeterminism notice under `HEGEL_ND_WARN`, and where a blob
    /// replay first diverged from its recording. The default.
    HEGEL_VERBOSITY_NORMAL = 0,
    /// None of those notices; libhegel emits nothing.
    HEGEL_VERBOSITY_QUIET = 1,
    /// As normal, plus a line as each phase starts and ends and one as
    /// each test case starts.
    HEGEL_VERBOSITY_VERBOSE = 2,
    /// As verbose, plus the engine's own trace: the configuration it
    /// loaded, the shrinker's progress and profile, and the replay and
    /// nondeterminism bookkeeping.
    HEGEL_VERBOSITY_DEBUG = 3,
}

/// How a run reacts when it detects nondeterministic test behavior — a test
/// whose structure or outcome changes when the same choices are replayed.
/// Set via `hegel_settings_set_nondeterminism_strictness`.
#[repr(C)]
#[derive(Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum hegel_nondeterminism_strictness_t {
    /// Switch to nondeterministic handling silently: failures are confirmed
    /// by repeated replay before they are reported or shrunk. The default.
    HEGEL_NONDETERMINISM_QUIET = 0,
    /// Switch as under quiet, printing a one-line notice once per run.
    HEGEL_NONDETERMINISM_WARN = 1,
    /// Abort the run with a flaky-test / nondeterminism error, for suites
    /// that use determinism as a lint.
    HEGEL_NONDETERMINISM_ERROR = 2,
}

/// A phase of the property-test loop, used as a bit flag.
///
/// A bitwise OR of these is passed to `hegel_settings_set_phases`. The
/// default is `HEGEL_PHASE_ALL`. Turn a phase off for debugging or replay
/// tooling.
#[repr(C)]
#[derive(Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum hegel_phase_t {
    /// Run hard-coded explicit examples (none today, reserved for future use).
    HEGEL_PHASE_EXPLICIT = 1 << 0,
    /// Replay counterexamples persisted from previous runs. If a database
    /// path and database key aren't passed, this phase is a no-op.
    HEGEL_PHASE_REUSE = 1 << 1,
    /// Randomly generate fresh test cases up to the `test_cases` budget.
    HEGEL_PHASE_GENERATE = 1 << 2,
    /// Optimise toward observed `hegel_target` scores between generation
    /// rounds: hill-climbing on deterministic runs, a measured race under
    /// nondeterministic handling.
    HEGEL_PHASE_TARGET = 1 << 3,
    /// Shrink discovered failing examples.
    HEGEL_PHASE_SHRINK = 1 << 4,
    /// All five phases enabled. The default.
    HEGEL_PHASE_ALL = 0x1F,
}

/// A health check, used as a bit flag.
///
/// A bitwise OR of these is passed to
/// `hegel_settings_set_suppress_health_check`. The default is all enabled.
#[repr(C)]
#[derive(Copy, Clone)]
#[allow(non_camel_case_types)]
pub enum hegel_health_check_t {
    /// Aborts the run if too many draws are rejected by assumptions.
    HEGEL_HC_FILTER_TOO_MUCH = 1 << 0,
    /// Aborts the run if individual test cases take too long.
    HEGEL_HC_TOO_SLOW = 1 << 1,
    /// Aborts the run if generated values are too large.
    HEGEL_HC_TEST_CASES_TOO_LARGE = 1 << 2,
    /// Aborts the run if the first generated test case is already
    /// disproportionately large.
    HEGEL_HC_LARGE_INITIAL_TEST_CASE = 1 << 3,
}

/// Per-line output callback, passed to `hegel_run_start` /
/// `hegel_test_case_from_blob` (see there for the full contract). `user_data`
/// is the pointer supplied alongside the callback; `line` is one line of
/// engine output, NUL-terminated UTF-8 of `len` bytes (not counting the
/// terminator) without a trailing newline, valid only for the duration of
/// the call.
#[allow(non_camel_case_types)]
pub type hegel_output_callback_t =
    Option<unsafe extern "C" fn(user_data: *mut c_void, line: *const c_char, len: usize)>;

/// A UTF-8 string view. Ownership is documented by each function.
/// `len` counts bytes. Inputs need no NUL
/// terminator; zero length accepts any pointer, including NULL. Output
/// strings have non-NULL data and a trailing NUL, including empty strings.
/// `len` excludes the terminator. Interior NUL bytes are preserved; use
/// `len` to read the complete string.
/// Optional strings use a nullable pointer to this type: NULL means absent,
/// and a pointer to an empty string means present and empty. The caller
/// keeps input bytes alive for the call. Output bytes borrow their
/// documented owner, unless the function explicitly transfers ownership.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct hegel_string_t {
    pub data: *const c_char,
    pub len: usize,
}

impl Default for hegel_string_t {
    fn default() -> Self {
        Self {
            data: ptr::null(),
            len: 0,
        }
    }
}

impl From<&str> for hegel_string_t {
    fn from(value: &str) -> Self {
        if value.is_empty() {
            Self::default()
        } else {
            Self {
                data: value.as_ptr().cast(),
                len: value.len(),
            }
        }
    }
}

impl hegel_string_t {
    fn is_empty(self) -> bool {
        self.len == 0
    }

    unsafe fn as_bytes<'a>(self) -> Result<&'a [u8], &'static str> {
        if self.len > isize::MAX as usize {
            return Err("length exceeds isize::MAX");
        }
        if self.data.is_null() && self.len != 0 {
            return Err("is null");
        }
        if self.len == 0 {
            return Ok(&[]);
        }
        Ok(unsafe { core::slice::from_raw_parts(self.data.cast(), self.len) })
    }

    unsafe fn as_str<'a>(self) -> Result<&'a str, &'static str> {
        core::str::from_utf8(unsafe { self.as_bytes() }?).map_err(|_| "is not valid UTF-8")
    }
}

struct StoredString {
    value: String,
    string: hegel_string_t,
}

// SAFETY: string points into the immutable allocation owned by value.
unsafe impl Send for StoredString {}
// SAFETY: shared access cannot mutate value or its descriptor.
unsafe impl Sync for StoredString {}

impl From<String> for StoredString {
    fn from(mut value: String) -> Self {
        let len = value.len();
        value.push('\0');
        let string = hegel_string_t {
            data: value.as_ptr().cast(),
            len,
        };
        Self { value, string }
    }
}

impl StoredString {
    /// The string, without the terminator kept for C.
    fn as_str(&self) -> &str {
        &self.value[..self.string.len]
    }
}

impl Clone for StoredString {
    fn clone(&self) -> Self {
        self.as_str().to_string().into()
    }
}

/// Opaque error-reporting context: holds the diagnostic message of a failed
/// call. Passed as the first argument to nearly every function.
pub struct HegelContext {
    last_error: StoredString,
}

/// A caller-supplied output callback paired with its `user_data` pointer,
/// as passed to `hegel_run_start` / `hegel_test_case_from_blob`.
#[derive(Copy, Clone)]
struct OutputTarget {
    callback: unsafe extern "C" fn(user_data: *mut c_void, line: *const c_char, len: usize),
    user_data: *mut c_void,
}

// SAFETY: the raw `user_data` pointer is what makes this `!Send + !Sync` by
// default, but the documented contract of the output callback is that it must
// be safe to invoke with this `user_data` from whichever thread drives the
// run, so carrying the pair inside the engine future (which moves with the
// run handle) is sound.
unsafe impl Send for OutputTarget {}
unsafe impl Sync for OutputTarget {}

impl OutputTarget {
    /// Deliver one line of output to this target's callback.
    fn emit(self, line: &str) {
        let line = cstring_lossy(line);
        unsafe { (self.callback)(self.user_data, line.as_ptr(), line.as_bytes().len()) };
    }

    /// The engine-facing [`Output`] that delivers each line to this target.
    ///
    /// The closure captures `self` as a whole (via the by-value `emit`
    /// receiver) rather than its fields individually, which would capture a
    /// bare `*mut c_void` and lose [`OutputTarget`]'s `Send + Sync` impls.
    fn as_output(self) -> Output {
        Output::callback(move |line| self.emit(line))
    }
}

/// The engine [`Output`] destination for a run or blob replay: the supplied
/// callback when one is given, no destination for a NULL `callback` (in
/// which case `user_data` is ignored).
fn output_from_callback(callback: hegel_output_callback_t, user_data: *mut c_void) -> Output {
    match callback {
        Some(callback) => OutputTarget {
            callback,
            user_data,
        }
        .as_output(),
        None => Output::none(),
    }
}

/// An output callback that writes each line to the process's stderr (in a
/// WebAssembly host, the `hegel_host.stderr_write` import). Pass it, with
/// NULL `user_data`, to `hegel_run_start`, `hegel_run_start_blob` or
/// `hegel_test_case_from_blob` to print there; a NULL callback is no
/// destination.
///
/// # Safety
/// `line` must point to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_output_stderr(
    _user_data: *mut c_void,
    line: *const c_char,
    len: usize,
) {
    if line.is_null() {
        return;
    }
    // SAFETY: the caller guarantees `line` points to `len` readable bytes.
    let bytes = unsafe { core::slice::from_raw_parts(line.cast::<u8>(), len) };
    crate::sys::stderr_line(&String::from_utf8_lossy(bytes));
}

/// Returns `hegel_output_stderr` as a callback value, for a host that
/// cannot take the address of an exported function itself (a WebAssembly
/// host, where a callback is an index into the module's own function
/// table).
#[unsafe(no_mangle)]
pub extern "C" fn hegel_output_stderr_callback() -> hegel_output_callback_t {
    Some(hegel_output_stderr)
}

/// Returns a new error reporting context initialized with an empty message.
/// Never returns NULL. Must be freed with `hegel_context_free`.
#[unsafe(no_mangle)]
pub extern "C" fn hegel_context_new() -> *mut HegelContext {
    Box::into_raw(Box::new(HegelContext {
        last_error: String::new().into(),
    }))
}

/// Parameters:
/// `ctx`: The context being freed. No-op when called with NULL.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_context_free(ctx: *mut HegelContext) -> hegel_result_t {
    if !ctx.is_null() {
        drop(unsafe { Box::from_raw(ctx) });
    }
    HEGEL_OK
}

/// Parameters:
/// `ctx`: The context to read.
///
/// Returns the most recent error message recorded on `ctx`, or the empty
/// string if the most recent call taking `ctx` succeeded or `ctx` is NULL.
/// The string borrows the context's internal buffer and is invalidated by
/// the next call taking the same context.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_context_last_error(ctx: *const HegelContext) -> hegel_string_t {
    match unsafe { ctx.as_ref() } {
        Some(c) => c.last_error.string,
        None => hegel_string_t {
            data: c"".as_ptr(),
            len: 0,
        },
    }
}

/// Record `msg` as `ctx`'s most recent error. A NULL `ctx` discards the
/// message (the caller opted out of error reporting).
fn set_last_error(ctx: *mut HegelContext, msg: &str) {
    if let Some(c) = unsafe { ctx.as_mut() } {
        c.last_error = msg.to_string().into();
    }
}

/// Reset `ctx`'s error message to empty at the start of a fallible call. A
/// NULL `ctx` is a no-op. Skips the allocation when the message is already
/// empty — this runs at the top of every draw in the hot loop.
fn clear_last_error(ctx: *mut HegelContext) {
    if let Some(c) = unsafe { ctx.as_mut() } {
        if c.last_error.string.len != 0 {
            c.last_error.value.clear();
            c.last_error.value.push('\0');
            c.last_error.string.len = 0;
        }
    }
}

/// A settings handle is built up with setters, handed to `hegel_run_start`,
/// and then freed. Settings can be reused across runs.
///
/// A configured handle may be shared across threads, but do not call setters
/// concurrently on the same handle, or concurrently with
/// `hegel_settings_get_database` reads of it.
pub struct HegelSettings {
    inner: Settings,
    /// Optional database key used by the runner for example storage / replay.
    /// Not part of `Settings` itself in upstream hegel; passed as a separate
    /// argument to `run_native_async` on `hegel_run_start`.
    database_key: Option<String>,
    /// The database value as `hegel_settings_get_database` reports it:
    /// `None` for unset, an empty string for disabled, else the path. Kept
    /// in step with `inner.database` by the constructors and
    /// `hegel_settings_set_database` so the getter can hand out a borrowed
    /// pointer.
    database_c: Option<StoredString>,
    /// The observability value as `hegel_settings_get_observability`
    /// reports it: `None` for disabled, an empty string for the default
    /// directory, else the path. Kept in step with `inner.observability`
    /// like `database_c`.
    observability_c: Option<StoredString>,
    /// Where the test under these settings lives. Like the database key,
    /// per-test identity rather than a setting: not part of `Settings` and
    /// not snapshotted into profiles.
    test_location: Option<TestLocation>,
}

impl HegelSettings {
    fn from_settings(inner: Settings) -> Self {
        let mut settings = HegelSettings {
            inner,
            database_key: None,
            database_c: None,
            observability_c: None,
            test_location: None,
        };
        settings.sync_database_c();
        settings.sync_observability_c();
        settings
    }

    /// Bring `observability_c` in step with `inner.observability`.
    fn sync_observability_c(&mut self) {
        self.observability_c = match &self.inner.observability {
            Observability::Disabled => None,
            Observability::Default => Some(String::new().into()),
            Observability::Path(path) => Some(path.clone().into()),
        };
    }

    /// Bring `database_c` in step with `inner.database`.
    fn sync_database_c(&mut self) {
        self.database_c = match &self.inner.database {
            Database::Unset => None,
            Database::Disabled => Some(String::new().into()),
            Database::Path(path) => Some(path.clone().into()),
        };
    }

    /// The reporter for a run or blob replay under these settings, writing
    /// to `output`: `None` when no test location was set.
    fn reporter(&self, output: &Output) -> Option<Reporter> {
        self.test_location
            .clone()
            .map(|location| Reporter::new(location, output.clone()))
    }
}

/// State shared by every handle in a clone *family* — the handle produced by
/// `hegel_next_test_case` / `hegel_test_case_from_blob` and every
/// `hegel_test_case_clone` descended from it.
///
/// The completion status and run ack are family-wide: marking any handle
/// complete marks the whole family. Each handle draws from its own *stream*
/// data source (see [`HegelTestCase::stream`]) — the root handle from the
/// family's root stream, each clone from the independent stream
/// `hegel_test_case_clone` created for it — so concurrent draws on
/// different handles generate independently and deterministically.
///
/// Every handle owns one `Arc<FamilyShared>` reference; the run keeps its own
/// reference too. The `Arc` strong count is the family's reference count, so
/// the engine state is dropped only once every handle has been freed and the
/// run has released its reference.
struct FamilyShared {
    /// The family's root-stream data source. Every handle keeps the family
    /// alive; the root handle also draws from this source, and completion
    /// (which is family-wide in the engine) is reported through it.
    ds: Arc<dyn DataSource + Send + Sync>,
    /// Family-wide completion status. Set once via `compare_exchange` in
    /// [`Self::complete`] so `ds.mark_complete` runs exactly once, no matter
    /// which handle reports it.
    completed: AtomicBool,
    /// Publishes the completed output and observation before the run resumes.
    finished: AtomicBool,
    /// The family's pretty-printer document, created (empty, at the default
    /// width) with the family so that every handle's print region can anchor
    /// deterministically the moment the handle is cloned. Each handle writes
    /// into its own region of it (see [`HegelTestCase::print_target`]), and
    /// the engine prints it as it becomes final (see [`CaseOutput`]).
    printer: Arc<Mutex<Printer>>,
    /// Whether an explicit `max_width` has been configured through
    /// `hegel_test_case_printer` options. The first explicit configuration
    /// wins; later conflicting ones error. Only read and written under the
    /// `printer` lock.
    printer_width_configured: AtomicBool,
    /// When the test case started — the zero of the `+X.XXXms` offsets in
    /// the worker attribution `hegel_test_case_set_worker` turns on. `None`
    /// on a platform without a monotonic clock, where the offsets read 0.
    started: Option<crate::sys::Instant>,
    /// Reports the outcome to Antithesis on completion. Only a standalone
    /// (`hegel_test_case_from_blob`) family reports per case: the replay is
    /// the whole test, and its outcome is the verdict. A run-owned family
    /// carries `None`; the run reports once its result is known.
    reporter: Option<Reporter>,
    output: CaseOutput,
}

impl FamilyShared {
    /// Send on the part of the document that can no longer change.
    fn flush_output(&self) {
        let text = self.printer.lock().take_final().unwrap_or_default();
        self.output.deliver(&text);
    }

    /// Send on the rest of the document of the completed test case, its
    /// diagnostic, and for a failure stamped for capture, keep it all as
    /// the report of the failure's origin.
    fn finish_output(&self, outcome: &TestCaseResult) {
        let rest = match self.printer.lock().take_rest() {
            Ok(rest) => rest,
            Err(e) => format!(
                "Failed to render this test case's printed output ({e}). This indicates \
                 a bug in printing code the test uses: check for unbalanced \
                 begin_group/end_group calls."
            ),
        };
        self.output.deliver(&rest);
        if let Some(case) = &self.output.observation {
            case.lock().finish(self);
        }
        match outcome {
            TestCaseResult::Interesting(failure) => {
                let text = self.output.failure.lock().take();
                let (summary, detail) = text.map_or((None, None), |t| (t.summary, t.detail));
                if let Some(live) = &self.output.live {
                    let shown = if self.output.live_detail {
                        detail.as_ref().or(summary.as_ref())
                    } else {
                        summary.as_ref()
                    };
                    for line in shown.into_iter().flat_map(|text| text.lines()) {
                        live.line(line);
                    }
                }
                if let Some(captures) = &self.output.capture {
                    let lines = core::mem::take(&mut *self.output.kept.lock());
                    captures.lock().insert(
                        failure.origin.clone(),
                        Report {
                            lines,
                            diagnostic: detail,
                        },
                    );
                }
            }
            TestCaseResult::Invalid | TestCaseResult::Overrun if self.output.stop_reasons => {
                if let Some(live) = &self.output.live {
                    live.line(if matches!(outcome, TestCaseResult::Invalid) {
                        "Test case stopped: failed assumption"
                    } else {
                        "Test case stopped: out of data"
                    });
                }
            }
            _ => {}
        }
    }

    /// Claim family-wide completion. First caller wins: it records `outcome`
    /// on the data source; every later call — a racing clone, or the run
    /// tearing down an in-flight case — is a no-op. This is the single home
    /// of the exactly-once completion protocol.
    fn complete(&self, outcome: &TestCaseResult) {
        if self
            .completed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.ds.mark_complete(outcome);
            if let Some(reporter) = &self.reporter {
                reporter.report(!matches!(outcome, TestCaseResult::Interesting(_)));
            }
            self.finish_output(outcome);
            self.finished.store(true, Ordering::Release);
        }
    }
}

/// What a run keeps of the latest test case stamped for capture that failed
/// at an origin: the lines it printed, and its diagnostic.
struct Report {
    lines: Vec<String>,
    diagnostic: Option<String>,
}

/// The report of each failing origin, kept by a run.
type Captures = Mutex<BTreeMap<String, Report>>;

/// Where a run sends the printed output of its test cases.
#[derive(Clone)]
struct RunOutputPolicy {
    /// Streamed here as it becomes final: a verbose run's, when the run has
    /// an output destination.
    live: Option<Output>,
    /// Whether a failing test case's `detail` is streamed rather than its
    /// `summary`: a debug run's.
    live_detail: bool,
    /// Whether a quiet run keeps nothing for its failure reports.
    quiet: bool,
    captures: Arc<Captures>,
}

impl RunOutputPolicy {
    fn new(settings: &Settings) -> Self {
        let streams = settings.output.has_destination()
            && matches!(settings.verbosity, Verbosity::Verbose | Verbosity::Debug);
        RunOutputPolicy {
            live: streams.then(|| settings.output.clone()),
            live_detail: streams && settings.verbosity == Verbosity::Debug,
            quiet: settings.verbosity == Verbosity::Quiet,
            captures: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }

    /// The routing of a test case the engine did or did not stamp for
    /// capture.
    fn case(&self, stamped: bool) -> CaseOutput {
        let capture = (stamped && !self.quiet).then(|| Arc::clone(&self.captures));
        CaseOutput {
            observation: None,
            wants_detail: self.live_detail || capture.is_some(),
            live: self.live.clone(),
            live_detail: self.live_detail,
            capture,
            stop_reasons: self.live.is_some(),
            stamped,
            kept: Mutex::new(Vec::new()),
            failure: Mutex::new(None),
        }
    }
}

/// How a failing test case failed, as passed to `hegel_mark_complete`.
struct FailureText {
    summary: Option<String>,
    detail: Option<String>,
}

/// Where one test case's printed output goes, fixed when the case starts.
/// The document is laid out as it becomes final (see
/// [`Printer::take_final`]) and each line is streamed to `live` and kept
/// for `capture`; when neither wants it, it is dropped, so a test case
/// keeps only the part of its document that may still change.
struct CaseOutput {
    observation: Option<Box<Mutex<observability::TestCaseObservation>>>,
    live: Option<Output>,
    /// Whether a failure prints its `detail` on `live` instead of its
    /// `summary`.
    live_detail: bool,
    /// Where the lines and diagnostic of a failing case are kept for the
    /// failure report.
    capture: Option<Arc<Captures>>,
    /// Whether a rejected or overrun case says why it stopped on `live`.
    stop_reasons: bool,
    /// Whether the engine keeps this test case as the representative of
    /// its failure, which a quiet run does without keeping its output.
    stamped: bool,
    /// Whether a failure must come with its `detail`.
    wants_detail: bool,
    kept: Mutex<Vec<String>>,
    failure: Mutex<Option<FailureText>>,
}

impl CaseOutput {
    /// A `hegel_test_case_from_blob` replay's: its output and failure are
    /// printed in full to its own destination, unless the run is quiet.
    fn replay(settings: &Settings) -> Self {
        let live = (settings.verbosity != Verbosity::Quiet && settings.output.has_destination())
            .then(|| settings.output.clone());
        CaseOutput {
            observation: None,
            wants_detail: live.is_some(),
            live_detail: true,
            live,
            capture: None,
            stop_reasons: false,
            stamped: false,
            kept: Mutex::new(Vec::new()),
            failure: Mutex::new(None),
        }
    }

    fn wants_output(&self) -> bool {
        self.observation.is_some() || self.live.is_some() || self.stamped
    }

    fn deliver(&self, text: &str) {
        for line in text.lines() {
            if let Some(live) = &self.live {
                live.line(line);
            }
            if self.capture.is_some() || self.observation.is_some() {
                self.kept.lock().push(line.to_string());
            }
        }
    }
}

/// Per-handle state guarded by the handle's own lock.
struct LocalState {
    /// Whether `hegel_mark_complete` has already been called on this handle,
    /// which only the root handle can be: calling it twice is a usage error.
    completed: bool,
}

/// A test-case handle is what a test body draws from. The caller drives it
/// with the per-test-case primitives, concludes it with
/// `hegel_mark_complete`, and releases it with `hegel_test_case_free`.
///
/// A test case is a single execution of the test function and the concrete
/// values generated for it. Cloning a handle yields more handles onto the
/// same test case, each with its own choice sequence.
pub struct HegelTestCase {
    family: Arc<FamilyShared>,
    /// The independent stream this handle draws from: the family's root
    /// stream for the root handle, a cloned stream for a
    /// `hegel_test_case_clone` handle.
    stream: Arc<dyn DataSource + Send + Sync>,
    /// This handle's region of the family document: the document body for
    /// the root handle, and for a clone a hole opened in its parent's region
    /// at the moment the clone was made. Because a handle is only cloned
    /// from its owning thread, the anchor position — and therefore where the
    /// clone's output appears in the final document — is deterministic,
    /// however the threads are later scheduled.
    print_target: PrinterTarget,
    /// The concurrent worker this handle's output is attributed to
    /// (`hegel_test_case_set_worker`), or [`NO_WORKER`]. Shared with the
    /// printer handles fetched from this handle, so an attribution set after
    /// a printer was fetched still applies to it; copied — not shared — into
    /// the handles derived from this one, which may be attributed on their
    /// own.
    worker: Arc<AtomicI64>,
    local: Mutex<LocalState>,
}

impl Drop for HegelTestCase {
    fn drop(&mut self) {
        if let PrinterTarget::Slot(slot) = self.print_target {
            self.family.printer.lock().release(slot);
        }
    }
}

/// The `worker` value of a handle attributed to no worker.
const NO_WORKER: i64 = -1;

/// The state a printer handle stamps lines from: the worker attribution
/// cell of the test-case handle it was fetched from and the family's start
/// time.
struct Attribution {
    worker: Arc<AtomicI64>,
    started: Option<crate::sys::Instant>,
}

impl Attribution {
    /// The `[worker N +X.XXXms] ` prefix for a line recorded now, or `None`
    /// while no worker is set.
    fn line_prefix(&self) -> Option<String> {
        let worker = self.worker.load(Ordering::Acquire);
        if worker == NO_WORKER {
            return None;
        }
        let elapsed = self
            .started
            .map_or(core::time::Duration::ZERO, |started| started.elapsed());
        let ms = elapsed.as_secs_f64() * 1000.0;
        Some(format!("[worker {worker} +{ms:.3}ms] "))
    }
}

/// Box `value` and leak it to a raw pointer for the C ABI.
///
/// The `Send + Sync` bound is the point: every `HegelTestCase` is allocated
/// through here, so it is a compile-time check that the handle stays
/// `Send + Sync` (its `Arc<FamilyShared>` shared, its `Mutex`es `Sync`). The C
/// consumer relies on that when it moves a handle, or shares a family, between
/// threads.
fn into_raw_send_sync<T: Send + Sync>(value: T) -> *mut T {
    Box::into_raw(Box::new(value))
}

/// The engine future a run drives: the whole exploration (database replay,
/// generation, targeting, shrinking), suspended at each offered test case.
type EngineFuture = Pin<Box<dyn Future<Output = Result<TestRunResult, RunError>> + Send>>;

/// In-flight property-test run.
///
/// The caller starts a run, repeatedly asks for the next test case, reports
/// its outcome, and reads the run result after all test cases have been
/// run.
///
/// The run handle owns the suspended run loop as a future, and each
/// `hegel_next_test_case` call resumes it on the calling thread until it
/// returns the next test case or finishes.
pub struct HegelRun {
    observations: observability::ObservabilityConfig,
    /// The suspended engine. `None` once the run has produced its result.
    engine: Option<EngineFuture>,
    /// The exchange the engine offers each test case's data source through;
    /// the engine future holds the other reference.
    exchange: Arc<CaseExchange>,
    // The run's own reference to the current test case's family.
    //
    // The handle returned to the caller from `hegel_next_test_case` is freed
    // by the caller (via `hegel_test_case_free`); this is a *separate*
    // reference the run holds so the data source stays alive while the run is
    // reading it, and so the caller freeing its handle early does not drop the
    // family. It is released (decrementing the family refcount) when the run
    // advances to the next case or is freed.
    current_family: Option<Arc<FamilyShared>>,
    result: Option<HegelRunResult>,
    /// Reports the run's verdict to Antithesis when the result is known;
    /// `None` when the settings carried no test location.
    reporter: Option<Reporter>,
    output: RunOutputPolicy,
}

impl HegelRun {
    /// Record the finished run's result, releasing the engine, and report the
    /// verdict: passed only when the property held, so a run-level error
    /// counts as a failure too.
    fn finish(&mut self, result: HegelRunResult) {
        if let Some(reporter) = &self.reporter {
            reporter.report(result.status() == hegel_run_status_t::HEGEL_RUN_STATUS_PASSED);
        }
        let mut result = result;
        let mut captures = self.output.captures.lock();
        for failure in &mut result.failures {
            if let Some(report) = captures.remove(failure.origin.as_str()) {
                failure.output = Some(report.lines.join("\n").into());
                failure.diagnostic = report.diagnostic.map(StoredString::from);
            }
        }
        drop(captures);
        self.observations.finish(
            &self.exchange,
            &result.failures,
            result.error.as_ref().map(|e| match e.kind {
                hegel_run_error_kind_t::HEGEL_RUN_ERROR_FLAKY => "test was flaky",
                _ => e.message.as_str(),
            }),
        );
        self.result = Some(result);
        self.engine = None;
    }
}

/// A run result is the outcome of a finished run, returned as a
/// caller-owned copy. It stays valid after `hegel_run_free`, and is
/// released separately.
///
/// A failed run produced counterexamples to the property. An errored run
/// produced no verdict on the property at all, so it has no failures to
/// inspect. A run errors on a failed health check, a nondeterminism
/// mismatch under `error` strictness (the other strictness levels handle
/// the nondeterminism instead), or a violated internal invariant of
/// libhegel.
#[derive(Clone)]
pub struct HegelRunResult {
    failures: Vec<HegelFailure>,
    /// `Some` iff the run ended in a run-level error instead of a verdict.
    error: Option<HegelRunError>,
}

/// A run-level error as the C ABI reports it: the kind and, for a failed
/// health check, which one, alongside the message.
#[derive(Clone)]
struct HegelRunError {
    kind: hegel_run_error_kind_t,
    /// The `hegel_health_check_t` flag of the failed check, or 0 when the
    /// error is not a health check.
    health_check: u32,
    message: StoredString,
}

impl From<&RunError> for HegelRunError {
    fn from(e: &RunError) -> Self {
        use hegel_run_error_kind_t::*;
        let (kind, health_check) = match e {
            RunError::HealthCheck(check, _) => {
                (HEGEL_RUN_ERROR_HEALTH_CHECK, health_check_bits(&[*check]))
            }
            RunError::Flaky(_) => (HEGEL_RUN_ERROR_FLAKY, 0),
            RunError::NonDeterministic(_) => (HEGEL_RUN_ERROR_NONDETERMINISTIC, 0),
            RunError::Unsatisfiable(_) => (HEGEL_RUN_ERROR_UNSATISFIABLE, 0),
            RunError::UsageError(_) => (HEGEL_RUN_ERROR_USAGE, 0),
            RunError::Internal(_) => (HEGEL_RUN_ERROR_INTERNAL, 0),
        };
        HegelRunError {
            kind,
            health_check,
            message: e.to_string().into(),
        }
    }
}

/// One distinct interesting test case surfaced by the run.
/// `hegel_run_result_failure` writes a caller-owned run result.
/// Reading strings within the run result via `hegel_failure_origin` /
/// `_reproduction_blob` returns borrowed strings that stay valid until
/// the memory is released with `hegel_failure_free`. The snapshot is
/// independent of the result and run it came from.
///
/// A failure carries the origin `libhegel` grouped on and the reproduce blob.
/// The diagnostic comes from the stamped final-replay capture; the blob is
/// for reproducing the failure later via `hegel_run_start_blob`.
#[derive(Clone)]
pub struct HegelFailure {
    origin: StoredString,
    /// Base64 failure blob encoding the minimal counterexample's choice
    /// sequence — or, for a nondeterministic failure, its replay state — or
    /// `None` when the engine produced no blob (an unconfirmed
    /// nondeterministic failure, or a failure returned from a blob replay).
    /// Read via `hegel_failure_reproduction_blob`.
    reproduce_blob: Option<StoredString>,
    /// The failure's confirmation standing when the run handled
    /// nondeterminism, quoting the run's own replay evidence; `None` for
    /// a deterministic failure. Read via `hegel_failure_caveat`.
    caveat: Option<StoredString>,
    /// What the failing test case printed, from the latest execution
    /// stamped for capture that failed at this origin; `None` when there was
    /// none. Read via `hegel_failure_output`.
    output: Option<StoredString>,
    /// That execution's `detail` (`hegel_mark_complete`). Read via
    /// `hegel_failure_diagnostic`.
    diagnostic: Option<StoredString>,
}

impl From<Failure> for HegelFailure {
    fn from(f: Failure) -> Self {
        HegelFailure {
            origin: f.origin.into(),
            reproduce_blob: f.reproduce_blob.map(StoredString::from),
            caveat: f.caveat.map(StoredString::from),
            output: None,
            diagnostic: None,
        }
    }
}

impl From<TestRunResult> for HegelRunResult {
    fn from(r: TestRunResult) -> Self {
        HegelRunResult {
            failures: r.failures.into_iter().map(HegelFailure::from).collect(),
            error: None,
        }
    }
}

impl HegelRunResult {
    /// A run that ended in a run-level error: no failures, with the kind
    /// exposed via `hegel_run_result_error_kind` and the message via
    /// `hegel_run_result_error`.
    fn from_error(e: &RunError) -> Self {
        HegelRunResult {
            failures: Vec::new(),
            error: Some(HegelRunError::from(e)),
        }
    }

    fn status(&self) -> hegel_run_status_t {
        if self.error.is_some() {
            hegel_run_status_t::HEGEL_RUN_STATUS_ERROR
        } else if self.failures.is_empty() {
            hegel_run_status_t::HEGEL_RUN_STATUS_PASSED
        } else {
            hegel_run_status_t::HEGEL_RUN_STATUS_FAILED
        }
    }
}

/// Replace interior NULs (which can't appear in C strings) with the
/// REPLACEMENT CHARACTER. Hegel-produced diagnostic strings shouldn't
/// contain NULs, but defending against that here means the caller never
/// sees a `CString` construction fail.
fn cstring_lossy(s: &str) -> CString {
    let sanitized: String = s
        .chars()
        .map(|c| if c == '\0' { '\u{FFFD}' } else { c })
        .collect();
    let mut bytes = sanitized.into_bytes();
    bytes.push(0);
    // SAFETY: `sanitized` contains no U+0000, and no other char's UTF-8
    // encoding contains a zero byte, so the only NUL in `bytes` is the
    // terminator pushed above.
    unsafe { CString::from_vec_with_nul_unchecked(bytes) }
}

/// Parameters:
/// `out_settings`: Receives a handle initialized from the default settings
///   profile.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when profile resolution
/// fails: a default-profile setting names an unknown profile, or a
/// `hegel.toml` is malformed. Read the message with
/// `hegel_context_last_error`.
///
/// A profile is a named settings delta. Two names are reserved: `base` is
/// the immutable base settings (100 test cases, all phases enabled, normal
/// verbosity, no seed, the disk database under `.hegel/`), and `default`
/// is the default profile, the one in effect when nothing names a profile:
/// the strongest set of `hegel_set_default_profile`, the
/// `HEGEL_DEFAULT_PROFILE` environment variable, and the top-level
/// `default = "<profile>"` entry in `hegel.toml`, else the detected
/// environment (`workload` inside Antithesis, detected via
/// `ANTITHESIS_OUTPUT_DIR`, or `ci` on a CI server, detected via `CI`,
/// `GITHUB_ACTIONS`, and similar variables), else `development`. This
/// function resolves `default`.
///
/// Three ordinary profiles ship with libhegel: `development` (the base
/// settings, unchanged — what local runs get), `ci` (derandomization on,
/// database disabled, the `too_slow` health check suppressed), and
/// `workload` (database disabled, every health check suppressed). A custom profile without an explicit `extends` extends
/// `default`, skipping any candidate already in its chain, so it sits on
/// `ci` when resolved on a CI server and on `development` locally. The
/// shipped profiles themselves extend `base` and never layer over one
/// another. Extending or selecting `base` pins the plain base settings.
///
/// Profiles are modified and defined in a `hegel.toml` found in the current
/// directory or the nearest ancestor, and registered programmatically with
/// `hegel_settings_register_profile`; use `hegel_settings_new_for_profile`
/// to resolve one by name.
///
/// Whichever profile a handle starts from, `base` included, the settings
/// environment variables are applied over it before the handle is
/// returned, so they win over every profile and `hegel.toml` while the
/// setters called on the handle afterwards win over them:
///
/// - `HEGEL_TEST_CASES`: a positive integer, the `test_cases` value.
/// - `HEGEL_DATABASE`: `disabled` turns the database off; any other value
///   is its path.
/// - `HEGEL_STATISTICS`: anything but `0` turns `show_statistics` on.
/// - `HEGEL_SEED`: an integer fixes the seed; `none` clears one.
/// - `HEGEL_DERANDOMIZE`, `HEGEL_PRINT_BLOB`,
///   `HEGEL_STOP_ON_FIRST_FAILURE`, `HEGEL_UNBOUNDED_CHOICES` and
///   `HEGEL_REPORT_MULTIPLE_FAILURES`: `true`, `1` or `yes`, or `false`,
///   `0` or `no`.
/// - `HEGEL_NONDETERMINISM_STRICTNESS`: `quiet`, `warn` or `error`, the
///   `nondeterminism_strictness` value.
/// - `HEGEL_VERBOSITY`: `quiet`, `normal`, `verbose` or `debug`, the
///   `verbosity` value.
/// - `HEGEL_BACKEND`: `default` or `urandom`, the `backend` value.
/// - `HEGEL_PHASES`: the `phases` value as comma-separated phase names
///   (`explicit`, `reuse`, `generate`, `target`, `shrink`), or `none` for
///   no phases.
/// - `HEGEL_SUPPRESS_HEALTH_CHECK`: the `suppress_health_check` value as
///   comma-separated check names (`filter_too_much`, `too_slow`,
///   `test_cases_too_large`, `large_initial_test_case`), `all` for every
///   check, or `none` for no checks.
/// - `HEGEL_OBSERVABILITY`: `default`, `true` or `1` writes observability
///   records to `.hegel/observed/`; `disabled`, `false` or `0` writes none;
///   any other value is the directory to write them to.
/// - `HEGEL_OBSERVABILITY_PHASES`: the `observability_phases` value as
///   comma-separated phase names, as for `HEGEL_PHASES`.
///
/// An empty variable is ignored. A malformed one makes this function (and
/// `hegel_settings_new_for_profile`) fail with `HEGEL_E_INVALID_ARG` and a
/// message naming the variable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_new(
    ctx: *mut HegelContext,
    out_settings: *mut *mut HegelSettings,
) -> hegel_result_t {
    unsafe { settings_new_for_profile(ctx, None, out_settings, "hegel_settings_new") }
}

/// Parameters:
/// `name`: The profile to resolve: reserved (`base`, `default`), shipped
///   (`development`, `ci`, `workload`), defined in `hegel.toml`, or
///   registered with `hegel_settings_register_profile`.
/// `out_settings`: Receives a handle initialized from that profile.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when the profile is unknown,
/// a `hegel.toml` is malformed, or a settings environment variable is
/// malformed. Read the message with `hegel_context_last_error`.
///
/// Selecting a profile by name does not change what the default profile is:
/// the named profile still implicitly extends `default` (see
/// `hegel_settings_new`), so it layers over the environment's profile —
/// except `base`, which is always the plain base settings. The settings
/// environment variables listed under `hegel_settings_new` apply to the
/// result either way.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_new_for_profile(
    ctx: *mut HegelContext,
    name: hegel_string_t,
    out_settings: *mut *mut HegelSettings,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Ok(name) = (unsafe { name.as_str() }) else {
        set_last_error(
            ctx,
            "hegel_settings_new_for_profile: name is not valid UTF-8",
        );
        return HEGEL_E_INVALID_ARG;
    };
    unsafe {
        settings_new_for_profile(
            ctx,
            Some(name),
            out_settings,
            "hegel_settings_new_for_profile",
        )
    }
}

/// Shared body of `hegel_settings_new` and `hegel_settings_new_for_profile`.
unsafe fn settings_new_for_profile(
    ctx: *mut HegelContext,
    name: Option<&str>,
    out_settings: *mut *mut HegelSettings,
    func: &str,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_settings.is_null() {
        set_last_error(ctx, &format!("{func}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    let settings = match crate::profiles::settings_for(name) {
        Ok(settings) => settings,
        Err(e) => {
            set_last_error(ctx, &format!("{func}: {e}"));
            return HEGEL_E_INVALID_ARG;
        }
    };
    let s = Box::into_raw(Box::new(HegelSettings::from_settings(settings)));
    unsafe { *out_settings = s };
    HEGEL_OK
}

/// Parameters:
/// `s`: The handle to free. Safe to call with NULL.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_free(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !s.is_null() {
        drop(unsafe { Box::from_raw(s) });
    }
    HEGEL_OK
}

/// Resolve a settings handle for a setter, recording a diagnostic and
/// returning `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn settings_mut<'a>(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    func: &str,
) -> Result<&'a mut HegelSettings, hegel_result_t> {
    match unsafe { s.as_mut() } {
        Some(h) => Ok(h),
        None => {
            set_last_error(ctx, &format!("{func}: settings pointer is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Resolve a settings handle for a getter, recording a diagnostic and
/// returning `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn settings_ref<'a>(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    func: &str,
) -> Result<&'a HegelSettings, hegel_result_t> {
    match unsafe { s.as_ref() } {
        Some(h) => Ok(h),
        None => {
            set_last_error(ctx, &format!("{func}: settings pointer is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Parameters:
/// `backend`: A `hegel_backend_t` value selecting the source of
///   randomness.
///
/// Returns `HEGEL_OK`.
///
/// The enum-valued setters take `uint32_t` rather than the enum type so
/// that an out-of-range value is an error instead of undefined behavior.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_backend(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    backend: u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_backend") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    match backend {
        x if x == hegel_backend_t::HEGEL_BACKEND_DEFAULT as u32 => {
            handle.inner = handle.inner.clone().backend(Backend::Default);
        }
        x if x == hegel_backend_t::HEGEL_BACKEND_URANDOM as u32 => {
            handle.inner = handle.inner.clone().backend(Backend::Urandom);
        }
        _ => {
            set_last_error(
                ctx,
                &format!("hegel_settings_set_backend: unknown backend {backend}"),
            );
            return HEGEL_E_INVALID_ARG;
        }
    }
    HEGEL_OK
}

/// Parameters:
/// `n`: Maximum number of valid test cases to run before declaring the
///   property held. 100 by default. Cases rejected by an assumption do not
///   count against this budget.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_test_cases(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    n: u64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_test_cases") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    handle.inner = handle.inner.clone().test_cases(n);
    HEGEL_OK
}

/// Parameters:
/// `v`: Controls the output verbosity. See `hegel_verbosity_t`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_verbosity(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    v: u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_verbosity") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    let verbosity = match v {
        x if x == hegel_verbosity_t::HEGEL_VERBOSITY_QUIET as u32 => Verbosity::Quiet,
        x if x == hegel_verbosity_t::HEGEL_VERBOSITY_NORMAL as u32 => Verbosity::Normal,
        x if x == hegel_verbosity_t::HEGEL_VERBOSITY_VERBOSE as u32 => Verbosity::Verbose,
        x if x == hegel_verbosity_t::HEGEL_VERBOSITY_DEBUG as u32 => Verbosity::Debug,
        _ => {
            set_last_error(
                ctx,
                &format!("hegel_settings_set_verbosity: unknown verbosity {v}"),
            );
            return HEGEL_E_INVALID_ARG;
        }
    };
    handle.inner = handle.inner.clone().verbosity(verbosity);
    HEGEL_OK
}

/// Parameters:
/// `strictness`: How the run reacts when it detects nondeterministic test
///   behavior. See `hegel_nondeterminism_strictness_t`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_nondeterminism_strictness(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    strictness: u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle =
        match unsafe { settings_mut(ctx, s, "hegel_settings_set_nondeterminism_strictness") } {
            Ok(h) => h,
            Err(rc) => return rc,
        };
    use hegel_nondeterminism_strictness_t as c;
    let strictness = match strictness {
        x if x == c::HEGEL_NONDETERMINISM_QUIET as u32 => NondeterminismStrictness::Quiet,
        x if x == c::HEGEL_NONDETERMINISM_WARN as u32 => NondeterminismStrictness::Warn,
        x if x == c::HEGEL_NONDETERMINISM_ERROR as u32 => NondeterminismStrictness::Error,
        _ => {
            set_last_error(
                ctx,
                &format!(
                    "hegel_settings_set_nondeterminism_strictness: unknown strictness {strictness}"
                ),
            );
            return HEGEL_E_INVALID_ARG;
        }
    };
    handle.inner = handle.inner.clone().nondeterminism_strictness(strictness);
    HEGEL_OK
}

/// Parameters:
/// `seed`: The RNG seed to initialize generation with.
/// `has_seed`: When `false` (the default), libhegel picks a fresh random
///   seed at run start.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_seed(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    seed: u64,
    has_seed: bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_seed") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    handle.inner = handle
        .inner
        .clone()
        .seed(if has_seed { Some(seed) } else { None });
    HEGEL_OK
}

/// Parameters:
/// `derandomize`: Derive the seed from a stable hash of the database key
///   instead of fresh randomness when no explicit seed is set.
///
/// Returns `HEGEL_OK`.
///
/// Useful in CI, where you want repeated runs of one test to be
/// deterministic but different tests to still see different inputs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_derandomize(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    derandomize: bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_derandomize") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    handle.inner = handle.inner.clone().derandomize(derandomize);
    HEGEL_OK
}

/// Parameters:
/// `yes`: When `true`, libhegel keeps generating after the first failure
///   to surface additional distinct bugs. Failures from different locations
///   in the program are considered distinct bugs. The final result lists
///   all of them. When `false`, the run stops after the first failing
///   example.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_report_multiple_failures(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    yes: bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle =
        match unsafe { settings_mut(ctx, s, "hegel_settings_set_report_multiple_failures") } {
            Ok(h) => h,
            Err(rc) => return rc,
        };
    handle.inner = handle.inner.clone().report_multiple_failures(yes);
    HEGEL_OK
}

/// Parameters:
/// `yes`: When `true` (the default), libhegel stops generating once it has
///   found a failure and moves on to shrinking and reporting it. When
///   `false`, the run uses its whole `test_cases` budget before reporting,
///   whatever it finds along the way: a database replay that reproduces a
///   failure no longer skips generation, and every stored failure is
///   replayed. Every distinct failure found is persisted either way; with
///   `report_multiple_failures` off only the smallest is shrunk and
///   reported.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_stop_on_first_failure(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    yes: bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_stop_on_first_failure") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    handle.inner = handle.inner.clone().stop_on_first_failure(yes);
    HEGEL_OK
}

/// Parameters:
/// `yes`: When `true`, libhegel prints a statistics block on the run's
///   output at the end of the run. It reports phase durations, typical
///   runtimes, outcomes, shrink attempts, target scores, nondeterminism
///   measurements and the stop reason. Draw times are included for phases
///   where every case supplied draw timings. For each label recorded with
///   `hegel_event`, it reports the fraction of passing or failing generation cases it
///   occurred in, and for each label recorded with `hegel_event_value`, a
///   distribution summary of the observed values. Defaults to off.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_show_statistics(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    yes: bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_show_statistics") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    handle.inner = handle.inner.clone().show_statistics(yes);
    HEGEL_OK
}

/// Parameters:
/// `yes`: When `true`, a test case may make any number of choices (draws,
///   spans, collection and clone steps). By default a test case is
///   concluded as an overrun once it has made 2^20 choices: the draw that
///   would exceed the limit returns `HEGEL_E_STOP_TEST`, and the frontend
///   reports the case with `HEGEL_STATUS_OVERRUN`. Suppressing the
///   `TestCasesTooLarge` health check (see
///   `hegel_settings_set_suppress_health_check`) removes the limit too. A
///   long-running test case — a concurrent state machine driven for hours,
///   say — needs it removed; the cost is the memory to record every choice
///   it makes.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_unbounded_choices(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    yes: bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_unbounded_choices") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    handle.inner = handle.inner.clone().unbounded_choices(yes);
    HEGEL_OK
}

/// Parameters:
/// `database`: NULL sets it to the default: `./.hegel/examples/`, including
///   resetting a value the handle already carries. `""` disables the
///   database entirely. Discovered failures will not be stored. Anything
///   else is used as the database root directory. The directory will be
///   created if it does not already exist.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_database(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    database: *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_database") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if database.is_null() {
        handle.inner.database = Database::Unset;
        handle.database_c = None;
        return HEGEL_OK;
    }
    let cstr = unsafe { (*database).as_str() };
    match cstr {
        Ok("") => {
            handle.inner = handle.inner.clone().database(None);
            handle.database_c = Some(String::new().into());
            HEGEL_OK
        }
        Ok(path) => {
            handle.inner = handle.inner.clone().database(Some(path.to_string()));
            handle.database_c = Some(path.to_string().into());
            HEGEL_OK
        }
        Err(_) => {
            set_last_error(ctx, "hegel_settings_set_database: path is not valid UTF-8");
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Parameters:
/// `key`: Scopes stored and replayed examples. NULL clears it (the
///   default).
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_database_key(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    key: *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let hs = match unsafe { settings_mut(ctx, s, "hegel_settings_set_database_key") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if key.is_null() {
        hs.database_key = None;
        return HEGEL_OK;
    }
    match unsafe { (*key).as_str() } {
        Ok(k) => {
            hs.database_key = Some(k.to_string());
            HEGEL_OK
        }
        Err(_) => {
            set_last_error(
                ctx,
                "hegel_settings_set_database_key: key is not valid UTF-8",
            );
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Parameters:
/// `file`: The source file the test is defined in.
/// `begin_line`: The line in `file` where the test's definition begins.
/// `class_name`: The class, module or package enclosing the test function.
/// `function`: The name of the test function.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` if any string is absent or
/// not valid UTF-8.
///
/// Records where the test under these settings lives. Inside
/// [Antithesis](https://antithesis.com/) (detected via
/// `ANTITHESIS_OUTPUT_DIR`), libhegel then reports the verdict of every run
/// started from these settings, and of every test case replayed from a blob
/// with them, as one `always` assertion in the SDK format Antithesis
/// collects — identified as `<class_name>::<function> passes properties` and
/// located at `file:begin_line` — so the property is listed alongside the
/// assertions in the system under test and flagged when it fails. The
/// function name also appears in unsatisfiable run errors, and the location
/// identifies the property in observations. Like the database key, the
/// location is per-test identity rather than a setting:
/// `hegel_settings_register_profile` does not snapshot it.
/// Each call replaces the previous location.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_test_location(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    file: hegel_string_t,
    begin_line: u32,
    class_name: hegel_string_t,
    function: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let hs = match unsafe { settings_mut(ctx, s, "hegel_settings_set_test_location") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    const FN: &str = "hegel_settings_set_test_location";
    let read = |name: &str, p: hegel_string_t| unsafe { required_utf8_arg(ctx, FN, name, p) };
    let (file, class, function) = match (
        read("file", file),
        read("class_name", class_name),
        read("function", function),
    ) {
        (Ok(file), Ok(class), Ok(function)) => (file, class, function),
        (Err(rc), _, _) | (_, Err(rc), _) | (_, _, Err(rc)) => return rc,
    };
    hs.test_location = Some(TestLocation {
        function,
        class,
        file,
        begin_line,
    });
    HEGEL_OK
}

/// Parameters:
/// `phases`: A bitwise OR of `hegel_phase_t` values to toggle phases. The
///   default is `HEGEL_PHASE_ALL`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_phases(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    phases: u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_phases") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    let v = phases_from_bits(phases);
    handle.inner = handle.inner.clone().phases(v);
    HEGEL_OK
}

fn phases_from_bits(bits: u32) -> Vec<Phase> {
    use hegel_phase_t::*;
    [
        (HEGEL_PHASE_EXPLICIT, Phase::Explicit),
        (HEGEL_PHASE_REUSE, Phase::Reuse),
        (HEGEL_PHASE_GENERATE, Phase::Generate),
        (HEGEL_PHASE_TARGET, Phase::Target),
        (HEGEL_PHASE_SHRINK, Phase::Shrink),
    ]
    .into_iter()
    .filter(|&(bit, _)| bits & bit as u32 != 0)
    .map(|(_, phase)| phase)
    .collect()
}

/// Parameters:
/// `observability`: Where to write a JSON record of each observed test case,
///   in `YYYY-MM-DD_testcases.jsonl`, and the run statistics, in
///   `YYYY-MM-DD_info.jsonl`. It takes the `observability` vocabulary of
///   `hegel.toml` and `HEGEL_OBSERVABILITY`: `"disabled"`, `"false"` or
///   `"0"` writes no files; `"default"`, `"true"`, `"1"` or `""` writes to
///   `./.hegel/observed/`; anything else is used as the directory, which
///   will be created if it does not already exist. NULL sets it to the
///   default, writing no files, including resetting a value the handle
///   already carries. Observability callbacks receive records either way.
///
/// Files are named for the UTC date, one JSON object per line. The first
/// write each day removes files in the directory more than eight days old.
/// Browser builds write no files. Set
/// `HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES=1` to include choice nodes and
/// spans in observed cases. The engine reads it once per process.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` if `observability` is not
/// valid UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_observability(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    observability: *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_observability") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    let value = if observability.is_null() {
        Observability::Disabled
    } else {
        match unsafe { (*observability).as_str() } {
            Ok("") => Observability::Default,
            Ok(value) => Observability::parse(value),
            Err(_) => {
                set_last_error(
                    ctx,
                    "hegel_settings_set_observability: path is not valid UTF-8",
                );
                return HEGEL_E_INVALID_ARG;
            }
        }
    };
    handle.inner = handle.inner.clone().observability(value);
    handle.sync_observability_c();
    HEGEL_OK
}

/// Parameters:
/// `phases`: A bitwise OR of `hegel_phase_t` values naming the phases whose
///   test cases are observed. The default is `HEGEL_PHASE_GENERATE |
///   HEGEL_PHASE_TARGET`. `HEGEL_PHASE_EXPLICIT` has no effect here.
///   Each reproduced final failure is recorded separately regardless of
///   this mask. Other replays and blob reproductions are excluded.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_observability_phases(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    phases: u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_observability_phases") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    handle.inner = handle
        .inner
        .clone()
        .observability_phases(phases_from_bits(phases));
    HEGEL_OK
}

/// Parameters:
/// `checks`: A bitwise OR of `hegel_health_check_t` values naming the
///   checks to toggle. Each call overwrites the previous suppressions.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_suppress_health_check(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    checks: u32,
) -> hegel_result_t {
    use hegel_health_check_t::*;
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_suppress_health_check") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    let mut v = Vec::new();
    if checks & (HEGEL_HC_FILTER_TOO_MUCH as u32) != 0 {
        v.push(HealthCheck::FilterTooMuch);
    }
    if checks & (HEGEL_HC_TOO_SLOW as u32) != 0 {
        v.push(HealthCheck::TooSlow);
    }
    if checks & (HEGEL_HC_TEST_CASES_TOO_LARGE as u32) != 0 {
        v.push(HealthCheck::TestCasesTooLarge);
    }
    if checks & (HEGEL_HC_LARGE_INITIAL_TEST_CASE as u32) != 0 {
        v.push(HealthCheck::LargeInitialTestCase);
    }
    handle.inner = handle.inner.clone().suppress_health_check(v);
    HEGEL_OK
}

/// Parameters:
/// `yes`: When `true`, a failure should be reported with a copy-pasteable
///   reproduction line for its counterexample. Defaults to `true`. libhegel
///   itself never acts on this
///   value — the reproduce blob is always attached to the failure and
///   printing it is the caller's decision — but carrying it in the settings
///   lets profiles configure it for every Hegel library.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_print_blob(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    yes: bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, "hegel_settings_set_print_blob") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    handle.inner = handle.inner.clone().print_blob(yes);
    HEGEL_OK
}

/// Set one setting from text, as a command line gives it: what the
/// settings' other setters do, under the names and with the values a
/// `hegel.toml` profile uses. A value is text rather than TOML, so it is
/// read with the spellings below, not by the `hegel.toml` parser. A frontend's
/// command-line interface passes each flag through, so every setting is
/// settable from it without the frontend knowing the vocabulary.
///
/// Parameters:
/// `key`: The setting's `hegel.toml` key: `test_cases`, `seed`,
///   `derandomize`, `database`, `verbosity`, `phases`,
///   `suppress_health_check`, `report_multiple_failures`,
///   `stop_on_first_failure`, `show_statistics`, `print_blob`, `backend`,
///   `nondeterminism_strictness`, `unbounded_choices`; or, though
///   `hegel.toml` has no key for it, `database_key` (what
///   `hegel_settings_set_database_key` sets). The test location is the one
///   setting this does not reach: it has four parts, so set it with
///   `hegel_settings_set_test_location`.
/// `value`: The value, in that key's `hegel.toml` vocabulary (`database`
///   takes a path, `disabled`, or `default` for the default location;
///   `database_key` takes the key itself, and only
///   `hegel_settings_set_database_key` clears it), with these spellings
///   for values that are not strings there:
///   - an integer (`test_cases`, `seed`) as decimal digits, optionally
///     after a `+`, with no `_` separators, `0x` prefix or surrounding
///     whitespace; `seed` also takes `none`, which unsets it;
///   - a boolean as `true`, `1`, `yes`, `false`, `0` or `no`, as the
///     `HEGEL_*` environment variables take it;
///   - a list (`phases`, `suppress_health_check`) as its names separated
///     by commas, whitespace around each name ignored, with the empty
///     string for none; `suppress_health_check`
///     also takes `all`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an unknown key or a
/// value outside its vocabulary, with a message naming the key and what
/// it accepts. On error the settings are unchanged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_set_from_string(
    ctx: *mut HegelContext,
    s: *mut HegelSettings,
    key: hegel_string_t,
    value: hegel_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_settings_set_from_string";
    clear_last_error(ctx);
    let handle = match unsafe { settings_mut(ctx, s, FN) } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    let key = match unsafe { required_utf8_arg(ctx, FN, "key", key) } {
        Ok(k) => k,
        Err(rc) => return rc,
    };
    let value = match unsafe { required_utf8_arg(ctx, FN, "value", value) } {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    match crate::config::parse_setting(&key, &value) {
        Ok(crate::config::ParsedSetting::Profile(delta)) => {
            delta.apply(&mut handle.inner);
            if delta.database.is_some() {
                handle.sync_database_c();
            }
            if delta.observability.is_some() {
                handle.sync_observability_c();
            }
            HEGEL_OK
        }
        Ok(crate::config::ParsedSetting::DatabaseKey(database_key)) => {
            handle.database_key = Some(database_key);
            HEGEL_OK
        }
        Err(message) => {
            set_last_error(ctx, &format!("{FN}: {message}"));
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Parameters:
/// `name`: The profile name to register: ASCII letters, digits, `-` and
///   `_` only. The reserved names `base` and `default` are rejected.
/// `settings`: The settings to snapshot. The caller keeps ownership; the
///   handle's database key is not part of the snapshot.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an invalid or reserved
/// name.
///
/// Registers a complete snapshot of `settings` as the profile `name`,
/// process-wide, replacing any earlier registration of the same name.
/// Registering a shipped name replaces that profile wholesale. A
/// `hegel.toml` section for `name` still merges over the snapshot, and may
/// not set `extends` on it. Registration is not retroactive: settings
/// handles already created keep their values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_register_profile(
    ctx: *mut HegelContext,
    name: hegel_string_t,
    settings: *const HegelSettings,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Ok(name) = (unsafe { name.as_str() }) else {
        set_last_error(
            ctx,
            "hegel_settings_register_profile: name is not valid UTF-8",
        );
        return HEGEL_E_INVALID_ARG;
    };
    let handle = match unsafe { settings_ref(ctx, settings, "hegel_settings_register_profile") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    match crate::profiles::register(name, &handle.inner) {
        Ok(()) => HEGEL_OK,
        Err(e) => {
            set_last_error(ctx, &format!("hegel_settings_register_profile: {e}"));
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Parameters:
/// `version`: The Unicode version the string generators follow, as a
///   version number like `"15.1.0"`: the host language's (Python's
///   `unicodedata.unidata_version`, Go's `unicode.Version`), so that a
///   text generator's category constraints, and the character classes
///   (`\w`, `\d`, `\s`), word boundaries and case-insensitive matching
///   of regex and grammar patterns, follow the host's tables rather than
///   the engine's newest: a character the host does not know yet is in no
///   category, and one it classifies differently is in the category it
///   says. Empty for the engine's own tables, the newest it has (Unicode
///   17.0.0; versions back to 14.0.0 are supported); a newer version uses
///   those too, as the nearest the engine has.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a string that is not
/// UTF-8 or not a version number, or a version the engine has no tables
/// for.
///
/// Sets the version for the whole process. It is read when a generator
/// (`hegel_string_generator_text`, `hegel_string_generator_regex`,
/// `hegel_grammar_new`) is built, so generators built earlier keep the
/// version they were built with; a binding sets it once, at startup.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_set_unicode_version(
    ctx: *mut HegelContext,
    version: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_set_unicode_version";
    let version = match unsafe { required_utf8_arg(ctx, FN, "version", version) } {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    let version = if version.is_empty() {
        UnicodeVersion::LATEST
    } else {
        match UnicodeVersion::parse(&version) {
            Ok(v) => v,
            Err(e) => return translate_construct_error(ctx, e),
        }
    };
    UnicodeVersion::set_host(version);
    HEGEL_OK
}

/// Parameters:
/// `name`: The profile the `default` alias should resolve to, or an empty string to
///   clear an earlier call. The name is not required to exist yet; naming
///   the `default` alias itself is rejected.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an invalid name.
///
/// Sets the default settings profile for the whole process, taking
/// precedence over `HEGEL_DEFAULT_PROFILE`, the `default` entry in
/// `hegel.toml`, and environment detection (see `hegel_settings_new`). Like
/// registration it is not retroactive: settings handles already created
/// keep their values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_set_default_profile(
    ctx: *mut HegelContext,
    name: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let name = if name.is_empty() {
        None
    } else {
        match unsafe { name.as_str() } {
            Ok(name) => Some(name),
            Err(_) => {
                set_last_error(ctx, "hegel_set_default_profile: name is not valid UTF-8");
                return HEGEL_E_INVALID_ARG;
            }
        }
    };
    match crate::profiles::set_default_profile(name) {
        Ok(()) => HEGEL_OK,
        Err(e) => {
            set_last_error(ctx, &format!("hegel_set_default_profile: {e}"));
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Parameters:
/// `out`: Receives the configured number of test cases.
///
/// Returns `HEGEL_OK`.
///
/// The `hegel_settings_get_*` functions read a settings handle back — for
/// example one resolved from a profile by `hegel_settings_new` — so a
/// Hegel library can present the effective configuration. Each takes a
/// `const` handle and one out parameter, and fails with
/// `HEGEL_E_INVALID_HANDLE` / `HEGEL_E_INVALID_ARG` on a null handle or out
/// pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_test_cases(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut u64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_test_cases") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(ctx, "hegel_settings_get_test_cases: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = handle.inner.test_cases };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives the configured verbosity.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_verbosity(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut hegel_verbosity_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_verbosity") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(ctx, "hegel_settings_get_verbosity: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let v = match handle.inner.verbosity {
        Verbosity::Quiet => hegel_verbosity_t::HEGEL_VERBOSITY_QUIET,
        Verbosity::Normal => hegel_verbosity_t::HEGEL_VERBOSITY_NORMAL,
        Verbosity::Verbose => hegel_verbosity_t::HEGEL_VERBOSITY_VERBOSE,
        Verbosity::Debug => hegel_verbosity_t::HEGEL_VERBOSITY_DEBUG,
    };
    unsafe { *out = v };
    HEGEL_OK
}

/// Parameters:
/// `out_seed`: Receives the configured seed when one is set, else 0.
/// `out_has_seed`: Receives whether a seed is set.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_seed(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out_seed: *mut u64,
    out_has_seed: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_seed") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out_seed.is_null() || out_has_seed.is_null() {
        set_last_error(ctx, "hegel_settings_get_seed: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe {
        *out_seed = handle.inner.seed.unwrap_or(0);
        *out_has_seed = handle.inner.seed.is_some();
    }
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives whether derandomization is enabled.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_derandomize(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_derandomize") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(ctx, "hegel_settings_get_derandomize: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = handle.inner.derandomize };
    HEGEL_OK
}

/// Parameters:
/// `out_database`: Receives NULL for the default database, a pointer to an
///   empty string for disabled, or a pointer to the root directory string.
///   The string borrows the handle and stays valid until
///   the next `hegel_settings_set_database` call on it, the next
///   `hegel_settings_set_from_string` call on it that sets `database`, or
///   `hegel_settings_free`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_database(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out_database: *mut *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_database") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out_database.is_null() {
        set_last_error(ctx, "hegel_settings_get_database: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let ptr = match &handle.database_c {
        Some(string) => &string.string as *const hegel_string_t,
        None => ptr::null(),
    };
    unsafe { *out_database = ptr };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives the enabled phases as a bitwise OR of `hegel_phase_t`
///   values.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_phases(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_phases") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(ctx, "hegel_settings_get_phases: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = phases_bits(&handle.inner.phases) };
    HEGEL_OK
}

fn phases_bits(phases: &[Phase]) -> u32 {
    use hegel_phase_t::*;
    phases
        .iter()
        .map(|phase| match phase {
            Phase::Explicit => HEGEL_PHASE_EXPLICIT as u32,
            Phase::Reuse => HEGEL_PHASE_REUSE as u32,
            Phase::Generate => HEGEL_PHASE_GENERATE as u32,
            Phase::Target => HEGEL_PHASE_TARGET as u32,
            Phase::Shrink => HEGEL_PHASE_SHRINK as u32,
        })
        .fold(0, |bits, bit| bits | bit)
}

/// Parameters:
/// `out`: Receives NULL when no files are written, a pointer to an empty
///   string for `./.hegel/observed/`, or a pointer to the directory string.
///   The string borrows the handle and stays valid until the next
///   `hegel_settings_set_observability` call on it, the next
///   `hegel_settings_set_from_string` call on it that sets `observability`,
///   or `hegel_settings_free`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_observability(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_observability") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(
            ctx,
            "hegel_settings_get_observability: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe {
        *out = handle
            .observability_c
            .as_ref()
            .map_or(ptr::null(), |string| {
                &string.string as *const hegel_string_t
            })
    };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives the observed phases as a bitwise OR of `hegel_phase_t`
///   values.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_observability_phases(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_observability_phases") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(
            ctx,
            "hegel_settings_get_observability_phases: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = phases_bits(&handle.inner.observability_phases) };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives the suppressed health checks as a bitwise OR of
///   `hegel_health_check_t` values, as resolved from the profile and any
///   `hegel_settings_set_suppress_health_check` call.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_suppress_health_check(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_suppress_health_check") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(
            ctx,
            "hegel_settings_get_suppress_health_check: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = health_check_bits(&handle.inner.suppress_health_check) };
    HEGEL_OK
}

fn health_check_bits(checks: &[HealthCheck]) -> u32 {
    use hegel_health_check_t::*;
    checks
        .iter()
        .map(|check| match check {
            HealthCheck::FilterTooMuch => HEGEL_HC_FILTER_TOO_MUCH as u32,
            HealthCheck::TooSlow => HEGEL_HC_TOO_SLOW as u32,
            HealthCheck::TestCasesTooLarge => HEGEL_HC_TEST_CASES_TOO_LARGE as u32,
            HealthCheck::LargeInitialTestCase => HEGEL_HC_LARGE_INITIAL_TEST_CASE as u32,
        })
        .fold(0, |bits, bit| bits | bit)
}

/// Parameters:
/// `out`: Receives whether multi-bug reporting is enabled.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_report_multiple_failures(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle =
        match unsafe { settings_ref(ctx, s, "hegel_settings_get_report_multiple_failures") } {
            Ok(h) => h,
            Err(rc) => return rc,
        };
    if out.is_null() {
        set_last_error(
            ctx,
            "hegel_settings_get_report_multiple_failures: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = handle.inner.report_multiple_failures };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives whether generation stops at the first failure found.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_stop_on_first_failure(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_stop_on_first_failure") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(
            ctx,
            "hegel_settings_get_stop_on_first_failure: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = handle.inner.stop_on_first_failure };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives whether the statistics block is enabled.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_show_statistics(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_show_statistics") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(
            ctx,
            "hegel_settings_get_show_statistics: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = handle.inner.show_statistics };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives whether test cases may make any number of choices (see
///   `hegel_settings_set_unbounded_choices`).
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_unbounded_choices(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_unbounded_choices") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(
            ctx,
            "hegel_settings_get_unbounded_choices: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = handle.inner.unbounded_choices };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives whether reproduction lines should be printed. See
///   `hegel_settings_set_print_blob`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_print_blob(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_print_blob") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(ctx, "hegel_settings_get_print_blob: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out = handle.inner.print_blob };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives the configured backend.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_backend(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut hegel_backend_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle = match unsafe { settings_ref(ctx, s, "hegel_settings_get_backend") } {
        Ok(h) => h,
        Err(rc) => return rc,
    };
    if out.is_null() {
        set_last_error(ctx, "hegel_settings_get_backend: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let backend = match handle.inner.backend {
        Backend::Default => hegel_backend_t::HEGEL_BACKEND_DEFAULT,
        Backend::Urandom => hegel_backend_t::HEGEL_BACKEND_URANDOM,
    };
    unsafe { *out = backend };
    HEGEL_OK
}

/// Parameters:
/// `out`: Receives the configured nondeterminism strictness.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_settings_get_nondeterminism_strictness(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    out: *mut hegel_nondeterminism_strictness_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let handle =
        match unsafe { settings_ref(ctx, s, "hegel_settings_get_nondeterminism_strictness") } {
            Ok(h) => h,
            Err(rc) => return rc,
        };
    if out.is_null() {
        set_last_error(
            ctx,
            "hegel_settings_get_nondeterminism_strictness: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    use hegel_nondeterminism_strictness_t as c;
    let strictness = match handle.inner.nondeterminism_strictness {
        NondeterminismStrictness::Quiet => c::HEGEL_NONDETERMINISM_QUIET,
        NondeterminismStrictness::Warn => c::HEGEL_NONDETERMINISM_WARN,
        NondeterminismStrictness::Error => c::HEGEL_NONDETERMINISM_ERROR,
    };
    unsafe { *out = strictness };
    HEGEL_OK
}

/// Parameters:
/// `settings`: The settings for this run. The caller can free the
///   settings after passing them in since libhegel copies the memory.
/// `callback`: Where libhegel's output for this run goes. NULL is no
///   destination: nothing is printed, and the engine produces only what
///   the failure report needs. Pass `hegel_output_stderr` for stderr.
/// `user_data`: Passed through to `callback` verbatim. Ignored when
///   `callback` is NULL.
/// `out_run`: Receives the run handle.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when `ANTITHESIS_OUTPUT_DIR`
/// is a directory that does not exist; read the message with
/// `hegel_context_last_error`.
///
/// This only sets up the run. No test case is generated until the first
/// `hegel_next_test_case` call. libhegel emits from inside its own calls
/// on the run and its test cases — `hegel_next_test_case`, and a verbose
/// run's test-case output from the calls that print, join a state
/// machine's workers, or complete the test case — so the callback is
/// invoked on whichever thread makes them, and must not call back into
/// libhegel on the same run. It must stay valid until `hegel_run_free`
/// returns: freeing a run completes a test case still in flight, which may
/// print.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_start(
    ctx: *mut HegelContext,
    settings: *const HegelSettings,
    callback: hegel_output_callback_t,
    user_data: *mut c_void,
    out_run: *mut *mut HegelRun,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_run.is_null() {
        set_last_error(ctx, "hegel_run_start: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    if let Err(err) = crate::antithesis::check_environment() {
        set_last_error(ctx, &format!("hegel_run_start: {err}"));
        return HEGEL_E_INVALID_ARG;
    }
    let Some(handle) = (unsafe { settings.as_ref() }) else {
        set_last_error(ctx, "hegel_run_start: settings pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    let settings = handle
        .inner
        .clone()
        .output(output_from_callback(callback, user_data));
    let database_key = handle.database_key.clone();
    let test_name = handle
        .test_location
        .as_ref()
        .map(|location| location.function.clone());
    let reporter = handle.reporter(&settings.output);
    let output = RunOutputPolicy::new(&settings);

    let exchange = Arc::new(CaseExchange::new());
    let engine_exchange = Arc::clone(&exchange);
    let engine: EngineFuture = Box::pin(async move {
        let result = run_native_async(&settings, database_key.as_deref(), &engine_exchange).await;
        match (result, test_name) {
            (Err(RunError::Unsatisfiable(message)), Some(name)) if !name.is_empty() => Err(
                RunError::Unsatisfiable(format!("{message} The test was {name:?}.")),
            ),
            (result, _) => result,
        }
    });

    let run = Box::into_raw(Box::new(HegelRun {
        observations: observability::ObservabilityConfig::new(handle),
        engine: Some(engine),
        exchange,
        current_family: None,
        result: None,
        reporter,
        output,
    }));
    unsafe { *out_run = run };
    HEGEL_OK
}

/// Like `hegel_run_start`, but the run replays a reproduce blob instead of
/// exploring. Both blob kinds replay exactly until a replay fails, under a
/// bounded budget: a deterministic blob replays its choices up to 4 times,
/// a nondeterministic blob replays its stored timelines up to the budget
/// database reuse uses. A replay that leaves the recorded choices — a draw
/// whose kind or bounds do not fit the recorded choice, or a draw past the
/// end of the recording — ends there as a miss rather than continuing with
/// fresh draws, and the next replay is still made; a blob none of whose
/// replays reproduced reports no failure, with an output line naming where
/// the test's draws left the recording. The caller drives the run exactly
/// like `hegel_run_start`: a reproducing replay is the run's failure (with
/// its caveat for a nondeterministic blob, and no reproduce blob — the
/// caller already holds it), and a run with no failures means the blob did
/// not reproduce.
///
/// Parameters: as `hegel_run_start`, plus
/// `blob`: A base64 blob from `hegel_failure_reproduction_blob`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a blob that is not
/// valid (corrupt, non-UTF-8, or from an incompatible Hegel version) or when
/// `ANTITHESIS_OUTPUT_DIR` names a directory that does not exist.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_start_blob(
    ctx: *mut HegelContext,
    settings: *const HegelSettings,
    blob: hegel_string_t,
    callback: hegel_output_callback_t,
    user_data: *mut c_void,
    out_run: *mut *mut HegelRun,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_run.is_null() {
        set_last_error(ctx, "hegel_run_start_blob: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let Some(handle) = (unsafe { settings.as_ref() }) else {
        set_last_error(ctx, "hegel_run_start_blob: settings pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    let Ok(blob) = (unsafe { blob.as_str() }) else {
        set_last_error(ctx, "hegel_run_start_blob: blob is not valid UTF-8");
        return HEGEL_E_INVALID_ARG;
    };
    if let Err(err) = crate::antithesis::check_environment() {
        set_last_error(ctx, &format!("hegel_run_start_blob: {err}"));
        return HEGEL_E_INVALID_ARG;
    }
    let Some(blob) = crate::native::blob::decode_blob(blob) else {
        set_last_error(
            ctx,
            "hegel_run_start_blob: the supplied failure blob could not be decoded. It may be \
             corrupt or from an incompatible Hegel version.",
        );
        return HEGEL_E_INVALID_ARG;
    };
    let settings = handle
        .inner
        .clone()
        .output(output_from_callback(callback, user_data));
    let reporter = handle.reporter(&settings.output);
    let output = RunOutputPolicy::new(&settings);

    let exchange = Arc::new(CaseExchange::new());
    let engine_exchange = Arc::clone(&exchange);
    let engine: EngineFuture = Box::pin(async move {
        crate::native::test_runner::reproduce_blob(&settings, blob, &engine_exchange).await
    });

    let run = Box::into_raw(Box::new(HegelRun {
        observations: observability::ObservabilityConfig::new(handle),
        engine: Some(engine),
        exchange,
        current_family: None,
        result: None,
        reporter,
        output,
    }));
    unsafe { *out_run = run };
    HEGEL_OK
}

/// Receives a borrowed observation and the identity of its delivery thread.
#[allow(non_camel_case_types)]
pub type hegel_observability_callback_t =
    Option<unsafe extern "C" fn(user_data: *mut c_void, record: hegel_string_t, thread_id: u64)>;

/// Releases the data of one registration after its last delivery finishes.
#[allow(non_camel_case_types)]
pub type hegel_observability_release_t = Option<unsafe extern "C" fn(user_data: *mut c_void)>;

/// Register a listener for observations on this thread, or on every thread
/// when `all_threads` is true. Multiple registrations receive independent
/// deliveries, in registration order within each scope. Thread-local listeners
/// run first. The callback and release function must support concurrent use
/// on their delivery threads. Without a release function, the caller keeps
/// user_data valid through removal and any in-flight deliveries.
/// Callbacks must not re-enter or free the run or case delivering the record.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_add_observability_callback(
    ctx: *mut HegelContext,
    callback: hegel_observability_callback_t,
    user_data: *mut c_void,
    all_threads: bool,
    release: hegel_observability_release_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(listener) = callback else {
        set_last_error(ctx, "hegel_add_observability_callback: callback is null");
        return HEGEL_E_INVALID_ARG;
    };
    observability::add(listener, user_data, release, all_threads);
    HEGEL_OK
}

/// Remove the first matching callback and data pair in each of the current
/// thread and all-thread scopes. Removing an absent listener has no effect.
/// A delivery already in progress may finish after removal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_remove_observability_callback(
    ctx: *mut HegelContext,
    callback: hegel_observability_callback_t,
    user_data: *mut c_void,
) -> hegel_result_t {
    clear_last_error(ctx);
    if let Some(listener) = callback {
        observability::remove(listener, user_data);
    }
    HEGEL_OK
}

/// Register a run-scoped JSON observation callback before requesting the first
/// case. Pass NULL to clear it. Records are delivered during
/// `hegel_next_test_case`, or when freeing a run after completing a case,
/// on the calling thread. Each record is UTF-8 JSON
/// borrowed for the duration of the callback. Keep user_data valid until
/// the run is freed or the callback is replaced. Do not re-enter the run.
/// Listeners and file output receive the same record format. Group records
/// by `property` and `run_start`. The latter is measured in seconds since
/// the Unix epoch on native builds and by the host monotonic clock in browsers.
/// Each `test_case` record includes a status (`passed`, `failed`, or
/// `gave_up`), timing in seconds, phase, printed values, notes, events,
/// and target scores. Failures can include diagnostics and a
/// `metadata.reproduction_blob` accepted by `hegel_run_start_blob`.
/// `metadata.phase` is the phase the case ran in. The engine records cases
/// from the run's `observability_phases` (see
/// `hegel_settings_set_observability_phases`). Each reproduced final failure
/// also gets a record with `how_generated` set to `minimal failing test case`
/// and a null phase. These records do not count toward search statistics.
/// Other replays and blob reproductions are excluded.
/// A shrink case has one timing entry, `shrink`, the time
/// from handoff to completion. The phase durations in the run statistics
/// include engine work between cases, and cover every phase, recorded or not.
/// After the last case, an `info` record summarizes phase durations and
/// outcomes, generation event frequencies,
/// successful shrinks, best target scores, and the reason the run stopped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_set_observability_callback(
    ctx: *mut HegelContext,
    run: *mut HegelRun,
    callback: hegel_output_callback_t,
    user_data: *mut c_void,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(run) = (unsafe { run.as_mut() }) else {
        set_last_error(
            ctx,
            "hegel_run_set_observability_callback: run pointer is null",
        );
        return HEGEL_E_INVALID_HANDLE;
    };
    if run.current_family.is_some() || run.result.is_some() {
        set_last_error(
            ctx,
            "register the observation callback before requesting a test case",
        );
        return HEGEL_E_INVALID_ARG;
    }
    run.observations.callback = output_from_callback(callback, user_data);
    HEGEL_OK
}

/// Parameters:
/// `out_test_case`: Receives a handle for the next test case, or NULL
///   once the run is finished.
///
/// Returns `HEGEL_OK`, including at normal completion, where
/// `*out_test_case` is NULL and you should call `hegel_run_result`.
/// `HEGEL_E_NOT_COMPLETE` if the previous test case was not marked
/// complete.
///
/// The handle is owned by the caller and must be released with
/// `hegel_test_case_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_next_test_case(
    ctx: *mut HegelContext,
    run: *mut HegelRun,
    out_test_case: *mut *mut HegelTestCase,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(run) = (unsafe { run.as_mut() }) else {
        set_last_error(ctx, "hegel_next_test_case: run pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_test_case.is_null() {
        set_last_error(ctx, "hegel_next_test_case: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_test_case = ptr::null_mut() };

    if let Some(family) = run.current_family.take() {
        if !family.finished.load(Ordering::Acquire) {
            set_last_error(
                ctx,
                "hegel_next_test_case: previous test case was not marked complete \
                 (call hegel_mark_complete before requesting the next case)",
            );
            run.current_family = Some(family);
            return HEGEL_E_NOT_COMPLETE;
        }
        // The previous case is complete; dropping the run's reference here
        // releases the data source unless the caller still holds a handle to
        // it (in which case it lives until the caller frees that handle).
        let record = family
            .output
            .observation
            .as_ref()
            .and_then(|case| case.lock().record.take());
        drop(family);
        return unsafe { advance(run, out_test_case, record) };
    }
    unsafe { advance(run, out_test_case, None) }
}

/// Resume the engine to the next test case, storing it in `out_test_case`, or
/// finish the run. `previous` is the record of the case the engine judges on
/// the way, delivered once it has.
unsafe fn advance(
    run: &mut HegelRun,
    out_test_case: *mut *mut HegelTestCase,
    previous: Option<serde_json::Value>,
) -> hegel_result_t {
    let Some(engine) = run.engine.as_mut() else {
        return HEGEL_OK;
    };

    let enabled = run.observations.enabled();
    run.exchange
        .shrinking
        .set_enabled(enabled && run.observations.observes_shrinking());
    if enabled {
        run.exchange.enable_statistics();
    }
    let polled = poll_engine(engine);
    if let Some(record) = previous {
        let verdict = run.exchange.shrinking.take_verdict();
        run.observations.deliver_case(record, verdict);
    }
    match polled {
        Poll::Pending => match run.exchange.take() {
            Ok(ds) => {
                let mut output = run.output.case(ds.should_capture());
                if run.observations.enabled() {
                    if let Some(case) = observability::TestCaseObservation::new(
                        run.exchange.observed_phase(),
                        &run.observations,
                        &run.exchange,
                    ) {
                        output.wants_detail = true;
                        output.observation = Some(Box::new(Mutex::new(case)));
                    }
                }
                let family = new_family(ds, None, output);
                let case = handle_from_family(Arc::clone(&family));
                run.current_family = Some(family);
                unsafe { *out_test_case = case };
                HEGEL_OK
            }
            Err(e) => {
                run.finish(HegelRunResult::from_error(&RunError::from(e)));
                HEGEL_OK
            }
        },
        Poll::Ready(r) => {
            run.finish(match r {
                Ok(r) => HegelRunResult::from(r),
                Err(run_error) => HegelRunResult::from_error(&run_error),
            });
            HEGEL_OK
        }
    }
}

/// Resume the engine until it offers the next test case (`Pending`) or the
/// run finishes (`Ready`). The engine only suspends at its case exchange and
/// is only resumed here, so a no-op waker suffices — no executor is involved.
fn poll_engine(engine: &mut EngineFuture) -> Poll<Result<TestRunResult, RunError>> {
    engine
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
}

/// Parameters:
/// `out_result`: Receives a caller-owned copy of the finished run's
///   result.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_NOT_COMPLETE` if the run hasn't finished
/// yet.
///
/// Each call produces a copy, freed separately. It stays valid after
/// `hegel_run_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_result(
    ctx: *mut HegelContext,
    run: *mut HegelRun,
    out_result: *mut *mut HegelRunResult,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(run) = (unsafe { run.as_ref() }) else {
        set_last_error(ctx, "hegel_run_result: run pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_result.is_null() {
        set_last_error(ctx, "hegel_run_result: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_result = ptr::null_mut() };
    match &run.result {
        Some(r) => {
            unsafe { *out_result = into_raw_send_sync(r.clone()) };
            HEGEL_OK
        }
        None => {
            set_last_error(ctx, "hegel_run_result: run has not finished yet");
            HEGEL_E_NOT_COMPLETE
        }
    }
}

/// Parameters:
/// `r`: The run result to free and the strings read off it. Safe to call
///   with NULL.
///
/// Returns `HEGEL_OK`.
///
/// Must be called exactly once per run result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_result_free(
    ctx: *mut HegelContext,
    r: *mut HegelRunResult,
) -> hegel_result_t {
    clear_last_error(ctx);
    if r.is_null() {
        return HEGEL_OK;
    }
    // SAFETY: `r` is a non-null snapshot from `hegel_run_result` that the
    // caller is freeing exactly once.
    drop(unsafe { Box::from_raw(r) });
    HEGEL_OK
}

/// Parameters:
/// `run`: The run to free. Safe to call with NULL.
///
/// Returns `HEGEL_OK`.
///
/// If the caller exited its loop early, any in-flight test case is marked
/// complete and the rest of the exploration is dropped.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_free(
    ctx: *mut HegelContext,
    run: *mut HegelRun,
) -> hegel_result_t {
    clear_last_error(ctx);
    if run.is_null() {
        return HEGEL_OK;
    }
    let mut run = unsafe { Box::from_raw(run) };

    if let Some(family) = run.current_family.as_ref() {
        // If the caller bailed out of its loop with this case still in flight,
        // claim completion for the family so any handles the caller still
        // holds observe a concluded case. Dropping the run's reference (as
        // part of dropping the run below) releases the data source unless the
        // caller still holds a handle to it, in which case it lives until the
        // caller frees that handle.
        if family.finished.load(Ordering::Acquire) {
            if let Some(case) = &family.output.observation {
                let record = case.lock().record.take();
                if let Some(record) = record {
                    run.observations.deliver_case(record, None);
                }
            }
        } else {
            family.complete(&TestCaseResult::Valid);
        }
    }

    // Dropping the run drops the suspended engine future, cancelling the rest
    // of the exploration at its suspension point.
    drop(run);
    HEGEL_OK
}

/// A library uses a reproduce blob to replay a counterexample: it reruns
/// the minimal failing test case so it can display the drawn values and
/// re-raise the test's own failure.
///
/// There is no run handle and no run loop involved. The caller drives the
/// returned test case with the usual per-test-case primitives, concludes it
/// with `hegel_mark_complete`, and decides for itself whether the blob
/// reproduced the failure (the property failed again) or is stale/flaky (it
/// passed). A nondeterministic blob replays here as a single attempt,
/// continued with fresh draws from the blob's stored seed where the test's
/// draws leave its stored timelines — its stored timelines may need
/// several tries to fail, so prefer `hegel_run_start_blob`, which replays
/// until a replay fails and, unlike this attempt, replays exactly.
///
/// Parameters:
/// `blob`: A base64 blob from `hegel_failure_reproduction_blob`.
/// `callback` / `user_data`: Where this replay's output goes — what the
///   test case prints, and its diagnostic — with the same contract as
///   `hegel_run_start`. It must stay valid until the test case completes.
/// `out_test_case`: Receives a caller-owned test-case handle. Released
///   like any other with `hegel_test_case_free`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a blob that is not
/// valid (corrupt, non-UTF-8, or from an incompatible Hegel version).
///
/// A blob whose choices no longer match the caller's generators returns
/// `HEGEL_E_STOP_TEST` from the draw that overruns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_from_blob(
    ctx: *mut HegelContext,
    s: *const HegelSettings,
    blob: hegel_string_t,
    callback: hegel_output_callback_t,
    user_data: *mut c_void,
    out_test_case: *mut *mut HegelTestCase,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(handle) = (unsafe { s.as_ref() }) else {
        set_last_error(ctx, "hegel_test_case_from_blob: settings pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_test_case.is_null() {
        set_last_error(ctx, "hegel_test_case_from_blob: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_test_case = ptr::null_mut() };
    let Ok(blob) = (unsafe { blob.as_str() }) else {
        set_last_error(ctx, "hegel_test_case_from_blob: blob is not valid UTF-8");
        return HEGEL_E_INVALID_ARG;
    };
    let settings = handle
        .inner
        .clone()
        .output(output_from_callback(callback, user_data));
    let Some(ds) = data_source_for_blob(&settings, blob) else {
        set_last_error(
            ctx,
            "hegel_test_case_from_blob: the supplied failure blob could not be decoded. \
             It may be corrupt or from an incompatible Hegel version.",
        );
        return HEGEL_E_INVALID_ARG;
    };
    let output = CaseOutput::replay(&settings);
    let tc = handle_from_family(new_family(ds, handle.reporter(&settings.output), output));
    unsafe { *out_test_case = tc };
    HEGEL_OK
}

/// Parameters:
/// `tc`: Any test-case handle. Safe to call with NULL.
///
/// Returns `HEGEL_OK`.
///
/// Each handle holds one reference to the shared test case. The underlying
/// data source is released once the last reference is gone. Each handle
/// must be freed exactly once. A run-owned test case still needs
/// `hegel_mark_complete` from one of its handles before the run can
/// advance, so make every test case complete before freeing your last
/// handle to it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_free(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
) -> hegel_result_t {
    clear_last_error(ctx);
    if tc.is_null() {
        return HEGEL_OK;
    }
    // SAFETY: `tc` is a non-null handle from a `hegel_*` constructor that the
    // caller is freeing exactly once; reconstituting the `Box` drops this
    // handle and its reference to the family.
    drop(unsafe { Box::from_raw(tc) });
    HEGEL_OK
}

/// Writes into `*out_wants_output` whether the engine will use what this
/// test case prints: a verbose run streams it, a test case stamped for
/// capture keeps it for the failure report (`hegel_failure_output`), and a
/// `hegel_test_case_from_blob` replay streams it to its callback. When it
/// is false, printing draws and notes is wasted work, and so is rendering
/// a failure's diagnostic. Read it once at case start.
///
/// Every observed case requests output. Otherwise a quiet run
/// prints and keeps nothing, but a test case it stamps still
/// reports true: it is the execution the failure report represents.
///
/// The engine guarantees that each failure it reports is the last test case
/// of that origin it runs, and that this test case reports true. So a
/// frontend raising a failure's own exception keeps, per origin, the one
/// from the latest failing test case that reported true, and it is the one
/// the report describes.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL
/// `out_wants_output`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_wants_output(
    ctx: *mut HegelContext,
    tc: *const HegelTestCase,
    out_wants_output: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_test_case_wants_output", tc) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    if out_wants_output.is_null() {
        set_last_error(ctx, "hegel_test_case_wants_output: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_wants_output = tc.family.output.wants_output() };
    HEGEL_OK
}

/// Writes into `*out_wants_detail` whether the engine will use the full
/// diagnostic of this test case if it fails: at debug verbosity it is
/// printed after the test case's output, and for a test case stamped for
/// capture it is kept for the failure report (`hegel_failure_diagnostic`).
/// It is true for every test case of a debug run, and in a normal or
/// verbose run for the test cases stamped for capture. The engine also
/// requests the diagnostic for each observed case. When it is true, a failing test case must pass a `detail` to
/// `hegel_mark_complete`; when it is false, rendering one (a stack trace, a
/// backtrace) is wasted work. True implies `hegel_test_case_wants_output`.
/// Read it once at case start.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL
/// `out_wants_detail`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_wants_detail(
    ctx: *mut HegelContext,
    tc: *const HegelTestCase,
    out_wants_detail: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_test_case_wants_detail", tc) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    if out_wants_detail.is_null() {
        set_last_error(ctx, "hegel_test_case_wants_detail: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_wants_detail = tc.family.output.wants_detail };
    HEGEL_OK
}

/// Writes into `*out_wants_observation` whether the engine will record this
/// test case for observability, so the frontend should collect its
/// arguments for `hegel_test_case_set_observation_data`. Frontends may
/// also supply `generate:<name>` timings through
/// `hegel_test_case_set_observation_metadata`. The result depends on the
/// run's `observability` and `observability_phases` settings and on the
/// registered observability callbacks. True implies
/// `hegel_test_case_wants_output`. Read it once at case start.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL
/// `out_wants_observation`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_wants_observation(
    ctx: *mut HegelContext,
    tc: *const HegelTestCase,
    out_wants_observation: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_test_case_wants_observation", tc) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    if out_wants_observation.is_null() {
        set_last_error(
            ctx,
            "hegel_test_case_wants_observation: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_wants_observation = tc.family.output.observation.is_some() };
    HEGEL_OK
}

/// Parameters:
/// `out_test_case`: Receives a new handle onto an independent stream of
///   the same test case.
///
/// Returns `HEGEL_OK`, `HEGEL_E_CONCURRENT_USE` if another thread is
/// mid-operation on the source handle, `HEGEL_E_ALREADY_COMPLETE` once the
/// test case has completed.
///
/// The clone shares the test case's outcome and budgets but generates from
/// its own choice sequence, so a clone and its source can be driven
/// concurrently from different threads while staying deterministic under
/// replay. Collections, pools, and state machines remain shared across all
/// handles to the test case, but do not use shared objects from two streams
/// since it makes tests flaky (and a *collection* used from two threads at
/// once reports `HEGEL_E_CONCURRENT_USE`; see `hegel_collection_t`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_clone(
    ctx: *mut HegelContext,
    tc: *const HegelTestCase,
    out_test_case: *mut *mut HegelTestCase,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (src, _guard) = match unsafe { tc_guard(ctx, "hegel_test_case_clone", tc) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    if out_test_case.is_null() {
        set_last_error(ctx, "hegel_test_case_clone: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_test_case = ptr::null_mut() };
    let stream = match src.stream.clone_stream() {
        Ok(stream) => stream,
        Err(e) => return translate_ds_error(ctx, e),
    };
    let mut printer = src.family.printer.lock();
    let print_target = match printer.deferred(src.print_target) {
        Ok(slot) => PrinterTarget::Slot(slot),
        // The source's region is already dead (the document was read while
        // this branch of the family straggled): share the dead region, so
        // the clone's prints are no-ops like its parent's.
        Err(_) => share_target(&mut printer, src.print_target),
    };
    drop(printer);
    let clone = handle_from_stream(
        Arc::clone(&src.family),
        Arc::from(stream),
        print_target,
        src.worker.load(Ordering::Acquire),
    );
    unsafe { *out_test_case = clone };
    HEGEL_OK
}

/// Parameters:
/// `indent`: How many columns further than `tc`'s own lines every line of
///   the block is indented.
/// `out_test_case`: Receives a new handle onto the *same* choice stream as
///   `tc`.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `tc`, and
/// `HEGEL_E_INVALID_ARG` for a NULL `out_test_case`.
///
/// A block handle is how a client prints an indented section under a
/// heading — the body of a stateful rule under its `Step 3: add {` line, the
/// body of a repeated section — without touching every line itself. Its
/// print region (see `hegel_test_case_printer`) is a block nested in `tc`'s
/// region at the current position: everything printed or noted through the
/// handle, and through the clones and blocks derived from it, lands there,
/// each line indented `indent` columns further than `tc`'s lines (blocks
/// nest, and their indentation adds up). The indentation is applied to a
/// line when it gets its first content, so it covers the continuation lines
/// of a value broken across lines too, and it ends exactly with the block:
/// a line `tc` writes after the block's last one is back at `tc`'s
/// indentation. It is independent of the break-point indentation
/// `hegel_printer_begin_group` / `hegel_printer_shift_indent` manage.
///
/// Unlike a clone, a block handle draws from `tc`'s own choice sequence:
/// drawing through it and through `tc` are the same thing, so the two must
/// not be driven concurrently (give a thread a clone instead). It shares
/// everything else with `tc` — outcome, budgets, worker attribution as of
/// its creation — and is released with `hegel_test_case_free` like any
/// other handle. If `tc`'s region is dead (the document was read), the
/// block shares the dead region and its prints are no-ops.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_block(
    ctx: *mut HegelContext,
    tc: *const HegelTestCase,
    indent: u64,
    out_test_case: *mut *mut HegelTestCase,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(src) = (unsafe { tc.as_ref() }) else {
        set_last_error(ctx, "hegel_test_case_block: test case pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_test_case.is_null() {
        set_last_error(ctx, "hegel_test_case_block: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let mut printer = src.family.printer.lock();
    let print_target = match printer.block(src.print_target, size_arg(indent)) {
        Ok(slot) => PrinterTarget::Slot(slot),
        Err(_) => share_target(&mut printer, src.print_target),
    };
    drop(printer);
    let block = handle_from_stream(
        Arc::clone(&src.family),
        Arc::clone(&src.stream),
        print_target,
        src.worker.load(Ordering::Acquire),
    );
    unsafe { *out_test_case = block };
    HEGEL_OK
}

/// Attribute this handle's output to concurrent worker `worker_index`:
/// every line recorded from now on through the handle — `hegel_note` lines,
/// and lines started through a printer fetched from it with
/// `hegel_test_case_printer`, before or after this call — is prefixed with
/// `[worker N +X.XXXms] `, where `X.XXX` is the time since the test case
/// started at which the line was recorded. Blocks and clones derived from
/// the handle after this call inherit the attribution (a worker's rule
/// bodies and their clones print as that worker's), and may be attributed
/// afresh on their own. Lines a group breaks across are stamped on their
/// first line only.
///
/// This is the attribution a concurrent stateful runner gives the clone it
/// hands each worker thread (see `hegel_state_machine_next_rule`), so the
/// report can be read across workers: regions order a worker's lines
/// together, and the offsets say how they interleaved in time.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `tc`, and
/// `HEGEL_E_INVALID_ARG` for a negative `worker_index`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_set_worker(
    ctx: *mut HegelContext,
    tc: *const HegelTestCase,
    worker_index: i64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(tc) = (unsafe { tc.as_ref() }) else {
        set_last_error(ctx, "hegel_test_case_set_worker: test case pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if worker_index < 0 {
        set_last_error(
            ctx,
            &format!(
                "hegel_test_case_set_worker: worker_index must be non-negative, got {worker_index}"
            ),
        );
        return HEGEL_E_INVALID_ARG;
    }
    tc.worker.store(worker_index, Ordering::Release);
    HEGEL_OK
}

/// Count one more handle writing through `target`, for a handle that
/// shares the region of an existing one.
fn share_target(printer: &mut Printer, target: PrinterTarget) -> PrinterTarget {
    if let PrinterTarget::Slot(slot) = target {
        printer.retain(slot);
    }
    target
}

/// Allocate a fresh family from a data source, reporting its completion to
/// Antithesis through `reporter` when given (see [`FamilyShared::reporter`]).
fn new_family(
    ds: Box<dyn DataSource + Send + Sync>,
    reporter: Option<Reporter>,
    output: CaseOutput,
) -> Arc<FamilyShared> {
    Arc::new(FamilyShared {
        ds: Arc::from(ds),
        completed: AtomicBool::new(false),
        finished: AtomicBool::new(false),
        printer: Arc::new(Mutex::new(Printer::new(size_arg(
            DEFAULT_PRINTER_MAX_WIDTH,
        )))),
        printer_width_configured: AtomicBool::new(false),
        started: crate::sys::Instant::now(),
        reporter,
        output,
    })
}

/// Allocate the root handle for `family` — drawing from the family's root
/// stream, printing into the document body — and return its raw pointer.
fn handle_from_family(family: Arc<FamilyShared>) -> *mut HegelTestCase {
    let stream = Arc::clone(&family.ds);
    handle_from_stream(family, stream, PrinterTarget::Main, NO_WORKER)
}

/// Allocate a handle holding one reference to `family` that draws from
/// `stream`, prints into `print_target` and starts out attributed to
/// `worker`, and return its raw pointer. Each handle has its own `local`
/// buffer so concurrent handles do not stomp each other's borrowed values.
fn handle_from_stream(
    family: Arc<FamilyShared>,
    stream: Arc<dyn DataSource + Send + Sync>,
    print_target: PrinterTarget,
    worker: i64,
) -> *mut HegelTestCase {
    into_raw_send_sync(HegelTestCase {
        family,
        stream,
        print_target,
        worker: Arc::new(AtomicI64::new(worker)),
        local: Mutex::new(LocalState { completed: false }),
    })
}

/// Resolve a test-case handle for a per-test-case primitive, returning the
/// handle and its locked per-instance state.
///
/// Takes a *shared* reference (never `&mut`: two threads racing the same
/// handle pointer would make `&mut` instant UB, whereas `&HegelTestCase` is
/// sound because the type is `Sync`). Errors, in order, each recording a
/// `"<fn_name>: ..."` diagnostic on `ctx`:
/// - `HEGEL_E_INVALID_HANDLE` for a null pointer,
/// - `HEGEL_E_ALREADY_COMPLETE` if the family is already complete (checked
///   before the lock so completion wins over contention),
/// - `HEGEL_E_CONCURRENT_USE` if this handle is already locked by another
///   thread (each handle may be driven by at most one thread at a time).
unsafe fn tc_guard<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    tc: *const HegelTestCase,
) -> Result<(&'a HegelTestCase, MutexGuard<'a, LocalState>), hegel_result_t> {
    let Some(tc) = (unsafe { tc.as_ref() }) else {
        set_last_error(ctx, &format!("{fn_name}: test case pointer is null"));
        return Err(HEGEL_E_INVALID_HANDLE);
    };
    if tc.family.completed.load(Ordering::Acquire) {
        set_last_error(ctx, &format!("{fn_name}: test case is already complete"));
        return Err(HEGEL_E_ALREADY_COMPLETE);
    }
    let Some(guard) = tc.local.try_lock() else {
        set_last_error(
            ctx,
            &format!("{fn_name}: test case handle is in use on another thread"),
        );
        return Err(HEGEL_E_CONCURRENT_USE);
    };
    Ok((tc, guard))
}

/// Like [`tc_guard`] but for `hegel_mark_complete`: no family-completion
/// check (completing must work on a family the engine already completed, so
/// `hegel_mark_complete` does its own per-handle and `compare_exchange`
/// checks), and a *blocking* lock instead of `try_lock`. Completing always
/// succeeds for valid arguments, so an in-flight operation on the same handle
/// is waited for rather than reported as `HEGEL_E_CONCURRENT_USE`. Returns `HEGEL_E_INVALID_HANDLE` for a null
/// pointer.
unsafe fn tc_lock<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    tc: *const HegelTestCase,
) -> Result<(&'a HegelTestCase, MutexGuard<'a, LocalState>), hegel_result_t> {
    let Some(tc) = (unsafe { tc.as_ref() }) else {
        set_last_error(ctx, &format!("{fn_name}: test case pointer is null"));
        return Err(HEGEL_E_INVALID_HANDLE);
    };
    Ok((tc, tc.local.lock()))
}

fn translate_ds_error(ctx: *mut HegelContext, e: DataSourceError) -> hegel_result_t {
    match e {
        DataSourceError::StopTest => HEGEL_E_STOP_TEST,
        DataSourceError::Assume => HEGEL_E_ASSUME,
        DataSourceError::InvalidArgument(msg) => {
            set_last_error(ctx, &msg);
            HEGEL_E_INVALID_ARG
        }
        DataSourceError::Internal(e) => {
            set_last_error(ctx, &e.to_string());
            HEGEL_E_INTERNAL
        }
    }
}

/// Reconstruct and drop an engine-allocated buffer handed out by a
/// `hegel_generate_*` draw. `data` must come from `Box::into_raw` on a boxed
/// `[u8]` of length `len` and must not be freed again.
unsafe fn free_engine_buffer(data: *mut u8, len: usize) {
    drop(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(data, len)) });
}

/// Shared prologue/epilogue for the typed `hegel_generate_*` draws: clear
/// the error channel, check the test-case handle, require a non-null out
/// pointer (reporting "<fn_name>: out parameter is null"), run `draw`
/// against the handle, pass the drawn value to `write`, and translate draw
/// errors onto `ctx`. `write` performs the caller's raw out-pointer store,
/// so it runs only when the out pointer is non-null and the draw succeeded.
unsafe fn typed_draw<T>(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    fn_name: &str,
    out_is_null: bool,
    draw: impl FnOnce(&HegelTestCase) -> Result<T, DataSourceError>,
    write: impl FnOnce(T),
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, fn_name, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    if out_is_null {
        set_last_error(ctx, &format!("{fn_name}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    match draw(tc) {
        Ok(v) => {
            write(v);
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// How many times a filtered generator draws a value and tests it before
/// rejecting the test case: draw inside a span, close the span discarded
/// when the predicate fails, and after this many failures in a row reject
/// the test case as a failed assumption does. Every frontend's `filter`
/// uses this number, so a filter rejects equally often in every language.
pub const HEGEL_FILTER_ATTEMPTS: u32 = 3;

/// How many attempts one recursive value (`hegel_new_recursion`) gets
/// before libhegel gives up on it: an attempt that outgrows its leaf
/// budget is discarded and retried steering toward a smaller value, and
/// once this many attempts in a row have failed to fit the test case is
/// rejected as a failed assumption is. The limit lives in the engine, so
/// a recursive generator gives up equally often in every language.
pub const HEGEL_RECURSION_ATTEMPTS: u64 = 9;

/// A span groups a set of draws so the shrinker can treat them as a unit.
/// Libraries should wrap each compound generator in a span.
///
/// Parameters:
/// `label`: Identifies the generator that opened the span. Labels have no
///   meaning beyond identity: libhegel treats two spans with the same label
///   as coming from the same generator, and so as candidates for swapping,
///   duplicating and reordering with each other, and does nothing else with
///   them. Any value is valid as long as the same generator always uses the
///   same label; derive labels with `hegel_label_from_name` and
///   `hegel_label_combine` (or the same hashes computed ahead of time)
///   rather than numbering them by hand, so that generators with the same
///   shape but different components — a list of integers and a list of
///   strings, say — get different labels. libhegel opens spans around its
///   own draws with labels derived from names of the form `hegel.<kind>`.
///
/// Returns `HEGEL_OK`.
///
/// Pair with exactly one `hegel_stop_span` call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_start_span(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    label: u64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_start_span", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    match tc.stream.start_span(label) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Parameters:
/// `discard`: Pass `true` to mark the span rejected (e.g. a `filter`
///   predicate didn't hold, and the caller is about to draw again), so
///   the shrinker knows its draws did not contribute to the value and can
///   delete them.
///
/// Returns `HEGEL_OK`.
///
/// Closes the most recently opened span.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_stop_span(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    discard: bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_stop_span", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    match tc.stream.stop_span(discard) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// The span label for a generator identified by a name: the 64-bit FNV-1a
/// hash of the name's bytes. Use it for the label of a generator with no
/// component generators (`hegel_label_from_name("mylib.integers")`), and
/// for the first argument of `hegel_label_combine` for one that has
/// components. A name only has to be stable and unique to its generator; a
/// prefix naming the library keeps it clear of libhegel's own `hegel.<kind>`
/// names and of other libraries'.
///
/// Parameters:
/// `name`: A string. Hashed as bytes, so any encoding
///   works as long as the generator always uses the same one.
/// `out_label`: Receives the label.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` on a malformed `name` or
/// NULL `out_label`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_label_from_name(
    ctx: *mut HegelContext,
    name: hegel_string_t,
    out_label: *mut u64,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_label.is_null() {
        set_last_error(ctx, "hegel_label_from_name: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let bytes = match unsafe { name.as_bytes() } {
        Ok(bytes) => bytes,
        Err(_) => {
            set_last_error(ctx, "hegel_label_from_name: invalid string");
            return HEGEL_E_INVALID_ARG;
        }
    };
    unsafe { *out_label = crate::native::labels::label_from_bytes(bytes) };
    HEGEL_OK
}

/// The span label for a generator built from other generators: a hash of
/// the given labels, in order. Pass the generator's own label (from
/// `hegel_label_from_name`) first and its components' labels after it, so
/// that `lists(integers())` and `lists(text())` get different labels while
/// every `lists(integers())` gets the same one. Combining is
/// order-sensitive, and combining a single label does not return it
/// unchanged.
///
/// Parameters:
/// `labels`: `len` labels. May be NULL when `len` is 0.
/// `out_label`: Receives the combined label.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` on a NULL `labels` with a
/// non-zero `len` or a NULL `out_label`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_label_combine(
    ctx: *mut HegelContext,
    labels: *const u64,
    len: usize,
    out_label: *mut u64,
) -> hegel_result_t {
    clear_last_error(ctx);
    if labels.is_null() && len > 0 {
        set_last_error(ctx, "hegel_label_combine: labels is null");
        return HEGEL_E_INVALID_ARG;
    }
    if out_label.is_null() {
        set_last_error(ctx, "hegel_label_combine: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let labels = if len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(labels, len) }
    };
    unsafe { *out_label = crate::native::labels::combine_labels(labels) };
    HEGEL_OK
}

/// Opaque handle to an engine-managed variable-length collection.
///
/// Created by `hegel_new_collection` on a test case; driven by
/// `hegel_collection_more` / `hegel_collection_reject` through any handle of
/// the *same* test-case family (the root or any clone) — the continue/stop
/// decisions are drawn from whichever handle makes the call. A collection
/// must not be used from two threads at once: the operations take an
/// internal non-blocking lock and return `HEGEL_E_CONCURRENT_USE` on
/// contention.
///
/// The handle is independent of the test case and run it was created under:
/// free it with `hegel_collection_free` exactly once, at any point — before
/// or after the test case or run is freed, in any order relative to other
/// frees.
pub struct HegelCollection {
    state: Mutex<crate::native::core::ManyState>,
}

/// Resolve a collection handle, recording a diagnostic and returning
/// `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn collection_ref<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    collection: *const HegelCollection,
) -> Result<&'a HegelCollection, hegel_result_t> {
    match unsafe { collection.as_ref() } {
        Some(c) => Ok(c),
        None => {
            set_last_error(ctx, &format!("{fn_name}: collection handle is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Lock a collection's sizing state for one operation. A collection may be
/// driven by at most one thread at a time, so contention is reported as
/// `HEGEL_E_CONCURRENT_USE` rather than waited out.
fn collection_lock<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    collection: &'a HegelCollection,
) -> Result<MutexGuard<'a, crate::native::core::ManyState>, hegel_result_t> {
    match collection.state.try_lock() {
        Some(guard) => Ok(guard),
        None => {
            set_last_error(
                ctx,
                &format!("{fn_name}: collection handle is in use on another thread"),
            );
            Err(HEGEL_E_CONCURRENT_USE)
        }
    }
}

/// For variable-length values, libhegel decides how many elements to
/// produce. The caller loops on `hegel_collection_more`, drawing one
/// element per returned `true`.
///
/// Parameters:
/// `min_size` / `max_size`: Inclusive size bounds. Pass `UINT64_MAX` as
///   `max_size` for no upper bound, or `HEGEL_MAX_SIZE_DEFAULT` for the
///   default maximum of text and bytes, for a collection that builds one
///   (such as text over an arbitrary alphabet).
/// `out_collection`: Receives a caller-owned handle to pass to the calls
///   below (through any handle of the same test-case family). Release it
///   with `hegel_collection_free` exactly once.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_new_collection(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_size: u64,
    max_size: u64,
    out_collection: *mut *mut HegelCollection,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_new_collection", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    if out_collection.is_null() {
        set_last_error(ctx, "hegel_new_collection: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_collection = ptr::null_mut() };
    let max = if max_size == u64::MAX {
        None
    } else if max_size == HEGEL_MAX_SIZE_DEFAULT {
        Some(crate::native::draws::default_max_size(size_arg(min_size)) as u64)
    } else {
        Some(max_size)
    };
    if let Some(max) = max {
        if min_size > max {
            set_last_error(
                ctx,
                &format!(
                    "hegel_new_collection requires min_size <= max_size, \
                     got [{min_size}, {max}]"
                ),
            );
            return HEGEL_E_INVALID_ARG;
        }
    }
    match tc.stream.new_collection(min_size, max) {
        Ok(state) => {
            unsafe {
                *out_collection = into_raw_send_sync(HegelCollection {
                    state: Mutex::new(state),
                });
            }
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Parameters:
/// `out_more`: Receives whether libhegel wants another element, drawn from
///   `tc`'s stream. Call in a loop until it is `false` and draw the next
///   element in each loop iteration.
///
/// Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_CONCURRENT_USE`
/// when another thread is mid-operation on the collection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_collection_more(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    collection: *mut HegelCollection,
    out_more: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_collection_more", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let collection = match unsafe { collection_ref(ctx, "hegel_collection_more", collection) } {
        Ok(c) => c,
        Err(rc) => return rc,
    };
    if out_more.is_null() {
        set_last_error(ctx, "hegel_collection_more: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let mut state = match collection_lock(ctx, "hegel_collection_more", collection) {
        Ok(state) => state,
        Err(rc) => return rc,
    };
    match tc.stream.collection_more(&mut state) {
        Ok(m) => {
            unsafe { *out_more = m };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Parameters:
/// `why`: Optional human-readable rejection reason (NULL means absent).
///   Validated but currently unused, reserved for future rejection
///   diagnostics.
///
/// Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_CONCURRENT_USE`
/// when another thread is mid-operation on the collection.
///
/// Tells libhegel the last element it produced is invalid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_collection_reject(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    collection: *mut HegelCollection,
    why: *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_collection_reject", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let collection = match unsafe { collection_ref(ctx, "hegel_collection_reject", collection) } {
        Ok(c) => c,
        Err(rc) => return rc,
    };
    let why_str = if why.is_null() {
        None
    } else {
        match unsafe { (*why).as_str() } {
            Ok(s) => Some(s),
            Err(_) => {
                set_last_error(ctx, "hegel_collection_reject: why is not valid UTF-8");
                return HEGEL_E_INVALID_ARG;
            }
        }
    };
    let mut state = match collection_lock(ctx, "hegel_collection_reject", collection) {
        Ok(state) => state,
        Err(rc) => return rc,
    };
    match tc.stream.collection_reject(&mut state, why_str) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Release a collection handle from `hegel_new_collection`. Safe to call
/// with NULL (a no-op that returns `HEGEL_OK`), and safe at any point in any
/// order relative to freeing the test case or the run. Each handle must be
/// freed exactly once; freeing the same handle twice is undefined behaviour.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_collection_free(
    ctx: *mut HegelContext,
    collection: *mut HegelCollection,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !collection.is_null() {
        // SAFETY: `collection` came from `hegel_new_collection`'s
        // Box::into_raw and is freed exactly once here.
        drop(unsafe { Box::from_raw(collection) });
    }
    HEGEL_OK
}

/// Opaque handle to an engine-managed *repeat loop*: a test body that runs
/// again and again, each run an *iteration*, for as long as libhegel wants
/// another one. It is what a frontend's `repeat` is made of, so that every
/// language runs the same number of iterations from the same choices and
/// shrinks a failing loop the same way.
///
/// Created by `hegel_new_repeat` on a test case; driven by
/// `hegel_repeat_more` / `hegel_repeat_failed` through any handle of the
/// *same* test-case family (the root or any clone) — the decisions are
/// drawn from whichever handle makes the call. A loop must not be used from
/// two threads at once: the operations take an internal non-blocking lock
/// and return `HEGEL_E_CONCURRENT_USE` on contention.
///
/// The protocol: call `hegel_repeat_more`; on `true` run the body once,
/// then call `hegel_repeat_more` again. An iteration that ends on a failed
/// assumption is simply over — the loop goes on, and the iteration still
/// counts. An iteration that ends on any other failure ends the loop: call
/// `hegel_repeat_failed`, then complete the test case as interesting. On
/// `false` the loop is over and the body must not run again; what the
/// caller does then (typically end the test case as valid) is its own. The
/// caller prints each iteration's heading and indents its output itself;
/// libhegel prints nothing.
///
/// The handle is independent of the test case and run it was created under:
/// free it with `hegel_repeat_free` exactly once, at any point — before or
/// after the test case or run is freed, in any order relative to other
/// frees.
pub struct HegelRepeat {
    state: Mutex<crate::native::core::ManyState>,
}

/// The largest minimum number of iterations `hegel_new_repeat` draws. A
/// loop then has no maximum: the engine decides iteration by iteration.
const REPEAT_MAX_MIN_SIZE: u64 = 1 << 40;

/// Resolve a repeat handle, recording a diagnostic and returning
/// `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn repeat_ref<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    repeat: *const HegelRepeat,
) -> Result<&'a HegelRepeat, hegel_result_t> {
    match unsafe { repeat.as_ref() } {
        Some(r) => Ok(r),
        None => {
            set_last_error(ctx, &format!("{fn_name}: repeat handle is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Lock a repeat loop's state for one operation. A loop may be driven by at
/// most one thread at a time, so contention is reported as
/// `HEGEL_E_CONCURRENT_USE` rather than waited out.
fn repeat_lock<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    repeat: &'a HegelRepeat,
) -> Result<MutexGuard<'a, crate::native::core::ManyState>, hegel_result_t> {
    match repeat.state.try_lock() {
        Some(guard) => Ok(guard),
        None => {
            set_last_error(
                ctx,
                &format!("{fn_name}: repeat handle is in use on another thread"),
            );
            Err(HEGEL_E_CONCURRENT_USE)
        }
    }
}

/// Start a repeat loop: libhegel decides how many times the body runs, so
/// that the count shrinks like the length of a collection. Draws the
/// loop's minimum number of iterations from `tc`'s stream, so it must be
/// called at the point in the draw sequence where the loop begins. See
/// `hegel_repeat_t` for the protocol.
///
/// Parameters:
/// `out_repeat`: Receives a caller-owned handle to pass to the calls below
///   (through any handle of the same test-case family). Release it with
///   `hegel_repeat_free` exactly once.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_new_repeat(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    out_repeat: *mut *mut HegelRepeat,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_new_repeat", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    if out_repeat.is_null() {
        set_last_error(ctx, "hegel_new_repeat: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_repeat = ptr::null_mut() };
    let state = tc
        .stream
        .generate_integer(&BigInt::from(0u64), &BigInt::from(REPEAT_MAX_MIN_SIZE))
        .and_then(|v| {
            let min_size = u64::try_from(v).unwrap_or(REPEAT_MAX_MIN_SIZE);
            tc.stream.new_collection(min_size, None)
        });
    match state {
        Ok(state) => {
            unsafe {
                *out_repeat = into_raw_send_sync(HegelRepeat {
                    state: Mutex::new(state),
                });
            }
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Parameters:
/// `out_more`: Receives whether libhegel wants another iteration, drawn
///   from `tc`'s stream. Call before each iteration and run the body only
///   on `true`; on `false` the loop is over.
///
/// Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_CONCURRENT_USE`
/// when another thread is mid-operation on the loop.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_repeat_more(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    repeat: *mut HegelRepeat,
    out_more: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_repeat_more", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let repeat = match unsafe { repeat_ref(ctx, "hegel_repeat_more", repeat) } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    if out_more.is_null() {
        set_last_error(ctx, "hegel_repeat_more: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let mut state = match repeat_lock(ctx, "hegel_repeat_more", repeat) {
        Ok(state) => state,
        Err(rc) => return rc,
    };
    match tc.stream.collection_more(&mut state) {
        Ok(m) => {
            unsafe { *out_more = m };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Tells libhegel the iteration just run failed — the body raised anything
/// other than a failed assumption — and so ends the loop. Call it before
/// completing the test case as interesting: it draws from `tc`'s stream
/// what marks the failing iteration, so that the shrinker can tell the
/// iterations before the failure from the one that failed.
///
/// Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_CONCURRENT_USE`
/// when another thread is mid-operation on the loop.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_repeat_failed(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    repeat: *mut HegelRepeat,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_repeat_failed", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let repeat = match unsafe { repeat_ref(ctx, "hegel_repeat_failed", repeat) } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    let _state = match repeat_lock(ctx, "hegel_repeat_failed", repeat) {
        Ok(state) => state,
        Err(rc) => return rc,
    };
    match tc.stream.generate_boolean(0.5, None) {
        Ok(_) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Release a repeat handle from `hegel_new_repeat`. Safe to call with NULL
/// (a no-op that returns `HEGEL_OK`), and safe at any point in any order
/// relative to freeing the test case or the run. Each handle must be freed
/// exactly once; freeing the same handle twice is undefined behaviour.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_repeat_free(
    ctx: *mut HegelContext,
    repeat: *mut HegelRepeat,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !repeat.is_null() {
        // SAFETY: `repeat` came from `hegel_new_repeat`'s Box::into_raw and
        // is freed exactly once here.
        drop(unsafe { Box::from_raw(repeat) });
    }
    HEGEL_OK
}

/// Opaque handle to an engine-managed *recursive generation scope*: the
/// leaf budget and retry bookkeeping for one draw of a recursively defined
/// value (a tree, a document, ...).
///
/// Created by `hegel_new_recursion` on a test case, once per recursive
/// value drawn; driven by `hegel_recursion_branch` / `hegel_recursion_leaf`
/// / `hegel_recursion_retry` / `hegel_recursion_finish` through any handle
/// of the *same* test-case family (the root or any clone) — decisions are
/// drawn from whichever handle makes the call. Like a pool, the scope holds
/// an internal lock, so clone handles driven from parallel threads share
/// the leaf budget safely.
///
/// The protocol, for one sub-value (starting with the root at depth 0):
/// call `hegel_recursion_branch`; on `true` invoke the user's branch
/// function, drawing each of its sub-values at `depth + 1` with this same
/// protocol; on `false` call `hegel_recursion_leaf` and then draw one leaf.
/// When `hegel_recursion_leaf` returns `HEGEL_E_RETRY` the attempt has
/// outgrown the leaf budget: unwind out of the user's generators without
/// drawing anything further, call `hegel_recursion_retry`, and on `HEGEL_OK`
/// start the whole value again from the root. Once the root sub-value has
/// finished, call `hegel_recursion_finish`: `HEGEL_OK` accepts the value,
/// while `HEGEL_E_RETRY` means the engine discarded the attempt as
/// mispriced — drop the value and start again from the root (without
/// calling `hegel_recursion_retry`). All policy — the branch probabilities
/// and their adaptation to the branch arities actually produced, the depth
/// and leaf limits, and when to give up — lives in the engine, so recursive
/// values are identically distributed in every language frontend.
///
/// The handle is independent of the test case and run it was created under:
/// free it with `hegel_recursion_free` exactly once, at any point — before
/// or after the test case or run is freed, in any order relative to other
/// frees.
pub struct HegelRecursion {
    state: Mutex<crate::native::core::RecursionState>,
}

/// Resolve a recursion handle, recording a diagnostic and returning
/// `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn recursion_ref<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    recursion: *const HegelRecursion,
) -> Result<&'a HegelRecursion, hegel_result_t> {
    match unsafe { recursion.as_ref() } {
        Some(r) => Ok(r),
        None => {
            set_last_error(ctx, &format!("{fn_name}: recursion handle is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Open a recursive generation scope: libhegel decides where the value
/// branches, where it bottoms out in leaves, and when an attempt has grown
/// too large and must be retried. See `hegel_recursion_t` for the protocol.
/// Draws the scope's target size from `tc`'s stream (when `max_leaves` is
/// at least 2), so it must be called at the point in the draw sequence
/// where the recursive value begins.
///
/// Parameters:
/// `max_depth`: Branches nest at most this deep; sub-values at this depth
///   are always leaves, so 0 generates only leaves.
/// `max_leaves`: The most leaves one generated value may contain. Each
///   value steers toward a target size drawn from this range. Attempts
///   that outgrow the budget are discarded and retried steering toward a
///   smaller target, and the test case is rejected as invalid (as a failed
///   assumption is) once `HEGEL_RECURSION_ATTEMPTS` attempts in a row fail
///   to fit.
/// `out_recursion`: Receives a caller-owned handle to pass to the calls
///   below (through any handle of the same test-case family). Release it
///   with `hegel_recursion_free` exactly once.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_new_recursion(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    max_depth: u64,
    max_leaves: u64,
    out_recursion: *mut *mut HegelRecursion,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_new_recursion", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    if out_recursion.is_null() {
        set_last_error(ctx, "hegel_new_recursion: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_recursion = ptr::null_mut() };
    match tc.stream.new_recursion(max_depth, max_leaves) {
        Ok(state) => {
            unsafe {
                *out_recursion = into_raw_send_sync(HegelRecursion {
                    state: Mutex::new(state),
                });
            }
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Parameters:
/// `depth`: The nesting depth of the sub-value about to be drawn: 0 for the
///   root, and one more than the enclosing branch for its sub-values.
/// `out_branch`: Receives the leaf-or-branch decision, drawn from `tc`'s
///   stream: `true` means invoke the branch function, `false` means the
///   sub-value is a leaf (call `hegel_recursion_leaf`, then draw it).
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_recursion_branch(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    recursion: *mut HegelRecursion,
    depth: u64,
    out_branch: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_recursion_branch", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let recursion = match unsafe { recursion_ref(ctx, "hegel_recursion_branch", recursion) } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    if out_branch.is_null() {
        set_last_error(ctx, "hegel_recursion_branch: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let mut state = recursion.state.lock();
    match tc.stream.recursion_branch(&mut state, depth) {
        Ok(b) => {
            unsafe { *out_branch = b };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Count one leaf against the current attempt's budget. Call immediately
/// before drawing each leaf value.
///
/// Returns `HEGEL_OK` (draw the leaf), `HEGEL_E_RETRY` (the attempt has
/// outgrown `max_leaves`: unwind it without drawing anything further and
/// call `hegel_recursion_retry`), or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_recursion_leaf(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    recursion: *mut HegelRecursion,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_recursion_leaf", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let recursion = match unsafe { recursion_ref(ctx, "hegel_recursion_leaf", recursion) } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    let mut state = recursion.state.lock();
    match tc.stream.recursion_leaf(&mut state) {
        Ok(true) => HEGEL_OK,
        Ok(false) => {
            set_last_error(
                ctx,
                &format!(
                    "recursive value needs more than max_leaves = {} leaves; \
                     discard the attempt with hegel_recursion_retry",
                    state.max_leaves
                ),
            );
            HEGEL_E_RETRY
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Discard a generation attempt that returned `HEGEL_E_RETRY`: the spans it
/// left open are closed and marked discarded, its leaf budget is reset, and
/// the next attempt uses a lower branching probability. Call only after
/// unwinding out of the user's generators, from the stack depth at which
/// `hegel_new_recursion` was called.
///
/// Returns `HEGEL_OK` (start the value again from the root),
/// `HEGEL_E_ASSUME` (attempts exhausted: the test case has been concluded
/// invalid, abort the body as for any failed assumption), or
/// `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_recursion_retry(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    recursion: *mut HegelRecursion,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_recursion_retry", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let recursion = match unsafe { recursion_ref(ctx, "hegel_recursion_retry", recursion) } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    let mut state = recursion.state.lock();
    match tc.stream.recursion_retry(&mut state) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Report that the recursive value has finished generating: its root
/// sub-value (and therefore the whole tree) is complete. The engine checks
/// the branch pricing the attempt started from against the branch arities
/// it actually produced.
///
/// Returns `HEGEL_OK` (the value is accepted — use it),
/// `HEGEL_E_RETRY` (the attempt was mispriced and has been discarded, its
/// spans closed as discarded: drop the value and start again from the
/// root, *without* calling `hegel_recursion_retry`), or
/// `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_recursion_finish(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    recursion: *mut HegelRecursion,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_recursion_finish", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let recursion = match unsafe { recursion_ref(ctx, "hegel_recursion_finish", recursion) } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    let mut state = recursion.state.lock();
    match tc.stream.recursion_finish(&mut state) {
        Ok(true) => HEGEL_OK,
        Ok(false) => {
            set_last_error(
                ctx,
                "recursive value was priced for branches with more children than its \
                 branch function draws; regenerate it from the root",
            );
            HEGEL_E_RETRY
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Release a recursion handle from `hegel_new_recursion`. Safe to call with
/// NULL (a no-op that returns `HEGEL_OK`), and safe at any point in any
/// order relative to freeing the test case or the run. Each handle must be
/// freed exactly once; freeing the same handle twice is undefined behaviour.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_recursion_free(
    ctx: *mut HegelContext,
    recursion: *mut HegelRecursion,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !recursion.is_null() {
        // SAFETY: `recursion` came from `hegel_new_recursion`'s
        // Box::into_raw and is freed exactly once here.
        drop(unsafe { Box::from_raw(recursion) });
    }
    HEGEL_OK
}

/// Opaque handle to an engine-managed *variable pool* for stateful testing.
///
/// Created by `hegel_new_pool` on a test case; driven by `hegel_pool_add` /
/// `hegel_pool_generate` through any handle of the *same* test-case family
/// (the root or any clone) — the draw comes from whichever handle makes the
/// call. Unlike a collection, a pool may legitimately be shared between
/// clone handles driven from parallel threads: it holds an internal lock,
/// so concurrent operations serialize instead of erroring. (Which variable
/// a concurrent draw picks then depends on scheduling order, with the usual
/// replay caveat for racy tests.)
///
/// The handle is independent of the test case and run it was created under:
/// free it with `hegel_pool_free` exactly once, at any point — before or
/// after the test case or run is freed, in any order relative to other
/// frees.
pub struct HegelPool {
    variables: Mutex<crate::native::core::NativeVariables>,
}

/// Resolve a pool handle, recording a diagnostic and returning
/// `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn pool_ref<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    pool: *const HegelPool,
) -> Result<&'a HegelPool, hegel_result_t> {
    match unsafe { pool.as_ref() } {
        Some(p) => Ok(p),
        None => {
            set_last_error(ctx, &format!("{fn_name}: pool handle is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// A pool tracks a set of variable ids libhegel can draw from and shrink
/// over. It is mostly used for stateful testing, where a rule needs to act
/// on some previously generated value. The caller keeps its own mapping
/// from variable id to the value it generated.
///
/// Parameters:
/// `out_pool`: Receives a caller-owned handle to pass to the calls below
///   (through any handle of the same test-case family). Release it with
///   `hegel_pool_free` exactly once.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_new_pool(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    out_pool: *mut *mut HegelPool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_new_pool", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    if out_pool.is_null() {
        set_last_error(ctx, "hegel_new_pool: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_pool = ptr::null_mut() };
    match tc.stream.new_pool() {
        Ok(variables) => {
            unsafe {
                *out_pool = into_raw_send_sync(HegelPool {
                    variables: Mutex::new(variables),
                });
            }
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Parameters:
/// `out_variable_id`: Receives a fresh variable id, which the caller
///   associates with the value it just generated.
///
/// The id is drawn from `tc`'s stream and recorded in the choice sequence
/// by value, so it stays stable while the test case shrinks: deleting an
/// earlier addition never renumbers the survivors.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_pool_add(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    pool: *mut HegelPool,
    out_variable_id: *mut i64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_pool_add", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let pool = match unsafe { pool_ref(ctx, "hegel_pool_add", pool) } {
        Ok(p) => p,
        Err(rc) => return rc,
    };
    if out_variable_id.is_null() {
        set_last_error(ctx, "hegel_pool_add: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let mut variables = pool.variables.lock();
    match tc.stream.pool_add(&mut variables) {
        Ok(id) => {
            unsafe { *out_variable_id = id };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Draws a variable from the pool, letting libhegel choose (and shrink)
/// which previously added variable to reuse. The choice is drawn from
/// `tc`'s stream and recorded as the chosen variable id itself, not as an
/// index into the pool's current contents, so shrinking away other
/// additions never changes which variable a recorded choice refers to.
///
/// Parameters:
/// `consume`: When `true` the drawn variable is removed from the pool, and
///   stays removed unless `hegel_pool_restore` puts it back. When `false`
///   it is not removed.
/// `out_variable_id`: Receives the variable id libhegel chose.
///
/// Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_ASSUME` if the pool
/// has no variables — treat it like any other failed assumption.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_pool_generate(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    pool: *mut HegelPool,
    consume: bool,
    out_variable_id: *mut i64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_pool_generate", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let pool = match unsafe { pool_ref(ctx, "hegel_pool_generate", pool) } {
        Ok(p) => p,
        Err(rc) => return rc,
    };
    if out_variable_id.is_null() {
        set_last_error(ctx, "hegel_pool_generate: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let mut variables = pool.variables.lock();
    match tc.stream.pool_generate(&mut variables, consume) {
        Ok(id) => {
            unsafe { *out_variable_id = id };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Puts back the variable `variable_id`, which a consuming
/// `hegel_pool_generate` removed from the pool, so it can be drawn again.
/// Call it when the value drawn with that consuming draw is being thrown
/// away unused, as a filter does with a rejected attempt, so the pool is
/// left as if the draw had never happened. Any handle of the test-case
/// family may put back a variable, whichever handle consumed it. libhegel
/// never puts a variable back of its own accord, so a consumed variable
/// stays consumed until this is called for it.
///
/// Parameters:
/// `variable_id`: The id a consuming `hegel_pool_generate` returned.
///
/// Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG` when
/// `variable_id` is not a consumed variable of the pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_pool_restore(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    pool: *mut HegelPool,
    variable_id: i64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_pool_restore", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let pool = match unsafe { pool_ref(ctx, "hegel_pool_restore", pool) } {
        Ok(p) => p,
        Err(rc) => return rc,
    };
    let mut variables = pool.variables.lock();
    match tc.stream.pool_restore(&mut variables, variable_id) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Release a pool handle from `hegel_new_pool`. Safe to call with NULL (a
/// no-op that returns `HEGEL_OK`), and safe at any point in any order
/// relative to freeing the test case or the run, provided no pool operation
/// is still in flight on another thread. Each handle must be freed exactly
/// once; freeing the same handle twice is undefined behaviour.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_pool_free(
    ctx: *mut HegelContext,
    pool: *mut HegelPool,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !pool.is_null() {
        // SAFETY: `pool` came from `hegel_new_pool`'s Box::into_raw and is
        // freed exactly once here.
        drop(unsafe { Box::from_raw(pool) });
    }
    HEGEL_OK
}

/// Convert a C array of `len` strings into owned Rust
/// strings, setting `hegel_context_last_error` and returning the error
/// code on a null array (with `len > 0`), a malformed entry, or a non-UTF-8
/// entry.
unsafe fn names_from_c_array(
    ctx: *mut HegelContext,
    func: &str,
    what: &str,
    names: *const hegel_string_t,
    len: usize,
) -> Result<Vec<String>, hegel_result_t> {
    if (names.is_null() && len > 0)
        || len > isize::MAX as usize / core::mem::size_of::<hegel_string_t>()
    {
        set_last_error(
            ctx,
            &format!("{func}: {what} pointer is null or length is invalid"),
        );
        return Err(HEGEL_E_INVALID_ARG);
    }
    let strings = if len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(names, len) }
    };
    let mut out = Vec::with_capacity(len);
    for (i, &value) in strings.iter().enumerate() {
        out.push(unsafe { required_utf8_arg(ctx, func, &format!("{what}[{i}]"), value) }?);
    }
    Ok(out)
}

/// Opaque handle to an engine-owned *state machine* for stateful
/// (rule-based) testing, sequential or concurrent.
///
/// Created by `hegel_new_state_machine` on a test case, declared with
/// `hegel_state_machine_add_rule` / `hegel_state_machine_add_invariant`,
/// sealed by `hegel_state_machine_start`, and driven by
/// `hegel_state_machine_next_group` / `hegel_state_machine_next_rule` /
/// `hegel_state_machine_rule_rejected` through any handle of the *same*
/// test-case family (the root or any clone) — each choice is drawn from
/// whichever handle makes the call. The machine holds an internal lock, so
/// concurrent use from two clone handles serializes instead of erroring.
///
/// The handle is independent of the test case and run it was created under:
/// free it with `hegel_state_machine_free` exactly once, at any point —
/// before or after the test case or run is freed, in any order relative to
/// other frees.
pub struct HegelStateMachine {
    machine: Mutex<crate::native::core::NativeStateMachine>,
}

/// Resolve a state-machine handle, recording a diagnostic and returning
/// `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn state_machine_ref<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    state_machine: *const HegelStateMachine,
) -> Result<&'a HegelStateMachine, hegel_result_t> {
    match unsafe { state_machine.as_ref() } {
        Some(m) => Ok(m),
        None => {
            set_last_error(ctx, &format!("{fn_name}: state machine handle is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Create an empty *state machine* for engine-owned stateful (rule-based)
/// testing, sequential or concurrent, with its concurrency bounds and step
/// count. The machine is built in three steps: this call, then one
/// `hegel_state_machine_add_rule` per rule and one
/// `hegel_state_machine_add_invariant` per invariant, then
/// `hegel_state_machine_start`, which seals the declaration and draws the
/// concurrency level. Only then may rounds be driven.
///
/// The caller runs `max_concurrency` workers (typically worker threads),
/// as reported by `hegel_state_machine_start`. The engine draws the
/// machine's concurrency level — how many of those workers pull rules —
/// in `[min_concurrency, max_concurrency]` when the machine starts and may
/// redraw it between rounds; `hegel_state_machine_next_group` reports it.
/// The engine owns the distribution, which is weighted toward `max_concurrency`
/// (concurrency bugs need concurrency) rather than shrink-biased toward the
/// minimum. Pass `min_concurrency == max_concurrency` to fix the level
/// without consuming entropy — `1, 1` for a sequential machine.
/// `step_count` is the target number of counted rounds the machine runs per
/// test case: every case runs at least one round and at most `step_count`
/// (at concurrency 1, where a round is one rule, that is at most
/// `step_count` completed rules), and each sampled invariant is checked with
/// probability `max(0.01, 1 / step_count)` per join point. The engine has no default;
/// frontends typically use 50.
///
/// The engine owns rule selection — including swarm testing, where each
/// worker enables a random subset of rules (at least one per group) and
/// selection draws only from that subset, with probability proportional
/// to the rules' weights among the enabled rules of the current group. A
/// rule's realized frequency therefore depends on which other rules its
/// worker has enabled: the weights are a guide, not a guarantee. The
/// caller drives execution in rounds: on the root test-case handle it asks
/// `hegel_state_machine_next_group` whether another round should run, then
/// each worker asks `hegel_state_machine_next_rule` which rule to run and
/// applies it, until that call signals the join point. Rules in the same
/// group may run concurrently; rules that share no group never overlap.
///
/// Concurrency alone does not mark the run nondeterministic: a properly
/// serialized concurrent machine can fail deterministically, so the engine
/// watches the run's observed behavior — verdict flips, replay misses —
/// exactly as it does for any other test, and switches into
/// nondeterministic handling (or aborts, under `error` strictness) only
/// when those observations fire.
///
/// On success writes a caller-owned handle into `*out_state_machine` —
/// pass it to the `hegel_state_machine_*` calls (through any handle of the
/// same test-case family) and release it with `hegel_state_machine_free`
/// exactly once — and returns `HEGEL_OK`. Returns `HEGEL_E_STOP_TEST` when
/// the engine's choice budget is exhausted (the caller should abort the
/// body and call `hegel_mark_complete` with `HEGEL_STATUS_OVERRUN`).
/// Returns `HEGEL_E_INVALID_ARG` if `min_concurrency < 1`,
/// `max_concurrency < min_concurrency`, or `step_count < 1`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_new_state_machine(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_concurrency: i64,
    max_concurrency: i64,
    step_count: i64,
    out_state_machine: *mut *mut HegelStateMachine,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_new_state_machine", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    if out_state_machine.is_null() {
        set_last_error(ctx, "hegel_new_state_machine: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_state_machine = ptr::null_mut() };
    match tc
        .stream
        .new_state_machine(min_concurrency, max_concurrency, step_count)
    {
        Ok(machine) => {
            unsafe {
                *out_state_machine = into_raw_send_sync(HegelStateMachine {
                    machine: Mutex::new(machine),
                });
            }
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Declare the next rule of a state machine that has not started: the
/// rule's index — the value `hegel_state_machine_next_rule` later hands
/// out for it — is the number of rules declared before it, so rules are
/// numbered in declaration order from 0. `name` is a UTF-8 name used in
/// diagnostics. `weight` is the rule's selection weight relative to the
/// other rules of whichever group is current, a finite, strictly positive
/// double (1.0 for an unweighted rule). `groups` is an array of
/// `num_groups` concurrency-group ids the rule belongs to: at least one,
/// with no duplicates. Group ids are arbitrary (any value except
/// `HEGEL_STATE_MACHINE_DONE`, which `hegel_state_machine_next_group`
/// reserves as its termination sentinel): the machine has one concurrency
/// group per distinct id across every declared rule, and a rule listed in
/// several groups is handed out in each of their rounds.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if the machine has already
/// started, `name` is null or not UTF-8, `weight` is not finite and
/// positive, `num_groups` is zero, `groups` is null, or an entry of
/// `groups` is `HEGEL_STATE_MACHINE_DONE` or repeated; or
/// `HEGEL_E_STOP_TEST` once the engine's choice budget is exhausted.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_add_rule(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    name: hegel_string_t,
    weight: f64,
    groups: *const i64,
    num_groups: usize,
) -> hegel_result_t {
    const FN: &str = "hegel_state_machine_add_rule";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let state_machine = match unsafe { state_machine_ref(ctx, FN, state_machine) } {
        Ok(m) => m,
        Err(rc) => return rc,
    };
    let name = match unsafe { required_utf8_arg(ctx, FN, "name", name) } {
        Ok(name) => name,
        Err(rc) => return rc,
    };
    if groups.is_null() && num_groups > 0 {
        set_last_error(ctx, &format!("{FN}: groups is null"));
        return HEGEL_E_INVALID_ARG;
    }
    let groups: Vec<i64> = if num_groups == 0 {
        Vec::new()
    } else {
        unsafe { core::slice::from_raw_parts(groups, num_groups) }.to_vec()
    };
    if let Some(i) = groups.iter().position(|&id| id == HEGEL_STATE_MACHINE_DONE) {
        set_last_error(
            ctx,
            &format!(
                "{FN}: groups[{i}] is {HEGEL_STATE_MACHINE_DONE} (HEGEL_STATE_MACHINE_DONE), \
                 which is reserved as the termination sentinel of \
                 hegel_state_machine_next_group"
            ),
        );
        return HEGEL_E_INVALID_ARG;
    }
    let mut machine = state_machine.machine.lock();
    match tc
        .stream
        .state_machine_add_rule(&mut machine, &name, weight, groups)
    {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Declare the next invariant of a state machine that has not started: the
/// invariant's index — the value `hegel_state_machine_should_check_invariant`
/// takes for it — is the number of invariants declared before it, so
/// invariants are numbered in declaration order from 0. `name` is a UTF-8
/// name used in diagnostics. With `always_check`,
/// `hegel_state_machine_should_check_invariant` answers true for the
/// invariant unconditionally; otherwise it samples.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if the machine has already
/// started or `name` is null or not UTF-8; or `HEGEL_E_STOP_TEST` once the
/// engine's choice budget is exhausted.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_add_invariant(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    name: hegel_string_t,
    always_check: bool,
) -> hegel_result_t {
    const FN: &str = "hegel_state_machine_add_invariant";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let state_machine = match unsafe { state_machine_ref(ctx, FN, state_machine) } {
        Ok(m) => m,
        Err(rc) => return rc,
    };
    let name = match unsafe { required_utf8_arg(ctx, FN, "name", name) } {
        Ok(name) => name,
        Err(rc) => return rc,
    };
    let mut machine = state_machine.machine.lock();
    match tc
        .stream
        .state_machine_add_invariant(&mut machine, &name, always_check)
    {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Declare a callback for one of a state machine's hooks, before the
/// machine's hooks begin to run. `hook` names the hook:
///
/// - `antithesis:run:setup` callbacks run first. Inside Antithesis, Hegel
///   then reports setup complete, so they run once, before Antithesis
///   snapshots the system.
/// - `antithesis:timeline:setup` callbacks run once Antithesis has started
///   the first rollout, so every timeline runs them afresh, each with
///   fault injection paused. Re-randomize anything that should differ
///   between timelines here.
///
/// The callback's index — the value `hegel_state_machine_next_hook` later
/// hands out for it — is the number of hooks declared before it, so hooks
/// are numbered in declaration order from 0 across both kinds. `name` is a
/// UTF-8 name for the callback, used in error messages.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if `hook` is not one of the
/// hook names, `hook` or `name` is null or not UTF-8, or the machine's
/// hooks have begun to run or it has started.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_add_hook(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    hook: hegel_string_t,
    name: hegel_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_state_machine_add_hook";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let state_machine = match unsafe { state_machine_ref(ctx, FN, state_machine) } {
        Ok(m) => m,
        Err(rc) => return rc,
    };
    let hook = match unsafe { required_utf8_arg(ctx, FN, "hook", hook) } {
        Ok(hook) => hook,
        Err(rc) => return rc,
    };
    let name = match unsafe { required_utf8_arg(ctx, FN, "name", name) } {
        Ok(name) => name,
        Err(rc) => return rc,
    };
    let mut machine = state_machine.machine.lock();
    match tc.stream.state_machine_add_hook(&mut machine, &hook, &name) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Write the index of the state machine's next hook callback to run into
/// `*out_hook_index`, or `HEGEL_STATE_MACHINE_DONE` once every declared
/// callback has run. Call it on the root test-case handle after declaring
/// the machine, running each callback it hands out, until it reports
/// `HEGEL_STATE_MACHINE_DONE`; then call `hegel_state_machine_start`. A
/// machine with hooks cannot start before that.
///
/// The `antithesis:run:setup` callbacks come first, then the
/// `antithesis:timeline:setup` callbacks, each kind in declaration order.
/// The engine owns everything between them. Inside Antithesis:
///
/// - The first call starts watching `/opt/antithesis/rollouts` for
///   rollouts.
/// - After the last run setup callback, the call reports setup complete to
///   Antithesis and blocks until Antithesis starts the first rollout:
///   Antithesis sets the modification time of
///   `/opt/antithesis/rollouts/new` to 0 at boot and touches the file at
///   the start of every rollout, so the call blocks while that time is 0.
///   A process started after the snapshot finds it already touched and
///   does not block.
///   Release any runtime lock (Python's GIL, OCaml's domain lock) around
///   it.
/// - Fault injection is paused from the call that hands out the first
///   timeline setup callback until the call after the last, or until the
///   machine is freed if a callback fails.
///
/// Without `/opt/antithesis/rollouts`, outside Antithesis or under
/// `snouty validate`, there is one timeline: the callbacks are handed out
/// back to back, with a warning inside Antithesis when timeline setup
/// callbacks are declared (Antithesis provides the directory from version
/// 69.2). Any error is final: later calls fail too. Draws nothing.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if `out_hook_index` is null,
/// the machine has started, or an Antithesis step fails
/// (`hegel_context_last_error` says which).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_next_hook(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    out_hook_index: *mut i64,
) -> hegel_result_t {
    const FN: &str = "hegel_state_machine_next_hook";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let state_machine = match unsafe { state_machine_ref(ctx, FN, state_machine) } {
        Ok(m) => m,
        Err(rc) => return rc,
    };
    if out_hook_index.is_null() {
        set_last_error(ctx, &format!("{FN}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    let mut machine = state_machine.machine.lock();
    match tc.stream.state_machine_next_hook(&mut machine) {
        Ok(index) => {
            unsafe { *out_hook_index = index.unwrap_or(HEGEL_STATE_MACHINE_DONE) };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Seal a state machine's declared rules and invariants and draw its
/// concurrency level, writing `max_concurrency` into `*out_concurrency`: the
/// caller must run exactly that many workers, indexed `0 .. concurrency`,
/// for the whole test case. `hegel_state_machine_next_group` reports how
/// many of them are active each round. No rule
/// or invariant may be added afterwards, and no round may be driven
/// before. Starting draws from the calling handle's stream: the
/// concurrency level and each worker's swarm parameters are decided here,
/// up front, so the machine is fully constructed before any rule is
/// requested.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` if no rule was declared,
/// the machine was already started, `out_concurrency` is null, or the
/// machine declares hooks and `hegel_state_machine_next_hook` has not yet
/// reported that every one has run; or
/// `HEGEL_E_STOP_TEST` when the engine's choice budget is exhausted (the
/// caller should abort the body and call `hegel_mark_complete` with
/// `HEGEL_STATUS_OVERRUN`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_start(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    out_concurrency: *mut i64,
) -> hegel_result_t {
    const FN: &str = "hegel_state_machine_start";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let state_machine = match unsafe { state_machine_ref(ctx, FN, state_machine) } {
        Ok(m) => m,
        Err(rc) => return rc,
    };
    if out_concurrency.is_null() {
        set_last_error(ctx, &format!("{FN}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    let mut machine = state_machine.machine.lock();
    match tc.stream.state_machine_start(&mut machine) {
        Ok(concurrency) => {
            unsafe { *out_concurrency = concurrency };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Value written to `*out_rule_index` by `hegel_state_machine_next_rule`
/// when the calling worker's round budget is exhausted (stop running rules
/// and wait for the next group / join point), and to `*out_group_id` by
/// `hegel_state_machine_next_group` when the whole state machine is done
/// (run no further rounds), and to `*out_hook_index` by
/// `hegel_state_machine_next_hook` once every hook has run.
pub const HEGEL_STATE_MACHINE_DONE: i64 = i64::MIN;

/// Start the machine's next round: make the per-round stop decision (a
/// recorded boolean draw with a small stop probability, bounded by the
/// machine's `step_count`) and, if the test case continues, draw
/// which concurrency group is current for the round. Writes the current
/// group's id (as passed to `hegel_state_machine_add_rule`) into
/// `*out_group_id` when a new round has begun and the workers should pull
/// rules again — the id identifies the round's group, e.g. for trace
/// output — or `HEGEL_STATE_MACHINE_DONE` (`INT64_MIN`) to indicate
/// termination of the whole state machine. (`hegel_state_machine_add_rule`
/// rejects `HEGEL_STATE_MACHINE_DONE` as a group id so it stays
/// unambiguous here.)
///
/// When a new round has begun, also writes the round's concurrency level
/// into `*out_concurrency`: that many workers, chosen by the engine, are
/// handed rules this round, and the rest get `HEGEL_STATE_MACHINE_DONE`
/// from `hegel_state_machine_next_rule`. Each round redraws, with
/// probability 1/50, the level, the active workers, every
/// worker's swarm parameters, and the test case's value distribution. On
/// the first round after Antithesis starts a new rollout, it always
/// redraws, once a machine with hooks in the process watches for rollouts.
///
/// Call this on the root test-case handle (the handle used for
/// hegel_new_state_machine) at every join point — after each worker's
/// `hegel_state_machine_next_rule` stream is exhausted — including before the
/// first rule is requested. This applies to sequential machines too: the
/// frontend must advance the group when the rule stream is exhausted, even
/// though there is only a single group.
///
/// `state_machine` must be a handle returned by `hegel_new_state_machine`
/// on this test-case family, started with `hegel_state_machine_start`
/// (`HEGEL_E_INVALID_ARG` otherwise). Returns `HEGEL_E_STOP_TEST` when the
/// engine's choice budget is exhausted (the caller should abort the body
/// and call `hegel_mark_complete` with `HEGEL_STATUS_OVERRUN`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_next_group(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    out_group_id: *mut i64,
    out_concurrency: *mut i64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_state_machine_next_group", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let state_machine =
        match unsafe { state_machine_ref(ctx, "hegel_state_machine_next_group", state_machine) } {
            Ok(m) => m,
            Err(rc) => return rc,
        };
    if out_group_id.is_null() || out_concurrency.is_null() {
        set_last_error(ctx, "hegel_state_machine_next_group: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    tc.family.flush_output();
    let mut machine = state_machine.machine.lock();
    match tc.stream.state_machine_next_group(&mut machine) {
        Ok(Some(group)) => {
            unsafe {
                *out_group_id = group;
                *out_concurrency = machine.concurrency();
            }
            HEGEL_OK
        }
        Ok(None) => {
            unsafe { *out_group_id = HEGEL_STATE_MACHINE_DONE };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Draw the index of the next rule for worker `worker_index` to run this
/// round, letting the engine choose the rule sequence. The returned index
/// is always a rule belonging to the current concurrency group (see
/// `hegel_state_machine_next_group`). Swarm testing is applied per worker:
/// a random subset of rules is enabled (at least one per group) on the
/// worker's first selection and selection is restricted to that subset
/// until the machine re-randomizes (see `hegel_state_machine_next_group`).
///
/// `tc` may be any handle of the machine's test-case family: the machine's
/// state is family-wide, and the handle only determines which choice
/// stream the selection draws land in. At concurrency 1, it's safe to use
/// the root handle for everything. At concurrency > 1, each worker should
/// draw from its own `hegel_test_case_clone` handle (a single handle may
/// be driven by at most one thread at a time), cloned once before the
/// first round and kept for the whole test case, while the root handle
/// stays with whoever drives `hegel_state_machine_next_group`.
///
/// `worker_index` identifies the calling worker and must satisfy
/// `0 <= worker_index < concurrency` (the value `hegel_state_machine_start`
/// wrote to `*out_concurrency`). A worker left out of the round's active
/// set gets `HEGEL_STATE_MACHINE_DONE` without drawing anything;
/// an index rather than the handle identifies the worker because a single
/// OS thread could hold multiple test-case clones. Draws consult only
/// per-worker and per-clone state, so draws on one worker don't affect
/// draws on another.
///
/// Writes `HEGEL_STATE_MACHINE_DONE` (`INT64_MIN`) into `*out_rule_index`
/// when the worker's round budget is exhausted: stop running rules and wait
/// for the next group / join point.
///
/// `state_machine` must be a handle returned by `hegel_new_state_machine`
/// on this test-case family, started with `hegel_state_machine_start`
/// (`HEGEL_E_INVALID_ARG` otherwise). Returns `HEGEL_E_STOP_TEST` when the
/// engine's choice budget is exhausted (the caller should abort the body
/// and call `hegel_mark_complete` with `HEGEL_STATUS_OVERRUN`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_next_rule(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    worker_index: i64,
    out_rule_index: *mut i64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_state_machine_next_rule", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let state_machine =
        match unsafe { state_machine_ref(ctx, "hegel_state_machine_next_rule", state_machine) } {
            Ok(m) => m,
            Err(rc) => return rc,
        };
    if out_rule_index.is_null() {
        set_last_error(ctx, "hegel_state_machine_next_rule: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let mut machine = state_machine.machine.lock();
    match tc
        .stream
        .state_machine_next_rule(&mut machine, worker_index)
    {
        Ok(Some(index)) => {
            unsafe { *out_rule_index = index };
            HEGEL_OK
        }
        Ok(None) => {
            unsafe { *out_rule_index = HEGEL_STATE_MACHINE_DONE };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Report that the rule most recently returned by
/// `hegel_state_machine_next_rule` to worker `worker_index` was rejected:
/// an assumption failed before the rule completed, so it should not count
/// toward libhegel's budget for the test case. At concurrency 1 the
/// current round then does not count toward the step budget; at
/// concurrency > 1 the rule does not advance the worker's per-round
/// continue/stop decision, so the worker's next
/// `hegel_state_machine_next_rule` call retries the slot.
///
/// `worker_index` must satisfy `0 <= worker_index < concurrency`, exactly
/// as for `hegel_state_machine_next_rule`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when the worker has no
/// outstanding rule — no rule has been returned to it this round, its
/// current rule was already reported as rejected, or it has already pulled
/// another rule.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_rule_rejected(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    worker_index: i64,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_state_machine_rule_rejected", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let state_machine =
        match unsafe { state_machine_ref(ctx, "hegel_state_machine_rule_rejected", state_machine) }
        {
            Ok(m) => m,
            Err(rc) => return rc,
        };
    let mut machine = state_machine.machine.lock();
    match tc
        .stream
        .state_machine_rule_rejected(&mut machine, worker_index)
    {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Decide whether the caller should run invariant `invariant_index` at the
/// current join point, writing the decision into `*out_should_check`: true
/// unconditionally (consuming no entropy) for an invariant declared with
/// `always_check` set, otherwise a
/// recorded boolean draw that is true with probability `max(0.01, 1 / step_count)`
/// (the machine's creation-time step count). The caller owns the machine's guaranteed
/// invariant checks — its initial state, and its final state once
/// `hegel_state_machine_next_group` signals termination — and should run
/// those unconditionally, without calling this.
///
/// `invariant_index` identifies the invariant by its declaration order
/// (`hegel_state_machine_add_invariant`). Call once per invariant per join
/// point, from the same handle that makes the
/// `hegel_state_machine_next_group` calls.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_ARG` when `invariant_index` is
/// outside the machine's declared invariants, the machine has not
/// started, or `out_should_check` is
/// null, or `HEGEL_E_STOP_TEST` when the engine's choice budget is
/// exhausted (the caller should abort the body and call
/// `hegel_mark_complete` with `HEGEL_STATUS_OVERRUN`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_should_check_invariant(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    state_machine: *mut HegelStateMachine,
    invariant_index: i64,
    out_should_check: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) =
        match unsafe { tc_guard(ctx, "hegel_state_machine_should_check_invariant", tc) } {
            Ok(t) => t,
            Err(rc) => return rc,
        };
    let state_machine = match unsafe {
        state_machine_ref(
            ctx,
            "hegel_state_machine_should_check_invariant",
            state_machine,
        )
    } {
        Ok(m) => m,
        Err(rc) => return rc,
    };
    if out_should_check.is_null() {
        set_last_error(
            ctx,
            "hegel_state_machine_should_check_invariant: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    let mut machine = state_machine.machine.lock();
    match tc
        .stream
        .state_machine_should_check_invariant(&mut machine, invariant_index)
    {
        Ok(should_check) => {
            unsafe { *out_should_check = should_check };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Pause fault injection for the duration of a check on this test case:
/// inside [Antithesis](https://antithesis.com/), ask the fuzzer to stop
/// injecting faults until the matching `hegel_unpause_faults` on the same
/// handle. Frontends bracket each stateful invariant declared with
/// `pause_faults` with this pair, so the invariant observes the system under
/// test without a fault landing in the middle of the check.
///
/// Antithesis names its fault-control program in the
/// `ANTITHESIS_FAULT_CONTROL` environment variable; this runs that program
/// with `--pause` and waits for it. When the variable is unset, or names
/// nothing that exists, nothing happens and the call succeeds, so a test
/// declaring `pause_faults` runs the same outside Antithesis.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `tc`, or
/// `HEGEL_E_INVALID_ARG` when the program exists but could not be run or
/// exited with a non-zero status; `hegel_context_last_error` then names the
/// program and what went wrong.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_pause_faults(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
) -> hegel_result_t {
    clear_last_error(ctx);
    if unsafe { tc.as_ref() }.is_none() {
        set_last_error(ctx, "hegel_pause_faults: test case pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    }
    match crate::antithesis::pause_faults() {
        Ok(()) => HEGEL_OK,
        Err(message) => {
            set_last_error(ctx, &format!("hegel_pause_faults: {message}"));
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Resume fault injection paused by `hegel_pause_faults` on this test case,
/// by running the `ANTITHESIS_FAULT_CONTROL` program with `--unpause`. Like
/// pausing, does nothing when the variable is unset or names nothing that
/// exists.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `tc`, or
/// `HEGEL_E_INVALID_ARG` when the program exists but could not be run or
/// exited with a non-zero status; `hegel_context_last_error` then names the
/// program and what went wrong.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_unpause_faults(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
) -> hegel_result_t {
    clear_last_error(ctx);
    if unsafe { tc.as_ref() }.is_none() {
        set_last_error(ctx, "hegel_unpause_faults: test case pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    }
    match crate::antithesis::unpause_faults() {
        Ok(()) => HEGEL_OK,
        Err(message) => {
            set_last_error(ctx, &format!("hegel_unpause_faults: {message}"));
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Release a state-machine handle from `hegel_new_state_machine`. Safe to
/// call with NULL (a no-op that returns `HEGEL_OK`), and safe at any point
/// in any order relative to freeing the test case or the run. Each handle
/// must be freed exactly once; freeing the same handle twice is undefined
/// behaviour.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_state_machine_free(
    ctx: *mut HegelContext,
    state_machine: *mut HegelStateMachine,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !state_machine.is_null() {
        // SAFETY: `state_machine` came from `hegel_new_state_machine`'s
        // Box::into_raw and is freed exactly once here.
        drop(unsafe { Box::from_raw(state_machine) });
    }
    HEGEL_OK
}

/// Parameters:
/// `p`: Probability of drawing `true`. Must be in `[0.0, 1.0]`; `p = 0.0`
///   always yields `false` and `p = 1.0` always yields `true` without
///   consuming entropy.
/// `forced` / `has_forced`: When `has_forced` is set, the result is
///   forced to `forced`.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_boolean(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    p: f64,
    forced: bool,
    has_forced: bool,
    out_value: *mut bool,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_boolean",
            out_value.is_null(),
            |tc| tc.stream.generate_boolean(p, has_forced.then_some(forced)),
            |v| *out_value = v,
        )
    }
}

/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds. Both required.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_integer(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_value: i64,
    max_value: i64,
    out_value: *mut i64,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_integer",
            out_value.is_null(),
            |tc| {
                let v = tc
                    .stream
                    .generate_integer(&BigInt::from(min_value), &BigInt::from(max_value))?;
                let narrowed = i64::try_from(v).ok();
                Ok(hegel_internal_unwrap!(
                    narrowed,
                    "hegel_generate_integer: drawn value does not fit the requested i64 bounds"
                ))
            },
            |v| *out_value = v,
        )
    }
}

/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds as two's-complement
///   little-endian signed byte buffers. Both required and must be
///   non-empty.
/// `out_value`: Receives the drawn value's two's-complement little-endian
///   bytes. libhegel sign-fills the rest of the buffer up to
///   `out_value_cap`, so reading the whole buffer as a fixed-width integer
///   also yields the drawn value with no sign extension needed.
/// `out_value_len`: Receives the value's minimal length. Passing
///   `out_value_cap >= max(min_value_len, max_value_len)` always succeeds.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
///
/// Use this for bounds outside the `int64_t` range; otherwise prefer
/// `hegel_generate_integer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_integer_big(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_value: *const u8,
    min_value_len: usize,
    max_value: *const u8,
    max_value_len: usize,
    out_value: *mut u8,
    out_value_cap: usize,
    out_value_len: *mut usize,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_generate_integer_big", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    if min_value.is_null() {
        set_last_error(ctx, "hegel_generate_integer_big: min_value pointer is null");
        return HEGEL_E_INVALID_ARG;
    }
    if max_value.is_null() {
        set_last_error(ctx, "hegel_generate_integer_big: max_value pointer is null");
        return HEGEL_E_INVALID_ARG;
    }
    if min_value_len == 0 || max_value_len == 0 {
        set_last_error(
            ctx,
            "hegel_generate_integer_big: bound encodings must not be empty",
        );
        return HEGEL_E_INVALID_ARG;
    }
    if out_value.is_null() || out_value_len.is_null() {
        set_last_error(ctx, "hegel_generate_integer_big: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let min_bytes = unsafe { core::slice::from_raw_parts(min_value, min_value_len) };
    let max_bytes = unsafe { core::slice::from_raw_parts(max_value, max_value_len) };
    let min = BigInt::from_signed_bytes_le(min_bytes);
    let max = BigInt::from_signed_bytes_le(max_bytes);
    match tc.stream.generate_integer(&min, &max) {
        Ok(v) => {
            let bytes = v.to_signed_bytes_le();
            if bytes.len() > out_value_cap {
                set_last_error(
                    ctx,
                    &format!(
                        "hegel_generate_integer_big: out buffer too small \
                         (need {}, have {})",
                        bytes.len(),
                        out_value_cap
                    ),
                );
                return HEGEL_E_INVALID_ARG;
            }
            let fill = if bytes.last().unwrap() & 0x80 != 0 {
                0xFF
            } else {
                0x00
            };
            unsafe {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), out_value, bytes.len());
                core::ptr::write_bytes(
                    out_value.add(bytes.len()),
                    fill,
                    out_value_cap - bytes.len(),
                );
                *out_value_len = bytes.len();
            }
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Parameters:
/// `width`: 32 or 64. 32 bit bounds must be exactly representable as
///   `float`, and finite 32 bit results are exactly representable as
///   `float`.
/// `min_value` / `max_value`: Inclusive bounds. Pass `-INFINITY` /
///   `INFINITY` for unbounded ends.
/// `allow_nan`: NaN is drawn only when this is set.
/// `allow_infinity`: Infinities are drawn only when this is set and the
///   corresponding endpoint is unbounded.
/// `exclude_min` / `exclude_max`: Make the corresponding bound exclusive
///   by stepping it to the next representable value at the requested width.
/// `smallest_nonzero_magnitude`: Nonzero magnitudes below this are never
///   drawn. Must be positive and finite; pass `5e-324` (width 64) or the
///   smallest `float` subnormal (width 32) for no restriction.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_float(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    width: u32,
    min_value: f64,
    max_value: f64,
    allow_nan: bool,
    allow_infinity: bool,
    exclude_min: bool,
    exclude_max: bool,
    smallest_nonzero_magnitude: f64,
    out_value: *mut f64,
) -> hegel_result_t {
    let spec = crate::native::draws::FloatSpec {
        width,
        min_value,
        max_value,
        allow_nan,
        allow_infinity,
        exclude_min,
        exclude_max,
        smallest_nonzero_magnitude,
    };
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_float",
            out_value.is_null(),
            |tc| tc.stream.generate_float(&spec),
            |v| *out_value = v,
        )
    }
}

/// An engine-allocated byte buffer returned by `hegel_generate_bytes`.
///
/// The caller owns the buffer and must release it with
/// `hegel_generate_bytes_result_free` (freeing through any other allocator
/// is undefined behaviour). `data` is never NULL after a successful draw,
/// even for `len == 0`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct hegel_generate_bytes_result_t {
    pub data: *mut u8,
    pub len: usize,
}

/// Parameters:
/// `min_size` / `max_size`: Inclusive length bounds. Pass
///   `HEGEL_MAX_SIZE_DEFAULT` as `max_size` for the default maximum, or
///   `UINT64_MAX` for no upper bound.
/// `out_result`: Receives a libhegel-allocated
///   `{uint8_t *data; size_t len;}` the caller owns. `data` is never NULL
///   after a successful draw. Release with
///   `hegel_generate_bytes_result_free`.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_bytes(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_size: u64,
    max_size: u64,
    out_result: *mut hegel_generate_bytes_result_t,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_bytes",
            out_result.is_null(),
            |tc| {
                let (min_size, max_size) = sized_bounds(min_size, max_size);
                tc.stream.generate_bytes(min_size, max_size)
            },
            |v| {
                let boxed = v.into_boxed_slice();
                let len = boxed.len();
                let data = Box::into_raw(boxed) as *mut u8;
                *out_result = hegel_generate_bytes_result_t { data, len };
            },
        )
    }
}

/// Parameters:
/// `result`: Released and reset to `{NULL, 0}`. Safe to call with NULL or
///   an already-freed (zeroed) struct.
///
/// Returns `HEGEL_OK`.
///
/// Freeing the buffer any other way is undefined behavior.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_bytes_result_free(
    ctx: *mut HegelContext,
    result: *mut hegel_generate_bytes_result_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(result) = (unsafe { result.as_mut() }) else {
        return HEGEL_OK;
    };
    if !result.data.is_null() {
        // SAFETY: `data`/`len` came from `Box::into_raw` on a boxed slice in
        // `hegel_generate_bytes` and are freed exactly once here (the struct
        // is zeroed below, making a second call a no-op).
        unsafe { free_engine_buffer(result.data, result.len) };
    }
    result.data = ptr::null_mut();
    result.len = 0;
    HEGEL_OK
}

/// Specification of a string draw
///
/// Build one with a `hegel_string_generator_*` constructor (text, regex,
/// email, url, domain). Every parameter is validated at construction.
/// A generator is immutable after construction and may be shared freely
/// across test cases and threads. Free it with
/// `hegel_string_generator_free` once no draws will use it again.
pub struct HegelStringGenerator {
    spec: Arc<crate::native::draws::StringSpec>,
}

/// Translate a constructor-time engine error onto `ctx`. Constructors
/// perform no draws, so any error they report is an invalid argument —
/// unless it is a violated internal invariant, which reports as
/// `HEGEL_E_INTERNAL`.
fn translate_construct_error(
    ctx: *mut HegelContext,
    e: crate::native::core::EngineError,
) -> hegel_result_t {
    set_last_error(ctx, &e.to_string());
    match e {
        crate::native::core::EngineError::Internal(_) => HEGEL_E_INTERNAL,
        _ => HEGEL_E_INVALID_ARG,
    }
}

/// Convert a `u64` size argument to `usize`, saturating on 32-bit targets
/// so an oversized request stays "absurdly large" (and fails at draw time
/// like any other unsatisfiable size) instead of silently truncating to a
/// small value.
fn size_arg(v: u64) -> usize {
    usize::try_from(v).unwrap_or(usize::MAX)
}

/// Pass as the `max_size` of `hegel_string_generator_text`,
/// `hegel_generate_bytes` or `hegel_new_collection` when the user gave no
/// maximum for text or bytes, for libhegel to
/// apply its default: 100, or `min_size + 100` when `min_size` is above
/// 100. Distinct from `UINT64_MAX`, which means no upper bound.
///
/// The value is reserved: it is never read as an explicit maximum. A
/// frontend passing a maximum the user gave must pass `UINT64_MAX` for
/// any maximum at or above this one, which no allocation could reach
/// anyway, so that the user's size is not taken for "no maximum given".
pub const HEGEL_MAX_SIZE_DEFAULT: u64 = u64::MAX - 1;

/// The `[min_size, max_size]` bounds of a text or bytes draw, with
/// [`HEGEL_MAX_SIZE_DEFAULT`] resolved to the default maximum.
fn sized_bounds(min_size: u64, max_size: u64) -> (usize, usize) {
    let min_size = size_arg(min_size);
    let max_size = if max_size == HEGEL_MAX_SIZE_DEFAULT {
        crate::native::draws::default_max_size(min_size)
    } else {
        size_arg(max_size)
    };
    (min_size, max_size)
}

unsafe fn optional_utf8_arg(
    ctx: *mut HegelContext,
    fn_name: &str,
    arg_name: &str,
    value: *const hegel_string_t,
) -> Result<Option<String>, hegel_result_t> {
    if value.is_null() {
        return Ok(None);
    }
    match unsafe { (*value).as_str() } {
        Ok(s) => Ok(Some(s.to_string())),
        Err(message) => {
            set_last_error(ctx, &format!("{fn_name}: {arg_name} {message}"));
            Err(HEGEL_E_INVALID_ARG)
        }
    }
}

unsafe fn required_utf8_arg(
    ctx: *mut HegelContext,
    fn_name: &str,
    arg_name: &str,
    value: hegel_string_t,
) -> Result<String, hegel_result_t> {
    match unsafe { value.as_str() } {
        Ok(s) => Ok(s.to_string()),
        Err(message) => {
            set_last_error(ctx, &format!("{fn_name}: {arg_name} {message}"));
            Err(HEGEL_E_INVALID_ARG)
        }
    }
}

unsafe fn optional_utf8_array_arg(
    ctx: *mut HegelContext,
    fn_name: &str,
    arg_name: &str,
    p: *const hegel_string_t,
    len: usize,
) -> Result<Option<Vec<String>>, hegel_result_t> {
    if p.is_null() && len == 0 {
        return Ok(None);
    }
    unsafe { names_from_c_array(ctx, fn_name, arg_name, p, len) }.map(Some)
}

/// Write a constructed handle through `out`, boxing it into a caller-owned
/// one, or report why its construction failed.
unsafe fn write_constructed<T: Send + Sync>(
    ctx: *mut HegelContext,
    out: *mut *mut T,
    built: Result<T, EngineError>,
) -> hegel_result_t {
    match built {
        Ok(value) => {
            unsafe { *out = into_raw_send_sync(value) };
            HEGEL_OK
        }
        Err(e) => translate_construct_error(ctx, e),
    }
}

/// Write a constructed string generator through `out_generator`, boxing it
/// into a caller-owned handle, or report why its construction failed.
unsafe fn write_string_generator(
    ctx: *mut HegelContext,
    out_generator: *mut *mut HegelStringGenerator,
    built: Result<crate::native::draws::StringSpec, EngineError>,
) -> hegel_result_t {
    let built = built.map(|spec| HegelStringGenerator {
        spec: Arc::new(spec),
    });
    unsafe { write_constructed(ctx, out_generator, built) }
}

/// Parameters:
/// `min_size` / `max_size`: Inclusive length bounds, in characters. Pass
///   `HEGEL_MAX_SIZE_DEFAULT` as `max_size` for the default maximum, or
///   `UINT64_MAX` for no upper bound.
/// `codec`: The alphabet's starting range: `"ascii"`, `"latin-1"` /
///   `"iso-8859-1"`, or `"utf-8"` / NULL for Unicode.
/// `min_codepoint` / `max_codepoint`: Intersected with the codec's range.
///   Pass `0` and `UINT32_MAX` for no constraint. Surrogates are always
///   removed.
/// `categories`: Restricts to the union of the named Unicode general
///   categories. NULL means no restriction. A non-NULL empty list means an
///   empty alphabet.
/// `exclude_categories`: Removes the named categories.
/// `include_characters` / `exclude_characters`: UTF-8 strings
///   of individual characters. Characters in
///   `include_characters` are included first, then characters in
///   `exclude_characters` are removed.
///
/// The category constraints follow the Unicode version set with
/// `hegel_set_unicode_version`, read when the generator is built.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for constraints that leave
/// no characters while `max_size > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_string_generator_text(
    ctx: *mut HegelContext,
    min_size: u64,
    max_size: u64,
    codec: *const hegel_string_t,
    min_codepoint: u32,
    max_codepoint: u32,
    categories: *const hegel_string_t,
    categories_len: usize,
    exclude_categories: *const hegel_string_t,
    exclude_categories_len: usize,
    include_characters: hegel_string_t,
    exclude_characters: hegel_string_t,
    out_generator: *mut *mut HegelStringGenerator,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_generator.is_null() {
        set_last_error(ctx, "hegel_string_generator_text: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_generator = ptr::null_mut() };
    const FN: &str = "hegel_string_generator_text";
    let codec = match unsafe { optional_utf8_arg(ctx, FN, "codec", codec) } {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    let categories =
        match unsafe { optional_utf8_array_arg(ctx, FN, "categories", categories, categories_len) }
        {
            Ok(v) => v,
            Err(rc) => return rc,
        };
    let exclude_categories = match unsafe {
        optional_utf8_array_arg(
            ctx,
            FN,
            "exclude_categories",
            exclude_categories,
            exclude_categories_len,
        )
    } {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    let include_characters =
        match unsafe { required_utf8_arg(ctx, FN, "include_characters", include_characters) } {
            Ok(v) => v,
            Err(rc) => return rc,
        };
    let exclude_characters =
        match unsafe { required_utf8_arg(ctx, FN, "exclude_characters", exclude_characters) } {
            Ok(v) => v,
            Err(rc) => return rc,
        };
    let alphabet = crate::native::draws::TextAlphabet {
        codec,
        min_codepoint,
        max_codepoint,
        categories,
        exclude_categories,
        include_characters: Some(include_characters),
        exclude_characters: Some(exclude_characters),
        unicode_version: UnicodeVersion::host(),
    };
    let (min_size, max_size) = sized_bounds(min_size, max_size);
    let built = crate::native::draws::StringSpec::text(&alphabet, min_size, max_size);
    unsafe { write_string_generator(ctx, out_generator, built) }
}

/// Parameters:
/// `pattern`: Borrowed UTF-8 string of
///   the pattern to match, in Python `re` syntax. Length-delimited so the
///   pattern may contain the NUL character, which `re` accepts.
/// `fullmatch`: When true, the whole string must match the pattern.
///   Otherwise, the match may be padded on either side.
/// `alphabet`: Optional (NULL for none). Must be a text generator. Every
///   character of the string, padding included, is one of its characters.
///
/// The pattern's character classes (`\w`, `\d`, `\s`), word boundaries
/// and case-insensitive matching follow the Unicode version set with
/// `hegel_set_unicode_version`, read when the generator is built.
///
/// A string drawn from the generator is recorded as one string choice the
/// pattern constrains, replayed as long as it still matches and shrunk
/// within the pattern.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an invalid string
/// buffer, a pattern that does not parse, or an alphabet that is not a
/// text generator.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_string_generator_regex(
    ctx: *mut HegelContext,
    pattern: hegel_string_t,
    fullmatch: bool,
    alphabet: *const HegelStringGenerator,
    out_generator: *mut *mut HegelStringGenerator,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_generator.is_null() {
        set_last_error(ctx, "hegel_string_generator_regex: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_generator = ptr::null_mut() };
    const FN: &str = "hegel_string_generator_regex";
    let pattern = match unsafe { required_utf8_arg(ctx, FN, "pattern", pattern) } {
        Ok(s) => s,
        Err(rc) => return rc,
    };
    let alphabet_spec = unsafe { alphabet.as_ref() }.map(|g| &*g.spec);
    let built = crate::native::draws::StringSpec::regex(
        &pattern,
        fullmatch,
        alphabet_spec,
        UnicodeVersion::host(),
    );
    unsafe { write_string_generator(ctx, out_generator, built) }
}

/// Returns `HEGEL_OK`. Produces RFC 5321/5322 addresses like
/// `alice@example.com`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_string_generator_email(
    ctx: *mut HegelContext,
    out_generator: *mut *mut HegelStringGenerator,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_generator.is_null() {
        set_last_error(ctx, "hegel_string_generator_email: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_generator = ptr::null_mut() };
    unsafe {
        write_string_generator(
            ctx,
            out_generator,
            Ok(crate::native::draws::StringSpec::email()),
        )
    }
}

/// Returns `HEGEL_OK`. Produces RFC 3986 `http`/`https` URLs.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_string_generator_url(
    ctx: *mut HegelContext,
    out_generator: *mut *mut HegelStringGenerator,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_generator.is_null() {
        set_last_error(ctx, "hegel_string_generator_url: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_generator = ptr::null_mut() };
    unsafe {
        write_string_generator(
            ctx,
            out_generator,
            Ok(crate::native::draws::StringSpec::url()),
        )
    }
}

/// Parameters:
/// `max_length`: Total length of the fully-qualified domain name, in
///   `4..=255`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a `max_length` that
/// leaves no eligible top-level domains.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_string_generator_domain(
    ctx: *mut HegelContext,
    max_length: u64,
    out_generator: *mut *mut HegelStringGenerator,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_generator.is_null() {
        set_last_error(ctx, "hegel_string_generator_domain: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_generator = ptr::null_mut() };
    let built = crate::native::draws::StringSpec::domain(size_arg(max_length));
    unsafe { write_string_generator(ctx, out_generator, built) }
}

/// Parameters:
/// `generator`: The generator to release. Safe to call with NULL.
///
/// Returns `HEGEL_OK`.
///
/// Each generator must be freed exactly once, and only after every draw
/// using it has completed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_string_generator_free(
    ctx: *mut HegelContext,
    generator: *mut HegelStringGenerator,
) -> hegel_result_t {
    clear_last_error(ctx);
    if generator.is_null() {
        return HEGEL_OK;
    }
    // SAFETY: `generator` came from `write_constructed`'s Box::into_raw
    // and is freed exactly once here.
    drop(unsafe { Box::from_raw(generator) });
    HEGEL_OK
}

/// An owned UTF-8 string allocated by libhegel. Only strings explicitly
/// returned with ownership may be released with `hegel_owned_string_free`.
///
/// `data` points to `len` bytes of UTF-8 followed by a NUL terminator.
/// Interior NUL bytes are preserved (the drawn alphabet can include
/// U+0000), so use `len` to read the complete string. The caller owns the
/// buffer and must release it with
/// `hegel_owned_string_free` (freeing through any other allocator
/// is undefined behaviour). `data` is never NULL after a successful draw,
/// even for `len == 0`.
#[allow(non_camel_case_types)]
pub type hegel_owned_string_t = hegel_string_t;

/// Parameters:
/// `generator`: A generator built by one of the constructors above.
/// `out_result`: Receives a libhegel-allocated
///   `hegel_owned_string_t` the caller owns. A NUL terminator follows
///   the `len` bytes. The drawn alphabet can include U+0000, so use `len`
///   to read the complete string. Release with
///   `hegel_owned_string_free`.
///
/// Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_ASSUME` when the
/// draw rejected itself (for example an email exceeding the RFC length
/// cap).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_string(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    generator: *const HegelStringGenerator,
    out_result: *mut hegel_owned_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_generate_string", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let Some(generator) = (unsafe { generator.as_ref() }) else {
        set_last_error(ctx, "hegel_generate_string: generator handle is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_result.is_null() {
        set_last_error(ctx, "hegel_generate_string: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    match tc.stream.generate_string(&generator.spec) {
        Ok(s) => unsafe { write_string_result(out_result, s) },
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Hand `s` to the caller through `out_result` as a libhegel-allocated
/// buffer, to be released with `hegel_owned_string_free`.
unsafe fn write_string_result(
    out_result: *mut hegel_owned_string_t,
    mut s: String,
) -> hegel_result_t {
    let len = s.len();
    s.push('\0');
    let boxed = s.into_bytes().into_boxed_slice();
    let data = Box::into_raw(boxed).cast::<c_char>();
    unsafe { *out_result = hegel_owned_string_t { data, len } };
    HEGEL_OK
}

/// Parameters:
/// `result`: An owned string returned by libhegel, released and reset to
///   `{NULL, 0}`. Safe to call with NULL or an already-freed (zeroed) struct.
///   Borrowed strings must not be passed to this function.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_owned_string_free(
    ctx: *mut HegelContext,
    result: *mut hegel_owned_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(result) = (unsafe { result.as_mut() }) else {
        return HEGEL_OK;
    };
    if !result.data.is_null() {
        // SAFETY: write_string_result allocates len + 1 bytes, including the
        // terminator. The caller returns that allocation exactly once;
        // resetting the struct makes a second call a no-op.
        unsafe { free_engine_buffer(result.data.cast_mut().cast::<u8>(), result.len + 1) };
    }
    result.data = ptr::null();
    result.len = 0;
    HEGEL_OK
}

/// A grammar and its imported files, gathered before compilation.
///
/// Create with `hegel_grammar_builder_new`, then supply each requested file:
///
/// ```c
/// for (size_t i = 0;; i++) {
///     hegel_string_t path;
///     if (hegel_grammar_builder_file(ctx, b, i, &path) == HEGEL_E_NOT_FOUND)
///         break;
///     hegel_grammar_builder_provide(ctx, b, i, &text);  // or NULL
/// }
/// ```
///
/// The list grows as files are provided. Once all are supplied, compile
/// with `hegel_grammar_new` and free with `hegel_grammar_builder_free`.
///
/// Paths: a path is slash-separated and relative, and ends in `.lark`.
/// `%import a.b.X` needs `a/b.lark`. A relative `%import .c.X` in
/// `x/y.lark` needs `x/c.lark`. The root grammar sits at the top level.
/// Every component of a path is a Lark name (`[_a-zA-Z][_a-zA-Z0-9]*`),
/// excluding empty components, `.`, `..`, backslashes and NULs.
///
/// Each path is requested once. Cycles are errors, identified by file path.
///
/// The frontend serves one tree of files, with no search path. A missing
/// file falls back to the bundled grammar at that path (`common.lark`,
/// `lark.lark`, `python.lark` or `unicode.lark`) only when all imports of
/// it are absolute. Relative imports require a frontend file.
pub struct HegelGrammarBuilder {
    files: crate::native::lark::builder::GrammarFiles,
    /// The path of each file, borrowed by
    /// `hegel_grammar_builder_file`.
    paths: Vec<StoredString>,
}

impl HegelGrammarBuilder {
    fn sync_paths(&mut self) {
        while let Some(path) = self.files.path(self.paths.len()) {
            self.paths.push(path.to_string().into());
        }
    }
}

/// Start gathering a grammar written in Lark's syntax (see
/// <https://lark-parser.readthedocs.io/en/stable/grammar.html>) and the
/// files its `%import`s need. See `hegel_grammar_builder_t`.
///
/// Parameters:
/// `text`: The grammar, as a UTF-8 string.
/// `out_builder`: Receives the builder handle.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` for text that is not UTF-8,
/// that does not parse, or whose imports nest too deeply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_builder_new(
    ctx: *mut HegelContext,
    text: hegel_string_t,
    out_builder: *mut *mut HegelGrammarBuilder,
) -> hegel_result_t {
    const FN: &str = "hegel_grammar_builder_new";
    clear_last_error(ctx);
    if out_builder.is_null() {
        set_last_error(ctx, "hegel_grammar_builder_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_builder = ptr::null_mut() };
    let text = match unsafe { required_utf8_arg(ctx, FN, "text", text) } {
        Ok(text) => text,
        Err(rc) => return rc,
    };
    match crate::native::lark::builder::GrammarFiles::new(text) {
        Ok(files) => {
            let mut builder = HegelGrammarBuilder {
                files,
                paths: Vec::new(),
            };
            builder.sync_paths();
            unsafe { *out_builder = into_raw_send_sync(builder) };
            HEGEL_OK
        }
        Err(e) => {
            set_last_error(ctx, &e.message);
            HEGEL_E_INVALID_ARG
        }
    }
}

/// The `index`th file the grammar needs, counting from 0.
///
/// Parameters:
/// `builder`: The builder.
/// `index`: Which file.
/// `out_path`: Receives the file's path (see `hegel_grammar_builder_t`)
///   as a borrowed string. The builder owns it, and it stays valid until
///   the builder is freed.
///
/// Returns `HEGEL_OK`; `HEGEL_E_NOT_FOUND` when `index` is past the end of
/// the list, which grows as files are provided; `HEGEL_E_INVALID_HANDLE`
/// for a NULL builder; `HEGEL_E_INVALID_ARG` for a NULL out parameter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_builder_file(
    ctx: *mut HegelContext,
    builder: *const HegelGrammarBuilder,
    index: usize,
    out_path: *mut hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(builder) = (unsafe { builder.as_ref() }) else {
        set_last_error(ctx, "hegel_grammar_builder_file: builder handle is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_path.is_null() {
        set_last_error(ctx, "hegel_grammar_builder_file: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let Some(path) = builder.paths.get(index) else {
        return HEGEL_E_NOT_FOUND;
    };
    unsafe {
        *out_path = path.string;
    }
    HEGEL_OK
}

/// Supply the `index`th file the grammar needs. The text is copied and
/// parsed, and the files it imports that are not on the list yet join the
/// end of it.
///
/// Parameters:
/// `builder`: The builder.
/// `index`: Which file, as numbered by `hegel_grammar_builder_file`.
/// `text`: UTF-8 file contents, or NULL for a missing file (see
///   `hegel_grammar_builder_t` for fallback rules). A pointer to an empty
///   `hegel_string_t` represents an existing empty file.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_HANDLE` for a NULL builder;
/// `HEGEL_E_INVALID_ARG` for an `index` past the end of the list or of a
/// file already provided, text that is not UTF-8 or does not parse,
/// imports that nest too deeply, a NULL `text` for a path with no bundled
/// grammar or that a relative import names, or text that relatively
/// imports a file the bundled grammar already stood in for. On error the
/// file stays unprovided.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_builder_provide(
    ctx: *mut HegelContext,
    builder: *mut HegelGrammarBuilder,
    index: usize,
    text: *const hegel_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_grammar_builder_provide";
    clear_last_error(ctx);
    let Some(builder) = (unsafe { builder.as_mut() }) else {
        set_last_error(ctx, "hegel_grammar_builder_provide: builder handle is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    let text = match unsafe { optional_utf8_arg(ctx, FN, "text", text) } {
        Ok(text) => text,
        Err(rc) => return rc,
    };
    match builder.files.provide(index, text) {
        Ok(()) => {
            builder.sync_paths();
            HEGEL_OK
        }
        Err(e) => {
            set_last_error(ctx, &e.message);
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Parameters:
/// `builder`: The builder to release. Safe to call with NULL.
///
/// Returns `HEGEL_OK`.
///
/// Each builder must be freed exactly once. The paths
/// `hegel_grammar_builder_file` gave are invalid afterwards; grammars
/// built from it are not affected.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_builder_free(
    ctx: *mut HegelContext,
    builder: *mut HegelGrammarBuilder,
) -> hegel_result_t {
    clear_last_error(ctx);
    if builder.is_null() {
        return HEGEL_OK;
    }
    // SAFETY: `builder` came from `hegel_grammar_builder_new`'s
    // `into_raw_send_sync` and, per the documented contract, is freed
    // exactly once.
    drop(unsafe { Box::from_raw(builder) });
    HEGEL_OK
}

/// A grammar to draw strings of
///
/// Build one with `hegel_grammar_new` from a `hegel_grammar_builder_t`; the
/// grammar is checked and compiled at construction. A grammar is immutable
/// after construction and may be shared freely across test cases and
/// threads. Free it with `hegel_grammar_free` once no draws will use it
/// again.
pub struct HegelGrammar {
    spec: Arc<crate::native::lark::generate::GrammarSpec>,
    /// The explicit terminals' markers, borrowed by
    /// `hegel_grammar_placeholder`.
    placeholders: Vec<(String, StoredString)>,
}

/// Compile a grammar gathered by a `hegel_grammar_builder_t` into a
/// generator of the strings it accepts, drawn with `hegel_generate_grammar`.
///
/// Parameters:
/// `builder`: The grammar and its files, all provided. The builder is
///   only read: the caller still frees it, and can build more grammars
///   from it.
/// `start`: The rule whose strings to generate, or NULL for `start`.
/// `max_size`: The most characters a string may have, or 0 for the default
///   of 8192. Must not be below the shortest string the start rule can
///   produce, nor above 1048576. A placeholder marker counts as no
///   characters: what the caller puts in for it is the caller's to fit,
///   with the `max_size` of `hegel_generate_grammar`.
/// `max_depth`: How deeply rules may nest, or 0 for the default of 200.
///   Must not be below the shallowest nesting the start rule can produce,
///   nor above 500.
/// `alphabet`: Optional (NULL for none). Must be a text generator; every
///   character a terminal's pattern draws is one of its characters, so a
///   character class, wildcard or literal outside it is never drawn.
/// `explicit_names`, `explicit_len`: `explicit_len` terminals whose values
///   the caller supplies. Every terminal the grammar `%declare`s must be
///   named; a terminal with a pattern may be named to override it. Draw
///   strings with these terminals' values filled in through
///   `hegel_grammar_draw_t`; in a string from `hegel_generate_grammar`,
///   each occurrence of such a terminal is a placeholder marker (see
///   `hegel_grammar_placeholder`).
/// `out_grammar`: Receives the grammar handle.
///
/// The terminals' patterns follow the Unicode version set with
/// `hegel_set_unicode_version`, read when the grammar is built, as
/// `hegel_string_generator_regex` patterns do.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_HANDLE` for a NULL builder;
/// `HEGEL_E_INVALID_ARG` with a message describing what is wrong with the
/// grammar or the options: a file not yet provided, an undefined symbol, a
/// rule that can never produce a finite string, a `%declare`d terminal not
/// named in `explicit_names`, or a cap below the smallest string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_new(
    ctx: *mut HegelContext,
    builder: *const HegelGrammarBuilder,
    start: *const hegel_string_t,
    max_size: u64,
    max_depth: u32,
    alphabet: *const HegelStringGenerator,
    explicit_names: *const hegel_string_t,
    explicit_len: usize,
    out_grammar: *mut *mut HegelGrammar,
) -> hegel_result_t {
    use crate::native::lark::generate::{GrammarOptions, from_files};
    const FN: &str = "hegel_grammar_new";
    clear_last_error(ctx);
    if out_grammar.is_null() {
        set_last_error(ctx, "hegel_grammar_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_grammar = ptr::null_mut() };
    let Some(builder) = (unsafe { builder.as_ref() }) else {
        set_last_error(ctx, "hegel_grammar_new: builder handle is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    let defaults = GrammarOptions::default();
    let start = match unsafe { optional_utf8_arg(ctx, FN, "start", start) } {
        Ok(s) => s.unwrap_or(defaults.start),
        Err(rc) => return rc,
    };
    let explicit = match unsafe {
        names_from_c_array(ctx, FN, "explicit_names", explicit_names, explicit_len)
    } {
        Ok(names) => names,
        Err(rc) => return rc,
    };
    let options = GrammarOptions {
        start,
        explicit,
        alphabet: unsafe { alphabet.as_ref() }.map(|g| Arc::clone(&g.spec)),
        max_size: if max_size == 0 {
            defaults.max_size
        } else {
            max_size
        },
        max_depth: if max_depth == 0 {
            defaults.max_depth
        } else {
            max_depth
        },
    };
    match from_files(&builder.files, options) {
        Ok(spec) => {
            let placeholders = spec
                .placeholders()
                .iter()
                .map(|(name, marker)| (name.clone(), marker.to_string().into()))
                .collect();
            unsafe {
                *out_grammar = into_raw_send_sync(HegelGrammar {
                    spec: Arc::new(spec),
                    placeholders,
                })
            };
            HEGEL_OK
        }
        Err(e) => {
            set_last_error(ctx, &e.message);
            HEGEL_E_INVALID_ARG
        }
    }
}

/// Parameters:
/// `grammar`: The grammar to release. Safe to call with NULL.
///
/// Returns `HEGEL_OK`.
///
/// Each grammar must be freed exactly once, and only after every draw
/// using it has completed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_free(
    ctx: *mut HegelContext,
    grammar: *mut HegelGrammar,
) -> hegel_result_t {
    clear_last_error(ctx);
    if grammar.is_null() {
        return HEGEL_OK;
    }
    // SAFETY: `grammar` came from `hegel_grammar_new`'s `into_raw_send_sync`
    // and, per the documented contract, is freed exactly once.
    drop(unsafe { Box::from_raw(grammar) });
    HEGEL_OK
}

/// The marker standing for each value of the explicit terminal `name` in
/// the strings `hegel_generate_grammar` draws of `grammar`:
/// `<<EXPLICIT_<name>_<noise>>>`, with `<noise>` fixed hexadecimal, for
/// the caller to replace, in order, with values of its own.
///
/// Parameters:
/// `grammar`: A grammar built by `hegel_grammar_new`.
/// `name`: The terminal's name, as given in `explicit_names`.
/// `out_marker`: Receives a string the grammar owns, valid
///   until the grammar is freed.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_HANDLE` for a NULL grammar;
/// `HEGEL_E_INVALID_ARG` for a malformed `name` or NULL `out_marker`, a `name` that
/// is not valid UTF-8, or one that is not an explicit terminal of the
/// grammar.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_placeholder(
    ctx: *mut HegelContext,
    grammar: *const HegelGrammar,
    name: hegel_string_t,
    out_marker: *mut hegel_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_grammar_placeholder";
    clear_last_error(ctx);
    let Some(grammar) = (unsafe { grammar.as_ref() }) else {
        set_last_error(ctx, "hegel_grammar_placeholder: grammar handle is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_marker.is_null() {
        set_last_error(ctx, "hegel_grammar_placeholder: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let name = match unsafe { required_utf8_arg(ctx, FN, "name", name) } {
        Ok(s) => s,
        Err(rc) => return rc,
    };
    let Some((_, marker)) = grammar.placeholders.iter().find(|(n, _)| *n == name) else {
        set_last_error(
            ctx,
            &format!(
                "hegel_grammar_placeholder: '{name}' is not an explicit terminal of the grammar"
            ),
        );
        return HEGEL_E_INVALID_ARG;
    };
    unsafe { *out_marker = marker.string };
    HEGEL_OK
}

/// Draw a string of a grammar: a string the grammar's start rule accepts,
/// aiming at a length drawn up to the size cap, as many as 8192
/// characters by default, with each explicit terminal standing as its
/// placeholder marker (see `hegel_grammar_placeholder`). To have the
/// markers replaced by values the caller draws, use
/// `hegel_grammar_draw_t` instead. The string is
/// one choice of the test case, holding the string itself: a replay
/// checks a stored string by parsing it (one the grammar does not derive
/// is replaced by the grammar's simplest string), and the shrinker edits
/// it through its derivation.
///
/// Parameters:
/// `grammar`: A grammar built by `hegel_grammar_new`.
/// `max_size`: A cap on this draw's characters, placeholder markers
///   counting as none, or 0 for the grammar's own cap. One below the
///   grammar's smallest string, or above its cap, is read as that.
/// `out_result`: Receives a libhegel-allocated UTF-8 buffer with a trailing
///   NUL outside its reported length. Release with
///   `hegel_owned_string_free`.
///
/// Returns `HEGEL_OK`, `HEGEL_E_STOP_TEST`, or `HEGEL_E_ASSUME`, which
/// rejects the test case, when the draw could not produce a string that
/// lexes back as the grammar's tokens within the work a draw is allowed,
/// or when a replayed string is over this draw's `max_size`. Returns
/// `HEGEL_E_INVALID_ARG` when no string of the grammar can be generated
/// at all (none fits the size cap or the work limit, or lexes back as
/// its tokens; the context's last error says which rule), and
/// `HEGEL_E_INVALID_HANDLE` or `HEGEL_E_INVALID_ARG` for a null handle
/// or out parameter.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_grammar(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    grammar: *const HegelGrammar,
    max_size: u64,
    out_result: *mut hegel_owned_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_generate_grammar", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let Some(grammar) = (unsafe { grammar.as_ref() }) else {
        set_last_error(ctx, "hegel_generate_grammar: grammar handle is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_result.is_null() {
        set_last_error(ctx, "hegel_generate_grammar: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    match tc
        .stream
        .generate_grammar(&grammar.spec, (max_size != 0).then_some(max_size))
    {
        Ok(s) => unsafe { write_string_result(out_result, s) },
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Opaque handle to one draw of a grammar string whose explicit terminals
/// take values the caller draws: libhegel draws the string, and the
/// caller supplies a value for each occurrence of an explicit terminal,
/// which libhegel splices in where the terminal's placeholder marker
/// stood.
///
/// Create one with `hegel_grammar_draw_new` for each string to draw, then
/// loop:
///
/// ```c
/// size_t terminal;
/// hegel_result_t rc;
/// while ((rc = hegel_grammar_draw_next(ctx, tc, draw, &terminal)) == HEGEL_OK) {
///     // draw a value for explicit_names[terminal] from tc
///     hegel_grammar_draw_provide(ctx, draw, value);
/// }
/// if (rc == HEGEL_E_NOT_FOUND)
///     hegel_grammar_draw_result(ctx, draw, &string);
/// hegel_grammar_draw_free(ctx, draw);
/// ```
///
/// The values count toward the draw's size cap like the grammar's own
/// characters. When they push the string over it, libhegel discards the
/// attempt and draws the string again, with less of the cap for the
/// grammar's own text, and `hegel_grammar_draw_next` asks for values for
/// the new string's terminals from the start. After `HEGEL_FILTER_ATTEMPTS`
/// attempts that do not fit, it rejects the test case. The values are
/// beyond the lexing checks libhegel makes on the rest of the string: it
/// is the caller's part to draw values that read as the terminal where
/// they land.
///
/// A draw belongs to the choice stream of the test-case handle it is
/// first advanced with: `hegel_grammar_draw_next` accepts that handle and
/// any handle sharing its stream (such as a block handle from
/// `hegel_test_case_block`), and returns `HEGEL_E_INVALID_ARG` for a
/// handle on another stream, such as a clone from `hegel_test_case_clone`
/// or a handle for a later test case, so start a new draw for each test
/// case. Draw each value it asks for from that same test case too.
///
/// A draw handle may be used by at most one thread at a time. Concurrent
/// calls on it return `HEGEL_E_CONCURRENT_USE`.
///
/// The handle keeps what it needs of the grammar alive, so the grammar
/// may be freed first. Free the handle with `hegel_grammar_draw_free`
/// exactly once.
pub struct HegelGrammarDraw {
    state: Mutex<GrammarDrawState>,
}

struct GrammarDrawState {
    draw: crate::native::lark::grammar_draw::GrammarDraw,
    /// The stream of the test-case handle the draw was first advanced
    /// with. Held weakly so that its address stays unique while the draw
    /// lives, without keeping the stream itself alive.
    stream: Option<alloc::sync::Weak<dyn DataSource + Send + Sync>>,
}

impl HegelGrammarDraw {
    fn lock(
        &self,
        ctx: *mut HegelContext,
        fn_name: &str,
    ) -> Result<MutexGuard<'_, GrammarDrawState>, hegel_result_t> {
        self.state.try_lock().ok_or_else(|| {
            set_last_error(
                ctx,
                &format!("{fn_name}: grammar draw handle is in use on another thread"),
            );
            HEGEL_E_CONCURRENT_USE
        })
    }
}

unsafe fn grammar_draw_ref<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    draw: *const HegelGrammarDraw,
) -> Result<&'a HegelGrammarDraw, hegel_result_t> {
    match unsafe { draw.as_ref() } {
        Some(d) => Ok(d),
        None => {
            set_last_error(ctx, &format!("{fn_name}: grammar draw handle is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Start a draw of a string of `grammar` whose explicit terminals take
/// values the caller supplies. See `hegel_grammar_draw_t`. Nothing is
/// drawn until `hegel_grammar_draw_next`.
///
/// Parameters:
/// `grammar`: A grammar built by `hegel_grammar_new`. The draw does not
///   need it to stay alive.
/// `max_size`: The most characters the string may have, the values the
///   caller supplies included, or 0 for the grammar's own cap. As in
///   `hegel_generate_grammar`, one below the grammar's smallest string,
///   or above its cap, is read as that.
/// `out_draw`: Receives a caller-owned handle. Release it with
///   `hegel_grammar_draw_free`.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_HANDLE` when `grammar` is NULL;
/// or `HEGEL_E_INVALID_ARG` when `out_draw` is NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_draw_new(
    ctx: *mut HegelContext,
    grammar: *const HegelGrammar,
    max_size: u64,
    out_draw: *mut *mut HegelGrammarDraw,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(grammar) = (unsafe { grammar.as_ref() }) else {
        set_last_error(ctx, "hegel_grammar_draw_new: grammar handle is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_draw.is_null() {
        set_last_error(ctx, "hegel_grammar_draw_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let state =
        crate::native::lark::grammar_draw::GrammarDraw::new(Arc::clone(&grammar.spec), max_size);
    unsafe {
        *out_draw = into_raw_send_sync(HegelGrammarDraw {
            state: Mutex::new(GrammarDrawState {
                draw: state,
                stream: None,
            }),
        })
    };
    HEGEL_OK
}

/// Advance a grammar draw to the next explicit terminal that needs a
/// value, drawing the string from `tc` when an attempt starts. `tc` must
/// be the test case every earlier call on this draw was given.
///
/// Parameters:
/// `out_terminal`: Receives, on `HEGEL_OK`, the index in the
///   `explicit_names` given to `hegel_grammar_new` of the terminal whose
///   value is due. Supply it with `hegel_grammar_draw_provide` before
///   calling this again.
///
/// Returns `HEGEL_OK` when a value is due; `HEGEL_E_NOT_FOUND` when no
/// terminal is left and the string is complete (read it with
/// `hegel_grammar_draw_result`); `HEGEL_E_ASSUME` when the values
/// overflowed the size cap `HEGEL_FILTER_ATTEMPTS` times in a row, or the
/// grammar draw itself rejected the test case (see
/// `hegel_generate_grammar`), and the test case has been concluded
/// invalid; `HEGEL_E_STOP_TEST`; `HEGEL_E_INVALID_ARG` when a value is
/// still due or `tc` is not on the stream of the handle the draw was
/// first advanced with;
/// or `HEGEL_E_CONCURRENT_USE` when `tc` or `draw` is in use on another
/// thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_draw_next(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    draw: *mut HegelGrammarDraw,
    out_terminal: *mut usize,
) -> hegel_result_t {
    const FN: &str = "hegel_grammar_draw_next";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let draw = match unsafe { grammar_draw_ref(ctx, FN, draw) } {
        Ok(d) => d,
        Err(rc) => return rc,
    };
    if out_terminal.is_null() {
        set_last_error(ctx, "hegel_grammar_draw_next: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let mut state = match draw.lock(ctx, FN) {
        Ok(s) => s,
        Err(rc) => return rc,
    };
    let stream = Arc::downgrade(&tc.stream);
    match &state.stream {
        None => state.stream = Some(stream),
        Some(bound) if bound.ptr_eq(&stream) => {}
        Some(_) => {
            set_last_error(
                ctx,
                "hegel_grammar_draw_next: the draw belongs to another test-case \
                 handle: start a new draw for each test case",
            );
            return HEGEL_E_INVALID_ARG;
        }
    }
    match tc.stream.grammar_draw_next(&mut state.draw) {
        Ok(Some(terminal)) => {
            unsafe { *out_terminal = terminal };
            HEGEL_OK
        }
        Ok(None) => HEGEL_E_NOT_FOUND,
        Err(DataSourceError::InvalidArgument(message)) => {
            set_last_error(ctx, &format!("{FN}: {message}"));
            HEGEL_E_INVALID_ARG
        }
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Supply the value of the explicit terminal `hegel_grammar_draw_next`
/// asked for. The value is copied.
///
/// Parameters:
/// `value`: The terminal's value, as UTF-8.
///
/// Returns `HEGEL_OK`; `HEGEL_E_INVALID_ARG` for a value that is not
/// valid UTF-8 or when no value is due; or `HEGEL_E_CONCURRENT_USE` when
/// `draw` is in use on another thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_draw_provide(
    ctx: *mut HegelContext,
    draw: *mut HegelGrammarDraw,
    value: hegel_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_grammar_draw_provide";
    clear_last_error(ctx);
    let draw = match unsafe { grammar_draw_ref(ctx, FN, draw) } {
        Ok(d) => d,
        Err(rc) => return rc,
    };
    let value = match unsafe { required_utf8_arg(ctx, FN, "value", value) } {
        Ok(v) => v,
        Err(rc) => return rc,
    };
    let mut state = match draw.lock(ctx, FN) {
        Ok(s) => s,
        Err(rc) => return rc,
    };
    match state.draw.provide(&value) {
        Ok(()) => HEGEL_OK,
        Err(message) => {
            set_last_error(ctx, &format!("{FN}: {message}"));
            HEGEL_E_INVALID_ARG
        }
    }
}

/// The string a grammar draw produced, once `hegel_grammar_draw_next` has
/// returned `HEGEL_E_NOT_FOUND`: the grammar's string with each explicit
/// terminal's placeholder marker replaced by the value supplied for it.
///
/// Parameters:
/// `out_result`: Receives a libhegel-allocated UTF-8 buffer with a
///   trailing NUL outside its reported length. Release with
///   `hegel_owned_string_free`.
///
/// Returns `HEGEL_OK`; `HEGEL_E_NOT_COMPLETE` when the string is not
/// complete yet; or `HEGEL_E_CONCURRENT_USE` when `draw` is in use on
/// another thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_draw_result(
    ctx: *mut HegelContext,
    draw: *const HegelGrammarDraw,
    out_result: *mut hegel_owned_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_grammar_draw_result";
    clear_last_error(ctx);
    let draw = match unsafe { grammar_draw_ref(ctx, FN, draw) } {
        Ok(d) => d,
        Err(rc) => return rc,
    };
    if out_result.is_null() {
        set_last_error(ctx, "hegel_grammar_draw_result: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let state = match draw.lock(ctx, FN) {
        Ok(s) => s,
        Err(rc) => return rc,
    };
    match state.draw.result() {
        Some(text) => unsafe { write_string_result(out_result, text.to_string()) },
        None => {
            set_last_error(
                ctx,
                "hegel_grammar_draw_result: the string is not complete: call \
                 hegel_grammar_draw_next until it returns HEGEL_E_NOT_FOUND",
            );
            HEGEL_E_NOT_COMPLETE
        }
    }
}

/// Parameters:
/// `draw`: The grammar draw to release. Safe to call with NULL.
///
/// Returns `HEGEL_OK`.
///
/// Each draw handle must be freed exactly once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_grammar_draw_free(
    ctx: *mut HegelContext,
    draw: *mut HegelGrammarDraw,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !draw.is_null() {
        // SAFETY: `draw` came from `hegel_grammar_draw_new`'s
        // `into_raw_send_sync` and, per the documented contract, is freed
        // exactly once.
        drop(unsafe { Box::from_raw(draw) });
    }
    HEGEL_OK
}

/// A drawn proleptic Gregorian calendar date: `year` in
/// `[-999999, 999999]` (bounded by the range passed to
/// `hegel_generate_date`), `month` in `[1, 12]`, `day` in
/// `[1, days-in-month]`.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_date_t {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

/// A drawn time of day: `hour` in `[0, 23]`, `minute` and `second` in
/// `[0, 59]`, `nanosecond` in `[0, 999999999]`.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_time_t {
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub nanosecond: u32,
}

/// A drawn naive datetime (a date plus a time of day, no timezone).
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_datetime_t {
    pub date: hegel_date_t,
    pub time: hegel_time_t,
}

fn rust_date(d: &hegel_date_t) -> crate::native::draws::special::Date {
    crate::native::draws::special::Date {
        year: d.year,
        month: d.month,
        day: d.day,
    }
}

fn rust_time(t: &hegel_time_t) -> crate::native::draws::special::Time {
    crate::native::draws::special::Time {
        hour: t.hour,
        minute: t.minute,
        second: t.second,
        nanosecond: t.nanosecond,
    }
}

fn rust_datetime(dt: &hegel_datetime_t) -> crate::native::draws::special::DateTime {
    crate::native::draws::special::DateTime {
        date: rust_date(&dt.date),
        time: rust_time(&dt.time),
    }
}

fn c_date(d: crate::native::draws::special::Date) -> hegel_date_t {
    hegel_date_t {
        year: d.year,
        month: d.month,
        day: d.day,
    }
}

fn c_time(t: crate::native::draws::special::Time) -> hegel_time_t {
    hegel_time_t {
        hour: t.hour,
        minute: t.minute,
        second: t.second,
        nanosecond: t.nanosecond,
    }
}

/// The unit the time part of a drawn time, datetime, zoned datetime,
/// timestamp or duration is counted in.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_precision_t {
    HEGEL_PRECISION_NANOSECONDS = 0,
    HEGEL_PRECISION_MICROSECONDS = 1,
    HEGEL_PRECISION_MILLISECONDS = 2,
    HEGEL_PRECISION_SECONDS = 3,
    HEGEL_PRECISION_MINUTES = 4,
    HEGEL_PRECISION_HOURS = 5,
}

/// The precision the `hegel_precision_t` value `precision` names, or an
/// argument error prefixed with the reporting function's name.
fn rust_precision(
    fn_name: &str,
    precision: u32,
) -> Result<crate::native::draws::special::Precision, EngineError> {
    precision_of(precision).map_err(|e| named(fn_name, e))
}

fn precision_of(precision: u32) -> Result<crate::native::draws::special::Precision, EngineError> {
    use crate::native::draws::special::Precision;
    use hegel_precision_t as c;
    Ok(match precision {
        x if x == c::HEGEL_PRECISION_NANOSECONDS as u32 => Precision::Nanoseconds,
        x if x == c::HEGEL_PRECISION_MICROSECONDS as u32 => Precision::Microseconds,
        x if x == c::HEGEL_PRECISION_MILLISECONDS as u32 => Precision::Milliseconds,
        x if x == c::HEGEL_PRECISION_SECONDS as u32 => Precision::Seconds,
        x if x == c::HEGEL_PRECISION_MINUTES as u32 => Precision::Minutes,
        x if x == c::HEGEL_PRECISION_HOURS as u32 => Precision::Hours,
        _ => {
            return Err(EngineError::InvalidArgument(format!(
                "unknown precision {precision}"
            )));
        }
    })
}

/// The weekday and month masks of a date draw
///
/// Build one with `hegel_date_options_new`, whose defaults allow every
/// weekday and every month, change it with the `hegel_date_options_set_*`
/// setters and free it with `hegel_date_options_free`. Options may be
/// drawn from by any number of test cases and threads once configured;
/// each setter call requires exclusive access.
pub struct HegelDateOptions {
    options: crate::native::draws::special::DateOptions,
}

/// Create date options allowing every weekday and every month.
///
/// On success writes a caller-owned handle into `*out_options` (release
/// with `hegel_date_options_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_options`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_date_options_new(
    ctx: *mut HegelContext,
    out_options: *mut *mut HegelDateOptions,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_options.is_null() {
        set_last_error(ctx, "hegel_date_options_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let options = Box::new(HegelDateOptions {
        options: crate::native::draws::special::DateOptions::default(),
    });
    unsafe { *out_options = Box::into_raw(options) };
    HEGEL_OK
}

/// Free options previously returned by `hegel_date_options_new`. Safe to
/// call with NULL (a no-op that returns `HEGEL_OK`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_date_options_free(
    ctx: *mut HegelContext,
    options: *mut HegelDateOptions,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !options.is_null() {
        drop(unsafe { Box::from_raw(options) });
    }
    HEGEL_OK
}

/// `e` with the name of the C function reporting it in front of an
/// argument error's message.
fn named(fn_name: &str, mut e: EngineError) -> EngineError {
    if let EngineError::InvalidArgument(message) = &mut e {
        *message = format!("{fn_name}: {message}");
    }
    e
}

/// Shared body of the `hegel_validate_*` functions: clear the error
/// channel, run `check` and report the argument error it finds.
fn validate_arguments(
    ctx: *mut HegelContext,
    check: impl FnOnce() -> Result<(), EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    match check() {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, e),
    }
}

/// Shared prologue of the `hegel_date_options_set_*` setters: resolve the
/// handle and apply `set`, which leaves the options as they were when it
/// rejects its argument, reported as `HEGEL_E_INVALID_ARG`.
unsafe fn date_options_set(
    ctx: *mut HegelContext,
    fn_name: &str,
    options: *mut HegelDateOptions,
    set: impl FnOnce(&mut crate::native::draws::special::DateOptions) -> Result<(), EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(handle) = (unsafe { options.as_mut() }) else {
        set_last_error(ctx, &format!("{fn_name}: options pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    match set(&mut handle.options) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, named(fn_name, e)),
    }
}

/// Restrict the draw to the weekdays in `mask`.
///
/// Parameters:
/// `mask`: A bit set with bit 0 for Monday through bit 6 for Sunday, at
///   least one bit set and none above bit 6. (A zone rule's
///   `hegel_zone_rule_date_t.weekday` counts differently, from 0 for
///   Sunday, as the tz database does.)
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `options`, or
/// `HEGEL_E_INVALID_ARG` for an empty or out-of-range mask.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_date_options_set_weekdays(
    ctx: *mut HegelContext,
    options: *mut HegelDateOptions,
    mask: u32,
) -> hegel_result_t {
    unsafe {
        date_options_set(ctx, "hegel_date_options_set_weekdays", options, |o| {
            o.set_weekdays(mask)
        })
    }
}

/// Restrict the draw to the months in `mask`.
///
/// Parameters:
/// `mask`: A bit set with bit 0 for January through bit 11 for December,
///   at least one bit set and none above bit 11.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `options`, or
/// `HEGEL_E_INVALID_ARG` for an empty or out-of-range mask.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_date_options_set_months(
    ctx: *mut HegelContext,
    options: *mut HegelDateOptions,
    mask: u32,
) -> hegel_result_t {
    unsafe {
        date_options_set(ctx, "hegel_date_options_set_months", options, |o| {
            o.set_months(mask)
        })
    }
}

/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds, as proleptic Gregorian
///   dates with `year` in `[-999999, 999999]`. Pass `{1, 1, 1}` and
///   `{9999, 12, 31}` for the full range.
/// `options`: Weekday and month masks built by `hegel_date_options_new`,
///   or NULL for every weekday and month. A drawn day outside the masks
///   is moved to the nearest allowed day inside the bounds (toward
///   2000-01-01 on a tie) rather than rejected.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
/// when no date in the bounds falls on an allowed weekday and month.
///
/// Shrinks toward 2000-01-01 or the nearest bound when that is out of
/// range, or the nearest allowed day to either. One draw in twenty on
/// average targets an interesting date in the bounds: a bound, the
/// nearest leap day or year boundary, the epoch, the 32-bit and 64-bit
/// boundaries, the Gregorian cutover, the century rules or a library's
/// edge.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_date(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_value: hegel_date_t,
    max_value: hegel_date_t,
    options: *const HegelDateOptions,
    out_value: *mut hegel_date_t,
) -> hegel_result_t {
    let options = unsafe { options.as_ref() }
        .map(|o| o.options)
        .unwrap_or_default();
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_date",
            out_value.is_null(),
            |tc| {
                tc.stream
                    .generate_date(rust_date(&min_value), rust_date(&max_value), &options)
            },
            |d| *out_value = c_date(d),
        )
    }
}

/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds. Pass all-zeros and
///   `{23, 59, 59, 999999999}` for the full day.
/// `precision`: A `hegel_precision_t` value; the drawn time is a whole
///   number of these units.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
/// for an unknown precision or bounds holding no value at it.
///
/// Shrinks toward `min_value`, the representable time closest to
/// midnight at the precision. One draw in twenty on average targets an
/// interesting time in the bounds: a bound, midnight, noon, the last
/// second, the hours and half-hours transitions use or a fractional
/// second of a common precision.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_time(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_value: hegel_time_t,
    max_value: hegel_time_t,
    precision: u32,
    out_value: *mut hegel_time_t,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_time",
            out_value.is_null(),
            |tc| {
                let precision = rust_precision("hegel_generate_time", precision)
                    .map_err(|e| DataSourceError::InvalidArgument(e.to_string()))?;
                tc.stream
                    .generate_time(rust_time(&min_value), rust_time(&max_value), precision)
            },
            |t| *out_value = c_time(t),
        )
    }
}

/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds on a naive datetime (no
///   timezone).
/// `precision`: A `hegel_precision_t` value; the drawn time of day is a
///   whole number of these units.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
/// for an unknown precision or bounds holding no value at it.
///
/// Shrinks toward 2000-01-01T00:00:00 or the nearest bound when that is out
/// of range, targeting the same dates and times as `hegel_generate_date`
/// and `hegel_generate_time`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_datetime(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_value: hegel_datetime_t,
    max_value: hegel_datetime_t,
    precision: u32,
    out_value: *mut hegel_datetime_t,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_datetime",
            out_value.is_null(),
            |tc| {
                let precision = rust_precision("hegel_generate_datetime", precision)
                    .map_err(|e| DataSourceError::InvalidArgument(e.to_string()))?;
                tc.stream.generate_datetime(
                    rust_datetime(&min_value),
                    rust_datetime(&max_value),
                    precision,
                )
            },
            |dt| {
                *out_value = hegel_datetime_t {
                    date: c_date(dt.date),
                    time: c_time(dt.time),
                }
            },
        )
    }
}

/// Check the arguments of a `hegel_generate_date` call without drawing,
/// so that a frontend can report a bad generator where it is built
/// rather than at its first draw.
///
/// Parameters:
/// `min_value` / `max_value` / `options`: As for `hegel_generate_date`;
///   `options` may be NULL.
///
/// Returns `HEGEL_OK` when `hegel_generate_date` accepts these arguments,
/// and otherwise `HEGEL_E_INVALID_ARG` with the message that draw would
/// report: for a bound that is not a valid date, for inverted bounds, and
/// for bounds in which no date falls on an allowed weekday and month.
///
/// This and the other `hegel_validate_*` functions make the checks their
/// draws make and no others, record nothing and need no test case.
/// Calling one is optional: the draw checks its arguments either way.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_validate_date(
    ctx: *mut HegelContext,
    min_value: hegel_date_t,
    max_value: hegel_date_t,
    options: *const HegelDateOptions,
) -> hegel_result_t {
    let options = unsafe { options.as_ref() }
        .map(|o| o.options)
        .unwrap_or_default();
    validate_arguments(ctx, || {
        crate::native::draws::special::date_bounds(
            &rust_date(&min_value),
            &rust_date(&max_value),
            &options,
        )?;
        Ok(())
    })
}

/// Check the arguments of a `hegel_generate_time` call without drawing;
/// see `hegel_validate_date`.
///
/// Parameters:
/// `min_value` / `max_value` / `precision`: As for `hegel_generate_time`.
///
/// Returns `HEGEL_OK` when `hegel_generate_time` accepts these arguments,
/// and otherwise `HEGEL_E_INVALID_ARG` with the message that draw would
/// report: for a bound that is not a valid time, for inverted bounds, for
/// an unknown precision (reported under this function's name) and for
/// bounds holding no value at the precision.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_validate_time(
    ctx: *mut HegelContext,
    min_value: hegel_time_t,
    max_value: hegel_time_t,
    precision: u32,
) -> hegel_result_t {
    validate_arguments(ctx, || {
        let precision = rust_precision("hegel_validate_time", precision)?;
        crate::native::draws::special::time_bounds(
            &rust_time(&min_value),
            &rust_time(&max_value),
            precision,
        )?;
        Ok(())
    })
}

/// Check the arguments of a `hegel_generate_datetime` call without
/// drawing; see `hegel_validate_date`.
///
/// Parameters:
/// `min_value` / `max_value` / `precision`: As for
///   `hegel_generate_datetime`.
///
/// Returns `HEGEL_OK` when `hegel_generate_datetime` accepts these
/// arguments, and otherwise `HEGEL_E_INVALID_ARG` with the message that
/// draw would report: for a bound whose date or time is not valid, for
/// inverted bounds, for an unknown precision (reported under this
/// function's name) and for bounds holding no value at the precision.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_validate_datetime(
    ctx: *mut HegelContext,
    min_value: hegel_datetime_t,
    max_value: hegel_datetime_t,
    precision: u32,
) -> hegel_result_t {
    validate_arguments(ctx, || {
        let precision = rust_precision("hegel_validate_datetime", precision)?;
        crate::native::draws::special::datetime_bounds(
            &rust_datetime(&min_value),
            &rust_datetime(&max_value),
            precision,
        )?;
        Ok(())
    })
}

/// Parameters:
/// `version` / `has_version`: When `has_version` is set, the RFC 4122
///   version nibble is forced to `version` (0..=15, conventionally 1..=5)
///   and the variant nibble to the RFC 4122 variant. Without a version the
///   128 bits are uniform, except that the nil UUID is never produced.
/// `out_bytes`: Receives 16 big-endian bytes.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_uuid(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    version: u8,
    has_version: bool,
    out_bytes: *mut u8,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_uuid",
            out_bytes.is_null(),
            |tc| tc.stream.generate_uuid(has_version.then_some(version)),
            |bytes| core::ptr::copy_nonoverlapping(bytes.as_ptr(), out_bytes, 16),
        )
    }
}

/// Parameters:
/// `out_bytes`: Receives the address's 4 network-order bytes.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_ipv4(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    out_bytes: *mut u8,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_ipv4",
            out_bytes.is_null(),
            |tc| tc.stream.generate_ipv4(),
            |a| {
                let octets = a.octets();
                core::ptr::copy_nonoverlapping(octets.as_ptr(), out_bytes, 4);
            },
        )
    }
}

/// Parameters:
/// `out_bytes`: Receives the address's 16 network-order bytes.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_ipv6(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    out_bytes: *mut u8,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_ipv6",
            out_bytes.is_null(),
            |tc| tc.stream.generate_ipv6(),
            |a| {
                let octets = a.octets();
                core::ptr::copy_nonoverlapping(octets.as_ptr(), out_bytes, 16);
            },
        )
    }
}

/// Parameters:
/// `value`: A numeric observation. Must be finite. Higher is "more
///   interesting." libhegel biases later test cases toward inputs that
///   produced higher observations under the same label.
/// `label`: A present UTF-8 string. Each label may be recorded at most
///   once per test case.
///
/// Returns `HEGEL_OK`.
///
/// Has no effect unless `HEGEL_PHASE_TARGET` is enabled.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_target(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    value: f64,
    label: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, "hegel_target", tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let label = match unsafe { label.as_str() } {
        Ok(s) => s,
        Err(_) => {
            set_last_error(ctx, "hegel_target: label is not valid UTF-8");
            return HEGEL_E_INVALID_ARG;
        }
    };
    match tc.stream.target_observation(value, label) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// Supply frontend-owned data for the current test case's observation.
/// `arguments` is a JSON object mapping argument or draw names to values.
/// Call before marking the case complete. Each call replaces the arguments
/// previously supplied for this case. When the case is not observed,
/// returns success without parsing `arguments`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_set_observation_data(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    arguments: hegel_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_test_case_set_observation_data";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let Some(case) = tc.family.output.observation.as_ref() else {
        return HEGEL_OK;
    };
    let Some(arguments) = (unsafe { arguments.as_str() })
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(s).ok())
    else {
        set_last_error(ctx, "observation arguments must be a JSON object");
        return HEGEL_E_INVALID_ARG;
    };
    case.lock().arguments = arguments;
    HEGEL_OK
}

/// Supply frontend fields for the current observation. See `hegel_test_case_wants_observation`.
/// Supply `sys.argv` as the host's ordered array of argument strings,
/// including empty arguments. It defaults to an empty array. Supply the
/// frontend import time in seconds as `imported_at`. It defaults to the
/// timestamp of the first observation that needs the fallback, shared across runs.
///
/// `representation`, `status_reason`, and `status_reason_location` are
/// strings. `timing` maps labels to nonnegative seconds. Use `generate:<name>`
/// for a draw and `execute:test` for time spent in the test body.
/// `predicates` maps labels to objects with unsigned `satisfied` and
/// `unsatisfied` counts. `backend` is a JSON object.
/// Call before marking the case complete. Each successful call replaces the
/// previous metadata. Unknown fields are rejected. The engine skips parsing
/// metadata for unobserved cases.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_set_observation_metadata(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    metadata: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) =
        match unsafe { tc_guard(ctx, "hegel_test_case_set_observation_metadata", tc) } {
            Ok(pair) => pair,
            Err(rc) => return rc,
        };
    let Some(case) = tc.family.output.observation.as_ref() else {
        return HEGEL_OK;
    };
    let Some(frontend) = (unsafe { metadata.as_str() })
        .ok()
        .filter(|s| s.trim_start().starts_with('{'))
        .and_then(|s| serde_json::from_str::<observability::FrontendObservationData>(s).ok())
        .filter(|frontend| frontend.timing.values().all(|&seconds| seconds >= 0.0))
    else {
        set_last_error(ctx, "invalid observation metadata");
        return HEGEL_E_INVALID_ARG;
    };
    case.lock().frontend = frontend;
    HEGEL_OK
}

/// Record an event for the current test case, for the end-of-run
/// statistics report: the report shows, per label, the fraction of
/// generation-phase test cases in which the label was recorded at least
/// once. The report prints only when the `show_statistics` setting is on
/// (`hegel_settings_set_show_statistics`); without it events cost almost
/// nothing and report nothing.
///
/// Parameters:
/// `label`: A present UTF-8 string.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` on a null / non-UTF-8
/// label.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_event(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    label: hegel_string_t,
) -> hegel_result_t {
    unsafe { event_observation(ctx, tc, "hegel_event", label, None) }
}

/// Record a numeric observation under `label` for the current test case,
/// for the end-of-run statistics report: the report shows, per label, a
/// summary of the observed distribution (count, min, median, mean, p90,
/// max) over generation-phase test cases. The report prints only when the
/// `show_statistics` setting is on
/// (`hegel_settings_set_show_statistics`); without it observations cost
/// almost nothing and report nothing.
///
/// Parameters:
/// `value`: The observation. Must be finite.
/// `label`: A present UTF-8 string. Unlike `hegel_target`, a label may be
///   observed any number of times per test case.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` on a null / non-UTF-8
/// label or a non-finite value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_event_value(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    value: f64,
    label: hegel_string_t,
) -> hegel_result_t {
    unsafe { event_observation(ctx, tc, "hegel_event_value", label, Some(value)) }
}

/// Shared body of `hegel_event` and `hegel_event_value`.
unsafe fn event_observation(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    fn_name: &str,
    label: hegel_string_t,
    value: Option<f64>,
) -> hegel_result_t {
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, fn_name, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let label = match unsafe { label.as_str() } {
        Ok(s) => s,
        Err(_) => {
            set_last_error(ctx, &format!("{fn_name}: label is not valid UTF-8"));
            return HEGEL_E_INVALID_ARG;
        }
    };
    match tc.stream.event_observation(label, value) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_ds_error(ctx, e),
    }
}

/// A pretty-printer document.
///
/// Built from three primitives: `hegel_printer_text` emits unbreakable text,
/// `hegel_printer_breakable` marks a point that renders as a separator if the
/// enclosing group fits on one line and as a newline plus indentation if it
/// does not, and `hegel_printer_begin_group` / `hegel_printer_end_group`
/// delimit the groups those decisions are made over. Breaking is
/// all-or-nothing per group, decided outermost groups first. The engine only
/// provides the layout machinery; what gets printed — and in which language's
/// syntax — is entirely the client's choice. A client that can only format a
/// value flat — with its language's default debug formatter — hands the
/// result to `hegel_printer_reflow`, which recovers the bracket structure
/// and emits it through those same primitives.
///
/// Two facilities support printing values *while generating them*:
/// `hegel_printer_deferred` opens a hole whose content is written later
/// (while the test body runs) and spliced in by `hegel_printer_resolve`, and
/// `hegel_printer_begin_speculative` buffers output that a rejected draw
/// (a filter retry, a failed assumption) can retract.
///
/// Create a standalone document with `hegel_printer_new`, or fetch a handle
/// onto a test-case handle's region of the family document with
/// `hegel_test_case_printer`.
///
/// # Ownership and concurrency
///
/// A printer handle addresses one *region* of a document — the document
/// body for a root handle, or a hole for a handle from
/// `hegel_printer_deferred`. Handles follow the test-case handles' model: a
/// handle may move between threads, but belongs to one thread at a time —
/// concurrent operations on the *same* handle return
/// `HEGEL_E_CONCURRENT_USE`. To print from several threads, give each
/// thread its own region: `hegel_printer_deferred` opens a hole at the
/// handle's current position, and content written into it from any thread,
/// on any schedule, renders at that anchor point — so concurrent output is
/// deterministic, and two handles never interleave within one region.
///
/// Every handle — including those returned by `hegel_printer_deferred` —
/// must be released with `hegel_printer_free`.
pub struct HegelPrinter {
    inner: Arc<Mutex<Printer>>,
    target: PrinterTarget,
    /// Whether some thread is mid-operation on this handle. Handles are
    /// single-owner — see the concurrent-use contract on the struct docs —
    /// and this flag is how a second thread caught racing the same handle
    /// gets `HEGEL_E_CONCURRENT_USE` instead of silently interleaving.
    busy: AtomicBool,
    /// Where worker line prefixes come from for a handle fetched from a
    /// test-case handle (and the deferred handles opened from it); `None`
    /// for a standalone document.
    attribution: Option<Arc<Attribution>>,
    /// The test case whose document this handle writes into; `None` for a
    /// standalone document. The engine prints a test case's document, so it
    /// cannot be read back through the handle.
    family: Option<Arc<FamilyShared>>,
}

impl Drop for HegelPrinter {
    fn drop(&mut self) {
        if let PrinterTarget::Slot(slot) = self.target {
            self.inner.lock().release(slot);
        }
    }
}

impl HegelPrinter {
    /// After an operation that may have finished a line of a test case's
    /// main output, send on what can no longer change.
    fn flush_output(&self) {
        if let (Some(family), PrinterTarget::Main) = (&self.family, self.target) {
            family.flush_output();
        }
    }

    /// Refuse to read a test case's document back (`FN` names the caller).
    fn readable(&self, ctx: *mut HegelContext, func: &str) -> Result<(), hegel_result_t> {
        if self.family.is_some() {
            set_last_error(
                ctx,
                &format!(
                    "{func}: a test case's document is printed by the engine and cannot \
                     be read back"
                ),
            );
            return Err(HEGEL_E_INVALID_ARG);
        }
        Ok(())
    }

    /// Run a content-recording operation on this handle's target, first
    /// stamping the line it starts with the worker prefix when the handle
    /// is attributed and the target is at a line start.
    fn record(
        &self,
        op: impl FnOnce(&mut Printer, PrinterTarget) -> Result<(), PrinterError>,
    ) -> Result<(), PrinterError> {
        let mut printer = self.inner.lock();
        if let Some(attribution) = &self.attribution {
            if printer.at_line_start(self.target) {
                if let Some(prefix) = attribution.line_prefix() {
                    printer.line_prefix(self.target, &prefix)?;
                }
            }
        }
        op(&mut printer, self.target)
    }
}

/// The line width a printer document is laid out to when the client does not
/// set one: the width of a lazily-created family document, of an options
/// handle whose `hegel_printer_options_set_max_width` was never called, and
/// of a construction call passed NULL options.
const DEFAULT_PRINTER_MAX_WIDTH: u64 = 79;

/// Options for constructing a pretty-printer document.
///
/// Construct with `hegel_printer_options_new`, configure via the
/// `hegel_printer_options_set_*` functions, pass to `hegel_printer_new` /
/// `hegel_test_case_printer`, and free with `hegel_printer_options_free`.
/// Every option has a default, and a NULL options pointer means "all
/// defaults", so callers that are happy with the defaults never construct
/// one. New options are added as new setters, never by changing existing
/// signatures.
///
/// An options handle only parameterizes construction: it is read during the
/// construction call and may be freed (or reconfigured and reused)
/// immediately afterwards.
pub struct HegelPrinterOptions {
    max_width: Option<u64>,
}

impl HegelPrinterOptions {
    /// The width to lay documents out to: the configured value, or the
    /// default. `options` is the (possibly NULL-derived) reference a
    /// construction call received.
    fn resolve_max_width(options: Option<&HegelPrinterOptions>) -> u64 {
        options
            .and_then(|o| o.max_width)
            .unwrap_or(DEFAULT_PRINTER_MAX_WIDTH)
    }
}

/// Create a printer-options handle with every option at its default
/// (`max_width` 79).
///
/// On success writes a caller-owned handle into `*out_options` (release with
/// `hegel_printer_options_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_options`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_options_new(
    ctx: *mut HegelContext,
    out_options: *mut *mut HegelPrinterOptions,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_options.is_null() {
        set_last_error(ctx, "hegel_printer_options_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let options = Box::into_raw(Box::new(HegelPrinterOptions { max_width: None }));
    unsafe { *out_options = options };
    HEGEL_OK
}

/// Free an options handle previously returned by `hegel_printer_options_new`.
/// Safe to call with NULL (a no-op that returns `HEGEL_OK`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_options_free(
    ctx: *mut HegelContext,
    options: *mut HegelPrinterOptions,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !options.is_null() {
        drop(unsafe { Box::from_raw(options) });
    }
    HEGEL_OK
}

/// Set the line width documents constructed with these options are laid out
/// to: lines stay within `max_width` characters where the group structure
/// allows it. The default is 79.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `options` and
/// `HEGEL_E_INVALID_ARG` for a `max_width` of 0 (a document cannot lay
/// anything out inside zero columns).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_options_set_max_width(
    ctx: *mut HegelContext,
    options: *mut HegelPrinterOptions,
    max_width: u64,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_options_set_max_width";
    let Some(options) = (unsafe { options.as_mut() }) else {
        set_last_error(ctx, &format!("{FN}: options pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    if max_width == 0 {
        set_last_error(ctx, &format!("{FN}: max_width must be positive"));
        return HEGEL_E_INVALID_ARG;
    }
    options.max_width = Some(max_width);
    HEGEL_OK
}

/// Resolve a printer handle pointer, reporting NULL as
/// `HEGEL_E_INVALID_HANDLE`.
unsafe fn printer_arg<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    printer: *const HegelPrinter,
) -> Result<&'a HegelPrinter, hegel_result_t> {
    match unsafe { printer.as_ref() } {
        Some(p) => Ok(p),
        None => {
            set_last_error(ctx, &format!("{fn_name}: printer handle is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// One thread's exclusive claim on a printer handle for the duration of a
/// call, released on drop. Mirrors the test-case handles' concurrent-use
/// detection.
struct PrinterBusyGuard<'a>(&'a AtomicBool);

impl Drop for PrinterBusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Resolve a printer handle for an operation, claiming it for the calling
/// thread: `HEGEL_E_INVALID_HANDLE` for a NULL pointer, and
/// `HEGEL_E_CONCURRENT_USE` — with a diagnostic — if another thread is
/// mid-operation on the same handle (each handle may be driven by at most
/// one thread at a time; clone a region per thread instead).
unsafe fn printer_guard<'a>(
    ctx: *mut HegelContext,
    fn_name: &str,
    printer: *const HegelPrinter,
) -> Result<(&'a HegelPrinter, PrinterBusyGuard<'a>), hegel_result_t> {
    let handle = unsafe { printer_arg(ctx, fn_name, printer) }?;
    if handle
        .busy
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        set_last_error(
            ctx,
            &format!("{fn_name}: printer handle is in use by another thread"),
        );
        return Err(HEGEL_E_CONCURRENT_USE);
    }
    Ok((handle, PrinterBusyGuard(&handle.busy)))
}

/// Translate a printer-core error onto `ctx`. Every printer error reports
/// API misuse. A dead slot is a handle in an invalid *state* — the handle
/// itself has expired — so it maps to `HEGEL_E_INVALID_HANDLE`, matching how
/// the rest of the ABI classifies handle-state errors; everything else
/// (unbalanced groups, resolve with nothing outstanding, …) describes the
/// call and maps to `HEGEL_E_INVALID_ARG`.
fn translate_printer_error(
    ctx: *mut HegelContext,
    fn_name: &str,
    e: PrinterError,
) -> hegel_result_t {
    set_last_error(ctx, &format!("{fn_name}: {e}"));
    match e {
        PrinterError::DeadSlot => HEGEL_E_INVALID_HANDLE,
        _ => HEGEL_E_INVALID_ARG,
    }
}

/// Read a required length-delimited UTF-8 text argument for a printer call.
/// The text must not contain newlines — line structure is expressed through
/// `hegel_printer_hard_break` and breakable points so the printer's column
/// accounting stays correct.
unsafe fn printer_text_arg(
    ctx: *mut HegelContext,
    fn_name: &str,
    arg_name: &str,
    value: hegel_string_t,
) -> Result<String, hegel_result_t> {
    let text = unsafe { required_utf8_arg(ctx, fn_name, arg_name, value) }?;
    if text.contains('\n') {
        set_last_error(
            ctx,
            &format!("{fn_name}: {arg_name} must not contain newlines"),
        );
        return Err(HEGEL_E_INVALID_ARG);
    }
    Ok(text)
}

/// Create a standalone pretty-printer document laid out per `options`
/// (NULL for all defaults; see `hegel_printer_options_t`).
///
/// On success writes a caller-owned handle into `*out_printer` (release with
/// `hegel_printer_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_printer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_new(
    ctx: *mut HegelContext,
    options: *const HegelPrinterOptions,
    out_printer: *mut *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_printer.is_null() {
        set_last_error(ctx, "hegel_printer_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let max_width = HegelPrinterOptions::resolve_max_width(unsafe { options.as_ref() });
    let handle = HegelPrinter {
        inner: Arc::new(Mutex::new(Printer::new(size_arg(max_width)))),
        target: PrinterTarget::Main,
        busy: AtomicBool::new(false),
        attribution: None,
        family: None,
    };
    unsafe { *out_printer = into_raw_send_sync(handle) };
    HEGEL_OK
}

/// Release a printer handle (from `hegel_printer_new`,
/// `hegel_printer_deferred`, or `hegel_test_case_printer`). Safe to call
/// with NULL (a no-op that returns `HEGEL_OK`). Freeing a handle never
/// discards document content — a deferred slot's content stays spliced in —
/// it only releases this reference to the shared document.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_free(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    if printer.is_null() {
        return HEGEL_OK;
    }
    // SAFETY: `printer` came from `into_raw_send_sync` in a printer
    // constructor and is freed exactly once here.
    drop(unsafe { Box::from_raw(printer) });
    HEGEL_OK
}

/// Emit the UTF-8 string `text` only if the innermost group open at
/// this point renders broken; a group that fits on one line renders nothing
/// here. The text never counts toward width (measurement uses the flat
/// form, which is empty).
///
/// This is how a layout expresses text that only the multi-line form needs
/// — e.g. Go's mandatory trailing comma before a composite literal's
/// closing brace: emit each element, then
/// `hegel_printer_if_break(",")` and an empty `hegel_printer_breakable`
/// before the `hegel_printer_end_group` that closes the literal.
///
/// The text must not contain newlines. Errors as `hegel_printer_text`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_if_break(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    text: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_if_break";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let text = match unsafe { printer_text_arg(ctx, FN, "text", text) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    match handle.record(|printer, target| printer.if_break(target, &text)) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Emit the UTF-8 string `text` as literal, unbreakable text.
///
/// The text must not contain newlines: express line structure with
/// `hegel_printer_hard_break` (or breakable points) so column accounting
/// stays correct. Returns `HEGEL_E_INVALID_HANDLE` — with a diagnostic in
/// `hegel_context_last_error` — for a NULL `printer` or a handle whose
/// deferred slot is already dead, and `HEGEL_E_INVALID_ARG` for non-UTF-8
/// or newline-containing text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_text(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    text: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_text";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let text = match unsafe { printer_text_arg(ctx, FN, "text", text) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    match handle.record(|printer, target| printer.text(target, &text)) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Emit a potential break point: renders as the given separator if the
/// enclosing group fits on one line, and as a newline plus the current
/// indentation if the group breaks.
///
/// `sep` follows the same rules as `hegel_printer_text` (UTF-8, no
/// newlines), and errors are reported the same way.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_breakable(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    sep: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_breakable";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let sep = match unsafe { printer_text_arg(ctx, FN, "sep", sep) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    match handle.inner.lock().breakable(handle.target, &sep) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Attach a comment to the line currently being written: the text is
/// emitted verbatim at the end of that line, every group open at this
/// position is forced to break — a comment poisons the rest of its line, so
/// nothing else may share it — and the text contributes nothing to width
/// accounting. A comment-forced group also breaks before its closing text,
/// so a trailing delimiter is not annotated by a comment on the group's last
/// element.
///
/// The engine stores the text verbatim: pass the full rendered form of the
/// comment, in the comment syntax of the language being printed (e.g.
/// `"  // like this"` or `"  (* like this *)"`), including any separating
/// whitespace.
///
/// `text` follows the same rules as `hegel_printer_text` (UTF-8, no
/// newlines), and errors are reported the same way.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_comment(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    text: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_comment";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let text = match unsafe { printer_text_arg(ctx, FN, "text", text) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    match handle.inner.lock().comment(handle.target, &text) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Emit an unconditional newline followed by the current indentation.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a handle whose
/// deferred slot is already dead.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_hard_break(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_hard_break";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let result = handle.inner.lock().hard_break(handle.target);
    match result {
        Ok(()) => {
            handle.flush_output();
            HEGEL_OK
        }
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Open a group: emit `open` (same rules as `hegel_printer_text`), then
/// increase the indentation applied by subsequent break points by `indent`.
/// Whether to break is decided per group — a group either fits on the
/// current line or every one of its break points becomes a newline.
///
/// Errors as `hegel_printer_text`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_begin_group(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    indent: u64,
    open: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_begin_group";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let open = match unsafe { printer_text_arg(ctx, FN, "open", open) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    match handle.record(|printer, target| printer.begin_group(target, size_arg(indent), &open)) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Close the innermost group: undo the indentation its
/// `hegel_printer_begin_group` added, then emit `close` (same rules as
/// `hegel_printer_text`).
///
/// Errors as `hegel_printer_text`; closing with no group open is
/// `HEGEL_E_INVALID_ARG` (reported by `hegel_printer_resolve` instead when
/// the unbalanced close was recorded into a deferred session).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_end_group(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    close: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_end_group";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let close = match unsafe { printer_text_arg(ctx, FN, "close", close) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    match handle.record(|printer, target| printer.end_group(target, &close)) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Adjust the indentation applied by subsequent break points by `delta`
/// (may be negative to undo an earlier shift).
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a handle whose
/// deferred slot is already dead.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_shift_indent(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    delta: i64,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_shift_indent";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let delta = isize::try_from(delta.clamp(isize::MIN as i64, isize::MAX as i64)).unwrap();
    match handle.inner.lock().shift_indent(handle.target, delta) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Options for `hegel_printer_reflow`.
///
/// Construct with `hegel_reflow_options_new` and free with
/// `hegel_reflow_options_free`. There are no settable options yet; the
/// handle exists so that reflow calls have somewhere to take them when they
/// arrive, without changing any signature. Every option will have a
/// default, and a NULL options pointer means "all defaults".
pub struct HegelReflowOptions {
    inner: ReflowOptions,
}

/// Create a reflow-options handle with every option at its default.
///
/// On success writes a caller-owned handle into `*out_options` (release with
/// `hegel_reflow_options_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_options`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_reflow_options_new(
    ctx: *mut HegelContext,
    out_options: *mut *mut HegelReflowOptions,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_options.is_null() {
        set_last_error(ctx, "hegel_reflow_options_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let options = Box::into_raw(Box::new(HegelReflowOptions {
        inner: ReflowOptions::default(),
    }));
    unsafe { *out_options = options };
    HEGEL_OK
}

/// Free an options handle previously returned by `hegel_reflow_options_new`.
/// Safe to call with NULL (a no-op that returns `HEGEL_OK`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_reflow_options_free(
    ctx: *mut HegelContext,
    options: *mut HegelReflowOptions,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !options.is_null() {
        drop(unsafe { Box::from_raw(options) });
    }
    HEGEL_OK
}

/// Re-emit a one-line debug representation — the UTF-8 string `text`
/// — through the printer's groups and break points, so a value the client
/// can only format flat (Rust's `{:?}`, Go's `%#v`, Python's `repr`,
/// JavaScript's `util.inspect`, Java's `toString`, …) wraps like one printed
/// structurally.
///
/// The representation is parsed with a language-agnostic grammar: items
/// separated by `, ` or `; ` inside `(…)`, `[…]` and `{…}` groups, with
/// quoted literals (`"…"`, `'…'`, backslash escapes) kept whole and any text
/// glued to an open delimiter (`Some(`, `main.Point{`, `Point {`) treated as
/// the group's prefix. Delimiter text is preserved verbatim, so a
/// representation that fits on one line renders exactly as passed. Each
/// group lays out inline when it fits and one item per line when it does
/// not: a group whose open delimiter is followed by a space (`Point { x: 1 }`,
/// `{ a: 1 }`) in block style, indented four columns, and any other group
/// aligned just past its open delimiter. Text that does not parse as that
/// grammar (a hand-written formatter can produce anything), or that nests
/// more than 64 groups deep, is emitted verbatim; unlike `hegel_printer_text`
/// this call accepts newlines, honoring each as a hard break.
///
/// `options` may be NULL for defaults (see `hegel_reflow_options_t`).
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a handle whose
/// deferred slot is already dead, and `HEGEL_E_INVALID_ARG` for non-UTF-8
/// text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_reflow(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    options: *const HegelReflowOptions,
    text: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_reflow";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let text = match unsafe { required_utf8_arg(ctx, FN, "text", text) } {
        Ok(text) => text,
        Err(rc) => return rc,
    };
    let default_options = ReflowOptions::default();
    let options = match unsafe { options.as_ref() } {
        Some(options) => &options.inner,
        None => &default_options,
    };
    match handle.record(|printer, target| reflow(printer, target, &text, options)) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Open a deferred hole at the handle's current position and write a
/// caller-owned handle for it into `*out_printer` (release with
/// `hegel_printer_free`).
///
/// Content written through the returned handle — at any later point, e.g.
/// while the test body runs — is spliced in at the hole's position when
/// `hegel_printer_resolve` runs on the document's root handle, with
/// line-breaking behaving exactly as if it had been printed inline. After
/// resolve the slot is dead and writes to it return
/// `HEGEL_E_INVALID_HANDLE`; use `hegel_printer_is_live` to probe. Holes
/// nest: calling this on a deferred handle opens a hole inside that slot.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a dead slot
/// handle and `HEGEL_E_INVALID_ARG` for a NULL `out_printer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_deferred(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    out_printer: *mut *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_deferred";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    if out_printer.is_null() {
        set_last_error(ctx, "hegel_printer_deferred: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_printer = ptr::null_mut() };
    match handle.inner.lock().deferred(handle.target) {
        Ok(slot) => {
            let child = HegelPrinter {
                inner: Arc::clone(&handle.inner),
                target: PrinterTarget::Slot(slot),
                busy: AtomicBool::new(false),
                attribution: handle.attribution.clone(),
                family: handle.family.clone(),
            };
            unsafe { *out_printer = into_raw_send_sync(child) };
            HEGEL_OK
        }
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Open a speculative region on this handle: subsequent writes through it
/// buffer until `hegel_printer_commit_speculative` emits them or
/// `hegel_printer_abort_speculative` discards them. Regions nest. This is
/// how draw-time printing survives rejection: print each attempt inside a
/// region, commit on acceptance, abort on rejection.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a dead slot
/// handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_begin_speculative(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_begin_speculative";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    match handle.inner.lock().begin_speculative(handle.target) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Close the innermost speculative region on this handle, keeping its
/// content.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a dead slot
/// handle and `HEGEL_E_INVALID_ARG` — with a diagnostic — when no region is
/// open.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_commit_speculative(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_commit_speculative";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let result = handle.inner.lock().commit_speculative(handle.target);
    match result {
        Ok(()) => {
            handle.flush_output();
            HEGEL_OK
        }
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Close the innermost speculative region on this handle, discarding its
/// content. Deferred slots opened inside the region die with it.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` or a dead slot
/// handle and `HEGEL_E_INVALID_ARG` — with a diagnostic — when no region is
/// open.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_abort_speculative(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_abort_speculative";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let result = handle.inner.lock().abort_speculative(handle.target);
    match result {
        Ok(()) => {
            handle.flush_output();
            HEGEL_OK
        }
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Splice every deferred hole's content in at its position and seal the
/// document. Must be called on the document's root handle (from
/// `hegel_printer_new` / `hegel_test_case_printer`). Sealing ends all
/// writing: every slot dies, a speculative region still open on any target —
/// a straggler thread caught mid-draw — is aborted (uncommitted content was
/// never part of the document), and every later write on any handle reports
/// `HEGEL_E_INVALID_HANDLE` like any other dead region, so a straggler's
/// late writes are harmless to tolerate.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer`, and
/// `HEGEL_E_INVALID_ARG` — with a diagnostic — when called on a deferred
/// handle, with no deferred session outstanding, or when a recorded
/// `hegel_printer_end_group` turns out to be unbalanced at replay.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_resolve(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_resolve";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    if let Err(rc) = handle.readable(ctx, FN) {
        return rc;
    }
    if handle.target != PrinterTarget::Main {
        set_last_error(ctx, "hegel_printer_resolve: not the document's root handle");
        return HEGEL_E_INVALID_ARG;
    }
    match handle.inner.lock().resolve() {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Write whether this handle can still be written to into `*out_live`:
/// `true` for a root handle, and for a deferred handle whose session has not
/// yet been resolved or aborted.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer` and
/// `HEGEL_E_INVALID_ARG` for a NULL `out_live`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_is_live(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    out_live: *mut bool,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_is_live";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    if out_live.is_null() {
        set_last_error(ctx, "hegel_printer_is_live: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let live = match handle.target {
        PrinterTarget::Main => handle.inner.lock().main_is_live(),
        PrinterTarget::Slot(slot) => handle.inner.lock().slot_is_live(slot),
    };
    unsafe { *out_live = live };
    HEGEL_OK
}

/// An engine-allocated string buffer returned by `hegel_printer_value`.
///
/// `data` points to `len` bytes of UTF-8 followed by a NUL terminator.
/// Interior NUL bytes are preserved, so use `len` to read the complete
/// string. The caller owns the buffer and must release it with
/// `hegel_printer_value_result_free` (freeing through any other allocator is
/// undefined behaviour). `data` is never NULL after a successful call, even
/// for `len == 0`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct hegel_printer_value_result_t {
    pub data: *mut c_char,
    pub len: usize,
}

/// Read everything printed to the document, flushing pending break points.
/// Must be called on the document's root handle. Reading seals the document
/// exactly like `hegel_printer_resolve` does: open speculative regions on
/// any target are aborted and every later write on any handle reports
/// `HEGEL_E_INVALID_HANDLE`. Reading again is fine and returns the same
/// document.
///
/// On success fills `*out_result` with an engine-allocated UTF-8 buffer the
/// caller owns (release with `hegel_printer_value_result_free`) and returns
/// `HEGEL_OK`. Returns `HEGEL_E_INVALID_HANDLE` for a NULL `printer`, and
/// `HEGEL_E_INVALID_ARG` — with a diagnostic — for a NULL `out_result`, a
/// deferred handle, or an unresolved deferred session (call
/// `hegel_printer_resolve` first).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_value(
    ctx: *mut HegelContext,
    printer: *mut HegelPrinter,
    out_result: *mut hegel_printer_value_result_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_printer_value";
    let (handle, _guard) = match unsafe { printer_guard(ctx, FN, printer) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    if out_result.is_null() {
        set_last_error(ctx, "hegel_printer_value: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    if let Err(rc) = handle.readable(ctx, FN) {
        return rc;
    }
    if handle.target != PrinterTarget::Main {
        set_last_error(ctx, "hegel_printer_value: not the document's root handle");
        return HEGEL_E_INVALID_ARG;
    }
    match handle.inner.lock().value() {
        Ok(s) => {
            let len = s.len();
            let mut bytes = s.as_bytes().to_vec();
            bytes.push(0);
            let boxed = bytes.into_boxed_slice();
            let data = Box::into_raw(boxed).cast::<c_char>();
            unsafe { *out_result = hegel_printer_value_result_t { data, len } };
            HEGEL_OK
        }
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Release a buffer returned by `hegel_printer_value` and reset the struct
/// to `{NULL, 0}`. Safe to call with a NULL `result` or an already-freed
/// (zeroed) struct — both are no-ops that return `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_printer_value_result_free(
    ctx: *mut HegelContext,
    result: *mut hegel_printer_value_result_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(result) = (unsafe { result.as_mut() }) else {
        return HEGEL_OK;
    };
    if !result.data.is_null() {
        // SAFETY: hegel_printer_value allocates len + 1 bytes, including the
        // terminator. The caller returns that allocation exactly once;
        // resetting the struct makes a second call a no-op.
        unsafe { free_engine_buffer(result.data.cast::<u8>(), result.len + 1) };
    }
    result.data = ptr::null_mut();
    result.len = 0;
    HEGEL_OK
}

/// Fetch a handle onto this test-case handle's *print region* of the family
/// document, writing a caller-owned handle into `*out_printer` (release
/// with `hegel_printer_free`; the document itself lives as long as any
/// handle or the family).
///
/// The family document exists from the family's creation. Each test-case
/// handle owns one region of it: the root handle's region is the document
/// body, and a `hegel_test_case_clone` handle's region is a hole opened in
/// its parent's region at the moment the clone was made. Regions make
/// concurrent printing deterministic: a clone's output appears at its
/// anchor point — where the clone was created — however the threads that
/// produced it were scheduled, and two handles never interleave within one
/// region. The engine prints the document, wherever
/// `hegel_test_case_wants_output` says it goes, as it becomes final; it
/// cannot be read back through the handle (`hegel_printer_resolve` and
/// `hegel_printer_value` refuse), and completing the test case seals it.
///
/// `options` may be NULL for defaults (see `hegel_printer_options_t`). The
/// first call that explicitly configures `max_width` fixes the document's
/// width; later calls may restate it, but a *different* explicit width is
/// an error — the width of the shared document cannot be two things.
/// Content printed before the width is configured (`hegel_note` never
/// configures it) renders at the configured width. The engine prints each
/// part of the document as soon as nothing can change it any more, and
/// once it has printed any, the width is fixed: configuring a different one
/// is an error too.
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `tc` and
/// `HEGEL_E_INVALID_ARG` — with a diagnostic — for a NULL `out_printer` or a
/// width conflict.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_test_case_printer(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    options: *const HegelPrinterOptions,
    out_printer: *mut *mut HegelPrinter,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(tc) = (unsafe { tc.as_ref() }) else {
        set_last_error(ctx, "hegel_test_case_printer: test case pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_printer.is_null() {
        set_last_error(ctx, "hegel_test_case_printer: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let options = unsafe { options.as_ref() };
    let inner = Arc::clone(&tc.family.printer);
    let mut printer = inner.lock();
    if let Some(requested) = options.and_then(|o| o.max_width) {
        let width = size_arg(requested);
        let actual = printer.max_width();
        let configured = tc.family.printer_width_configured.load(Ordering::Acquire);
        if (configured && actual != width) || printer.set_max_width(width).is_err() {
            set_last_error(
                ctx,
                &format!(
                    "hegel_test_case_printer: the family's document is laid out to \
                     max_width {actual} and cannot change to {requested}"
                ),
            );
            return HEGEL_E_INVALID_ARG;
        }
        tc.family
            .printer_width_configured
            .store(true, Ordering::Release);
    }
    share_target(&mut printer, tc.print_target);
    drop(printer);
    let handle = HegelPrinter {
        inner,
        target: tc.print_target,
        busy: AtomicBool::new(false),
        attribution: Some(Arc::new(Attribution {
            worker: Arc::clone(&tc.worker),
            started: tc.family.started,
        })),
        family: Some(Arc::clone(&tc.family)),
    };
    unsafe { *out_printer = into_raw_send_sync(handle) };
    HEGEL_OK
}

/// Append the UTF-8 string `text` to this test-case
/// handle's print region (see `hegel_test_case_printer` for the region
/// model). Each `\n`-separated line of the note becomes its own output
/// line, so notes may contain newlines. Notes and drawn values from *one
/// handle* appear in the order they were appended; a clone's notes appear
/// in the clone's region.
///
/// A note appended while a speculative region is open on the handle's
/// region — the client is mid-way through printing a drawn value, and the
/// note comes from inside that value's generation — is held back rather
/// than spliced into the value's line, and appended once the outermost
/// region closes, whether it is committed or aborted. Held notes are lost
/// if the document is read first (the writer was a straggler).
///
/// Notes never configure the document's width; they render at whatever
/// width ends up configured (default 79).
///
/// Returns `HEGEL_E_INVALID_HANDLE` for a NULL `tc` or a handle whose
/// region is dead (the document was already read), and
/// `HEGEL_E_INVALID_ARG` — with a diagnostic — for invalid string buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_note(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    text: hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_note";
    let Some(tc) = (unsafe { tc.as_ref() }) else {
        set_last_error(ctx, "hegel_note: test case pointer is null");
        return HEGEL_E_INVALID_HANDLE;
    };
    let text = match unsafe { required_utf8_arg(ctx, FN, "text", text) } {
        Ok(text) => text,
        Err(rc) => return rc,
    };
    let attribution = Attribution {
        worker: Arc::clone(&tc.worker),
        started: tc.family.started,
    };
    let prefix = attribution.line_prefix();
    let result = tc
        .family
        .printer
        .lock()
        .note(tc.print_target, &text, prefix.as_deref());
    match result {
        Ok(()) => {
            if let Some(case) = &tc.family.output.observation {
                case.lock().notes.push(text.to_string());
            }
            if tc.print_target == PrinterTarget::Main {
                tc.family.flush_output();
            }
            HEGEL_OK
        }
        Err(e) => translate_printer_error(ctx, FN, e),
    }
}

/// Parameters:
/// `status`: A `hegel_status_t` value describing how the test case ended.
/// `origin`: Identifies the bug. libhegel groups failures by their origin:
///   two failures with identical origins are the same bug and get shrunk
///   together, and each new origin is a new bug. Pass a stable value, such
///   as the location of the failing assertion. Required for
///   `HEGEL_STATUS_INTERESTING`; NULL otherwise.
/// `summary`: The failure in one line, without newlines: the error's type
///   and message, a message spanning several lines cut at its first line and
///   followed by ` …`. Include the location in the user's test when it is
///   known, for example leading with it as a compiler diagnostic does:
///   `tests/baseline.rs:16:5: x too big: 331`. Printed after the test case's
///   output in a verbose run. Required for `HEGEL_STATUS_INTERESTING` when
///   `hegel_test_case_wants_output` is true; may be NULL otherwise.
/// `detail`: The complete diagnostic as the frontend's language would print
///   the error on its own — message included, stack trace or backtrace where
///   there is one. Standalone: the engine never prints it together with
///   `summary`. Printed after the test case's output at debug verbosity and
///   kept for the failure report (`hegel_failure_diagnostic`). Required for
///   `HEGEL_STATUS_INTERESTING` when `hegel_test_case_wants_detail` is true;
///   may be NULL otherwise. A frontend with nothing beyond the summary
///   passes the error's full message.
///
/// `tc` must be the test case's root handle — the one `hegel_next_test_case`,
/// `hegel_test_case_from_blob` or `hegel_run_start_blob` handed out — never a
/// clone: a frontend whose concurrent workers fail hands the failure to the
/// root's thread, which completes the test case once its workers are done.
/// Only completing from that thread keeps everything the engine prints for
/// the test case on one thread and in document order.
///
/// Returns `HEGEL_OK`; `HEGEL_E_ALREADY_COMPLETE` if called twice; or
/// `HEGEL_E_INVALID_ARG`, with a diagnostic naming the argument, when:
/// - `tc` is a clone;
/// - the status is not `HEGEL_STATUS_INTERESTING` and any of `origin`,
///   `summary`, `detail` is non-NULL;
/// - the status is `HEGEL_STATUS_INTERESTING` and `origin` is NULL or empty;
/// - `summary` is NULL or empty while it is required, or contains a newline;
/// - `detail` is NULL or empty while it is required;
/// - a string is not valid UTF-8, or the status is unknown.
///
/// A rejected call completes nothing: the test case stays in flight, so
/// `hegel_next_test_case` returns `HEGEL_E_NOT_COMPLETE` until a valid call
/// completes it. The arguments are validated before anything else, also
/// when the engine has already completed the test case on its own (for
/// example after the choice budget ran out).
///
/// Completion applies to the whole test case, clones included. This
/// function never returns `HEGEL_E_CONCURRENT_USE`: if another thread is
/// mid-operation on the handle it waits, then completes. Completing seals the test case's
/// document: everything the test case prints must be printed before.
///
/// What the engine prints of a failure, after the test case's own output:
/// nothing in a quiet or normal run; `summary` in a verbose run; `detail` at
/// debug verbosity. The failure report carries the output of the test case
/// the run reports (`hegel_failure_output`) and its `detail`
/// (`hegel_failure_diagnostic`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_mark_complete(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    status: u32,
    origin: *const hegel_string_t,
    summary: *const hegel_string_t,
    detail: *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    const FN: &str = "hegel_mark_complete";
    let (tc, mut guard) = match unsafe { tc_lock(ctx, FN, tc) } {
        Ok(pair) => pair,
        Err(rc) => return rc,
    };
    let fail = |message: &str| {
        set_last_error(ctx, &format!("{FN}: {message}"));
        HEGEL_E_INVALID_ARG
    };
    if tc.print_target != PrinterTarget::Main {
        return fail("tc is a clone; only the test case's root handle can complete it");
    }
    let read = |name: &str, s: *const hegel_string_t| -> Result<Option<String>, String> {
        if s.is_null() {
            return Ok(None);
        }
        match unsafe { (*s).as_str() } {
            Ok(text) => Ok(Some(text.to_string())),
            Err(_) => Err(format!("{name} is not valid UTF-8")),
        }
    };
    let (origin, summary, detail) = match (
        read("origin", origin),
        read("summary", summary),
        read("detail", detail),
    ) {
        (Ok(o), Ok(s), Ok(d)) => (o, s, d),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return fail(&e),
    };

    let interesting = status == hegel_status_t::HEGEL_STATUS_INTERESTING as u32;
    if !interesting && (origin.is_some() || summary.is_some() || detail.is_some()) {
        return fail(
            "origin, summary and detail must be NULL unless the status is HEGEL_STATUS_INTERESTING",
        );
    }
    let mut failure_text = None;
    let outcome = match status {
        x if x == hegel_status_t::HEGEL_STATUS_VALID as u32 => TestCaseResult::Valid,
        x if x == hegel_status_t::HEGEL_STATUS_INVALID as u32 => TestCaseResult::Invalid,
        x if x == hegel_status_t::HEGEL_STATUS_OVERRUN as u32 => TestCaseResult::Overrun,
        _ if interesting => {
            let output = &tc.family.output;
            let Some(origin) = origin.filter(|o| !o.is_empty()) else {
                return fail("origin is required for HEGEL_STATUS_INTERESTING");
            };
            if summary.as_deref().is_some_and(|s| s.contains(['\n', '\r'])) {
                return fail("summary must be a single line");
            }
            if output.wants_output() && summary.as_deref().is_none_or(str::is_empty) {
                return fail(
                    "summary is required: hegel_test_case_wants_output is true for this test case",
                );
            }
            if output.wants_detail && detail.as_deref().is_none_or(str::is_empty) {
                return fail(
                    "detail is required: hegel_test_case_wants_detail is true for this test case",
                );
            }
            failure_text = Some(FailureText { summary, detail });
            TestCaseResult::Interesting(Failure {
                origin,
                reproduce_blob: None,
                caveat: None,
            })
        }
        _ => return fail(&format!("unknown status {status}")),
    };
    // Completing the *same* handle twice is a usage error. (A different handle
    // in the family completing after this one is handled below: it is a no-op,
    // not an error.)
    if guard.completed {
        return HEGEL_E_ALREADY_COMPLETE;
    }
    guard.completed = true;
    if failure_text.is_some() {
        *tc.family.output.failure.lock() = failure_text;
    }

    tc.family.complete(&outcome);
    HEGEL_OK
}

/// Resolve a run-result handle for a getter, recording a diagnostic and
/// returning `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn result_ref<'a>(
    ctx: *mut HegelContext,
    r: *const HegelRunResult,
    func: &str,
) -> Result<&'a HegelRunResult, hegel_result_t> {
    match unsafe { r.as_ref() } {
        Some(r) => Ok(r),
        None => {
            set_last_error(ctx, &format!("{func}: result pointer is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Resolve a failure handle for a getter, recording a diagnostic and
/// returning `HEGEL_E_INVALID_HANDLE` on a null pointer.
unsafe fn failure_ref<'a>(
    ctx: *mut HegelContext,
    f: *const HegelFailure,
    func: &str,
) -> Result<&'a HegelFailure, hegel_result_t> {
    match unsafe { f.as_ref() } {
        Some(f) => Ok(f),
        None => {
            set_last_error(ctx, &format!("{func}: failure pointer is null"));
            Err(HEGEL_E_INVALID_HANDLE)
        }
    }
}

/// Parameters:
/// `out_status`: Receives `HEGEL_RUN_STATUS_PASSED`,
///   `HEGEL_RUN_STATUS_FAILED`, or `HEGEL_RUN_STATUS_ERROR`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_result_status(
    ctx: *mut HegelContext,
    r: *const HegelRunResult,
    out_status: *mut hegel_run_status_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let r = match unsafe { result_ref(ctx, r, "hegel_run_result_status") } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    if out_status.is_null() {
        set_last_error(ctx, "hegel_run_result_status: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_status = r.status() };
    HEGEL_OK
}

/// Parameters:
/// `out_error`: Receives the run-level error message when the run
///   errored — a failed health check, a nondeterministic test, a violated
///   engine invariant — or NULL when it completed normally. Owned by the
///   run result and valid until `hegel_run_result_free`. The message is
///   for people; classify the error with `hegel_run_result_error_kind`
///   rather than by its wording, which may change between releases.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_result_error(
    ctx: *mut HegelContext,
    r: *const HegelRunResult,
    out_error: *mut *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let r = match unsafe { result_ref(ctx, r, "hegel_run_result_error") } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    if out_error.is_null() {
        set_last_error(ctx, "hegel_run_result_error: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_error = r.error.as_ref().map_or(ptr::null(), |e| &e.message.string) };
    HEGEL_OK
}

/// Parameters:
/// `out_kind`: Receives why the run errored, or `HEGEL_RUN_ERROR_NONE`
///   when its status is not `HEGEL_RUN_STATUS_ERROR`. May be NULL when the
///   caller only wants the health check.
/// `out_health_check`: Receives the `hegel_health_check_t` value of the
///   check that failed when the kind is `HEGEL_RUN_ERROR_HEALTH_CHECK`, or
///   0 for every other kind. May be NULL when the caller only wants the
///   kind.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when both out parameters
/// are NULL.
///
/// Use this to choose which error to raise for an errored run; the message
/// from `hegel_run_result_error` is the diagnostic to attach to it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_result_error_kind(
    ctx: *mut HegelContext,
    r: *const HegelRunResult,
    out_kind: *mut hegel_run_error_kind_t,
    out_health_check: *mut u32,
) -> hegel_result_t {
    clear_last_error(ctx);
    let r = match unsafe { result_ref(ctx, r, "hegel_run_result_error_kind") } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    if out_kind.is_null() && out_health_check.is_null() {
        set_last_error(
            ctx,
            "hegel_run_result_error_kind: both out parameters are null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    let (kind, health_check) = match &r.error {
        Some(e) => (e.kind, e.health_check),
        None => (hegel_run_error_kind_t::HEGEL_RUN_ERROR_NONE, 0),
    };
    if !out_kind.is_null() {
        unsafe { *out_kind = kind };
    }
    if !out_health_check.is_null() {
        unsafe { *out_health_check = health_check };
    }
    HEGEL_OK
}

/// Parameters:
/// `out_count`: Receives the number of distinct failures, by origin, that
///   the run surfaced.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_result_failure_count(
    ctx: *mut HegelContext,
    r: *const HegelRunResult,
    out_count: *mut usize,
) -> hegel_result_t {
    clear_last_error(ctx);
    let r = match unsafe { result_ref(ctx, r, "hegel_run_result_failure_count") } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    if out_count.is_null() {
        set_last_error(ctx, "hegel_run_result_failure_count: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_count = r.failures.len() };
    HEGEL_OK
}

/// Parameters:
/// `index`: 0-based; must be less than the failure count.
/// `out_failure`: Receives a caller-owned copy of the failure.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_run_result_failure(
    ctx: *mut HegelContext,
    r: *const HegelRunResult,
    index: usize,
    out_failure: *mut *mut HegelFailure,
) -> hegel_result_t {
    clear_last_error(ctx);
    let r = match unsafe { result_ref(ctx, r, "hegel_run_result_failure") } {
        Ok(r) => r,
        Err(rc) => return rc,
    };
    if out_failure.is_null() {
        set_last_error(ctx, "hegel_run_result_failure: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_failure = ptr::null_mut() };
    let Some(f) = r.failures.get(index) else {
        set_last_error(
            ctx,
            &format!(
                "hegel_run_result_failure: index {index} is out of range \
                 (the result has {} failures)",
                r.failures.len()
            ),
        );
        return HEGEL_E_INVALID_ARG;
    };
    unsafe { *out_failure = into_raw_send_sync(f.clone()) };
    HEGEL_OK
}

/// Parameters:
/// `f`: The failure to free and the strings read off it. Safe to call
///   with NULL.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_failure_free(
    ctx: *mut HegelContext,
    f: *mut HegelFailure,
) -> hegel_result_t {
    clear_last_error(ctx);
    if f.is_null() {
        return HEGEL_OK;
    }
    // SAFETY: `f` is a non-null snapshot from `hegel_run_result_failure` that
    // the caller is freeing exactly once.
    drop(unsafe { Box::from_raw(f) });
    HEGEL_OK
}

/// Parameters:
/// `out_origin`: Receives the origin string the shrinker grouped this
///   bug's probes under. Valid until `hegel_failure_free`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_failure_origin(
    ctx: *mut HegelContext,
    f: *const HegelFailure,
    out_origin: *mut hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let f = match unsafe { failure_ref(ctx, f, "hegel_failure_origin") } {
        Ok(f) => f,
        Err(rc) => return rc,
    };
    if out_origin.is_null() {
        set_last_error(ctx, "hegel_failure_origin: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_origin = f.origin.string };
    HEGEL_OK
}

/// Parameters:
/// `out_blob`: Receives a base64 reproduce blob — the minimal
///   counterexample's choice sequence, or for a nondeterministic failure a
///   self-identifying entry carrying its replay state (timeline pool) — or
///   NULL if libhegel produced none for this failure. Valid until
///   `hegel_failure_free`.
///
/// Returns `HEGEL_OK`.
///
/// A choice-sequence blob can be replayed later via
/// `hegel_test_case_from_blob` to reproduce the test case exactly; a
/// nondeterministic state blob is replayed until failure under a bounded
/// budget via `hegel_run_start_blob`, which handles both kinds. A blob is
/// only guaranteed to reproduce the failure in the version of Hegel in
/// which it was generated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_failure_reproduction_blob(
    ctx: *mut HegelContext,
    f: *const HegelFailure,
    out_blob: *mut *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let f = match unsafe { failure_ref(ctx, f, "hegel_failure_reproduction_blob") } {
        Ok(f) => f,
        Err(rc) => return rc,
    };
    if out_blob.is_null() {
        set_last_error(
            ctx,
            "hegel_failure_reproduction_blob: out parameter is null",
        );
        return HEGEL_E_INVALID_ARG;
    }
    unsafe {
        *out_blob = match &f.reproduce_blob {
            Some(blob) => &blob.string as *const hegel_string_t,
            None => ptr::null(),
        };
    }
    HEGEL_OK
}

/// Parameters:
/// `out_caveat`: Receives the failure's confirmation caveat — its
///   standing under the run's nondeterministic handling, quoting the
///   run's own replay evidence — or NULL for a deterministic failure.
///   Valid until `hegel_failure_free`. Print it alongside the failure
///   report so the reader sees how reliably the failure reproduced.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_failure_caveat(
    ctx: *mut HegelContext,
    f: *const HegelFailure,
    out_caveat: *mut *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let f = match unsafe { failure_ref(ctx, f, "hegel_failure_caveat") } {
        Ok(f) => f,
        Err(rc) => return rc,
    };
    if out_caveat.is_null() {
        set_last_error(ctx, "hegel_failure_caveat: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe {
        *out_caveat = match &f.caveat {
            Some(caveat) => &caveat.string as *const hegel_string_t,
            None => ptr::null(),
        };
    }
    HEGEL_OK
}

/// Parameters:
/// `out_output`: Receives what the failing test case printed — its drawn
///   values and notes — lines separated by `\n` (empty when it printed
///   nothing), or NULL when no execution of the failure was stamped for
///   capture (or the run was quiet). Borrowed from `f`.
///
/// Returns `HEGEL_OK`.
///
/// This is what to show with the failure: attach it to the error the
/// frontend raises, or print it before raising, followed by the diagnostic
/// (`hegel_failure_diagnostic`) unless raising the error shows it already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_failure_output(
    ctx: *mut HegelContext,
    f: *const HegelFailure,
    out_output: *mut *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let f = match unsafe { failure_ref(ctx, f, "hegel_failure_output") } {
        Ok(f) => f,
        Err(rc) => return rc,
    };
    if out_output.is_null() {
        set_last_error(ctx, "hegel_failure_output: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_output = stored_or_null(f.output.as_ref()) };
    HEGEL_OK
}

/// Parameters:
/// `out_diagnostic`: Receives the `detail` the execution reported by
///   `hegel_failure_output` passed to `hegel_mark_complete`, or NULL when
///   there is no such execution (none was stamped for capture, or the run
///   was quiet). Borrowed from `f`.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_failure_diagnostic(
    ctx: *mut HegelContext,
    f: *const HegelFailure,
    out_diagnostic: *mut *const hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    let f = match unsafe { failure_ref(ctx, f, "hegel_failure_diagnostic") } {
        Ok(f) => f,
        Err(rc) => return rc,
    };
    if out_diagnostic.is_null() {
        set_last_error(ctx, "hegel_failure_diagnostic: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_diagnostic = stored_or_null(f.diagnostic.as_ref()) };
    HEGEL_OK
}

/// The C view of an optional stored string: NULL for `None`.
fn stored_or_null(stored: Option<&StoredString>) -> *const hegel_string_t {
    stored.map_or(ptr::null(), |stored| {
        &stored.string as *const hegel_string_t
    })
}

/// Parameters:
/// `out_version`: Receives libhegel's version string, e.g. `"0.14.12"`.
///   The pointer is static and valid for the program's lifetime.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_version(
    ctx: *mut HegelContext,
    out_version: *mut hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_version.is_null() {
        set_last_error(ctx, "hegel_version: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");
    unsafe {
        *out_version = hegel_string_t {
            data: VERSION.as_ptr().cast(),
            len: VERSION.len() - 1,
        }
    };
    HEGEL_OK
}

/// Parameters:
/// `out_version`: Receives the IANA release of the time zone database
///   bundled in libhegel, e.g. `"2026e"`, as a static string valid for the
///   program's lifetime.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `out_version`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_tzdb_version(
    ctx: *mut HegelContext,
    out_version: *mut hegel_string_t,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_version.is_null() {
        set_last_error(ctx, "hegel_tzdb_version: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_version = static_c_string(crate::tzdata::VERSION_CSTR) };
    HEGEL_OK
}

/// View a NUL-terminated static string as a `hegel_string_t` whose bytes
/// outlive every caller.
fn static_c_string(s: &'static CStr) -> hegel_string_t {
    hegel_string_t {
        data: s.as_ptr(),
        len: s.to_bytes().len(),
    }
}

/// An instant: `second`s since the Unix epoch and a `nanosecond` in
/// `[0, 999999999]` counted forward from that second, so -1.5 s is
/// `{-2, 500000000}`. (A `hegel_duration_t` splits differently: its two
/// fields share a sign, so -1.5 s is `{-1, -500000000}`.)
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_timestamp_t {
    pub second: i64,
    pub nanosecond: u32,
}

fn rust_timestamp(t: &hegel_timestamp_t) -> crate::native::timezone::Timestamp {
    crate::native::timezone::Timestamp {
        second: t.second,
        nanosecond: t.nanosecond,
    }
}

/// How a wall-clock time maps to instants in a time zone; see
/// `hegel_timezone_resolve`.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_timezone_kind_t {
    /// Exactly one instant.
    HEGEL_TIMEZONE_KIND_UNIQUE = 0,
    /// None: the clocks skipped it.
    HEGEL_TIMEZONE_KIND_GAP = 1,
    /// Two: the clocks repeated it.
    HEGEL_TIMEZONE_KIND_FOLD = 2,
}

/// A wall-clock time resolved against a time zone by
/// `hegel_timezone_resolve`.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_timezone_resolution_t {
    /// A `hegel_timezone_kind_t`, 32 bits wide.
    pub kind: hegel_timezone_kind_t,
    /// For a gap or fold, the offsets (seconds east of UT) in force before
    /// and after the transition; both equal to `offset_seconds` otherwise.
    pub offset_before: i32,
    pub offset_after: i32,
    /// The offset in force at `timestamp`: for a gap `offset_after`, since
    /// the resolved instant lies after the transition.
    pub offset_seconds: i32,
    /// False only for `Etc/Unknown`, whose offset is unknown and reported
    /// as 0.
    pub offset_known: bool,
    /// The resolved instant under the rule every library's default agrees
    /// on: the unique one; for a gap the wall time read with
    /// `offset_before`, which shifts it forward by the gap's length; for a
    /// fold the earlier instant (the later is `timestamp + offset_before -
    /// offset_after`).
    pub timestamp: hegel_timestamp_t,
}

/// The offset in force at an instant, from `hegel_timezone_offset_at`.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_timezone_offset_t {
    /// Seconds east of UT; 0 when not `offset_known`.
    pub offset_seconds: i32,
    /// False only for `Etc/Unknown`.
    pub offset_known: bool,
    /// The tz database's DST flag for the local time type, informational
    /// only: the main and rearguard data disagree on it for zones with
    /// negative DST such as Europe/Dublin.
    pub is_dst: bool,
    /// The abbreviation in force, such as `"EST"` or `"+0530"`, as a
    /// static string valid for the program's lifetime; `"-00"` for
    /// `Etc/Unknown`.
    pub abbreviation: hegel_string_t,
}

/// What a zone source knows about a time zone name, from
/// `hegel_timezone_info` (the process's default zone source) or
/// `hegel_timezone_info_in` (a given one).
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_timezone_info_t {
    /// Whether the name is one the source knows or `Etc/Unknown`; the
    /// other fields are zero when it is not.
    pub known: bool,
    /// The name of the zone whose data applies: the link target for a link
    /// name, the name itself otherwise. A static string valid for the
    /// program's lifetime, or empty when not `known`.
    pub primary_name: hegel_string_t,
    /// Whether the name is a link to `primary_name`.
    pub is_link: bool,
    /// The name's position on the shrink ladder: `UTC` is 0 and every
    /// name of the bundled catalogue has its own rank; a name the
    /// catalogue lacks reports the rank after all of those, and
    /// `Etc/Unknown` reports `UINT16_MAX`.
    pub rank: u16,
    /// The zone's feature tags, a bitwise OR of the `HEGEL_TIMEZONE_TAG_*`
    /// constants.
    pub tags: u32,
}

/// No offset change after 1970.
pub const HEGEL_TIMEZONE_TAG_FIXED: u32 = 1 << 0;
/// Every offset after 1970 is a whole number of hours.
pub const HEGEL_TIMEZONE_TAG_WHOLE_HOUR: u32 = 1 << 1;
/// Some offset after 1970 has minutes (`+05:30`, `+05:45`).
pub const HEGEL_TIMEZONE_TAG_FRACTIONAL: u32 = 1 << 2;
/// Some offset in the zone's history has seconds (local mean time,
/// Africa/Monrovia's `-00:44:30` until 1972).
pub const HEGEL_TIMEZONE_TAG_SECONDS: u32 = 1 << 3;
/// One annual pair of one-hour transitions.
pub const HEGEL_TIMEZONE_TAG_DST: u32 = 1 << 4;
/// Daylight saving of a size other than one hour (Lord Howe's 30 minutes,
/// Troll's two hours).
pub const HEGEL_TIMEZONE_TAG_DST_OTHER: u32 = 1 << 5;
/// More than two offset changes in some year (Morocco's Ramadan rule).
pub const HEGEL_TIMEZONE_TAG_MULTI: u32 = 1 << 6;
/// A change of standard offset (Europe/Moscow in 2011 and 2014).
pub const HEGEL_TIMEZONE_TAG_BASE_CHANGE: u32 = 1 << 7;
/// A transition at local midnight (America/Sao_Paulo, Africa/Cairo).
pub const HEGEL_TIMEZONE_TAG_MIDNIGHT: u32 = 1 << 8;
/// A gap or fold that spans local midnight (Asia/Pyongyang in 2015).
pub const HEGEL_TIMEZONE_TAG_SPANS_MIDNIGHT: u32 = 1 << 9;
/// A skipped or doubled whole day (Pacific/Apia in 2011).
pub const HEGEL_TIMEZONE_TAG_WHOLE_DAY: u32 = 1 << 10;
/// A transition that changes the abbreviation or DST flag but not the
/// offset (Europe/Lisbon in 1992).
pub const HEGEL_TIMEZONE_TAG_SAME_OFFSET: u32 = 1 << 11;
/// The `-00` undefined offset (`Factory`, `Etc/Unknown`).
pub const HEGEL_TIMEZONE_TAG_UNDEFINED: u32 = 1 << 12;
/// A link to another zone's data (`Asia/Calcutta`).
pub const HEGEL_TIMEZONE_TAG_LINK: u32 = 1 << 13;
/// A legacy name (`EST`, `EST5EDT`), excluded from the default zone set.
pub const HEGEL_TIMEZONE_TAG_LEGACY: u32 = 1 << 14;
/// The POSIX-signed `Etc/GMT+5` family, where `+5` means UTC-5.
pub const HEGEL_TIMEZONE_TAG_INVERTED_SIGN: u32 = 1 << 15;

fn c_timezone_tags(tags: crate::tzdata::Tags) -> u32 {
    use crate::tzdata::Tag;
    tags.iter()
        .map(|tag| match tag {
            Tag::Fixed => HEGEL_TIMEZONE_TAG_FIXED,
            Tag::WholeHour => HEGEL_TIMEZONE_TAG_WHOLE_HOUR,
            Tag::Fractional => HEGEL_TIMEZONE_TAG_FRACTIONAL,
            Tag::Seconds => HEGEL_TIMEZONE_TAG_SECONDS,
            Tag::Dst => HEGEL_TIMEZONE_TAG_DST,
            Tag::DstOther => HEGEL_TIMEZONE_TAG_DST_OTHER,
            Tag::Multi => HEGEL_TIMEZONE_TAG_MULTI,
            Tag::BaseChange => HEGEL_TIMEZONE_TAG_BASE_CHANGE,
            Tag::Midnight => HEGEL_TIMEZONE_TAG_MIDNIGHT,
            Tag::SpansMidnight => HEGEL_TIMEZONE_TAG_SPANS_MIDNIGHT,
            Tag::WholeDay => HEGEL_TIMEZONE_TAG_WHOLE_DAY,
            Tag::SameOffset => HEGEL_TIMEZONE_TAG_SAME_OFFSET,
            Tag::Undefined => HEGEL_TIMEZONE_TAG_UNDEFINED,
            Tag::Link => HEGEL_TIMEZONE_TAG_LINK,
            Tag::Legacy => HEGEL_TIMEZONE_TAG_LEGACY,
            Tag::InvertedSign => HEGEL_TIMEZONE_TAG_INVERTED_SIGN,
        })
        .fold(0, |mask, bit| mask | bit)
}

/// Shared prologue of the `hegel_timezone_*` queries: clear the error
/// channel, require a well-formed UTF-8 `name` and a non-null `out`, resolve
/// `source` (NULL for the process's default zone source), run `query` and
/// write its value to `*out`; an argument error reports
/// `HEGEL_E_INVALID_ARG` and a violated engine invariant `HEGEL_E_INTERNAL`.
unsafe fn timezone_query<T>(
    ctx: *mut HegelContext,
    fn_name: &str,
    source: *const HegelZoneSource,
    name: hegel_string_t,
    out: *mut T,
    query: impl FnOnce(&str, &Arc<ZoneSource>) -> Result<T, EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    let name = match unsafe { name.as_str() } {
        Ok(name) => name,
        Err(message) => {
            set_last_error(ctx, &format!("{fn_name}: name {message}"));
            return HEGEL_E_INVALID_ARG;
        }
    };
    if out.is_null() {
        set_last_error(ctx, &format!("{fn_name}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    let source = unsafe { source_or_default(source) };
    match query(name, &source) {
        Ok(value) => {
            unsafe { *out = value };
            HEGEL_OK
        }
        Err(e) => translate_construct_error(ctx, named(fn_name, e)),
    }
}

/// The source `source` points to, or the process's default for NULL.
unsafe fn source_or_default(source: *const HegelZoneSource) -> Arc<ZoneSource> {
    match unsafe { source.as_ref() } {
        Some(handle) => Arc::clone(&handle.source),
        None => crate::native::zone_source::default_source(),
    }
}

/// The zone `name` evaluates as in `source`, loading its data when the
/// source has a loader and not the data; an argument error for a name the
/// source does not know or has no data for.
fn known_timezone(
    source: &Arc<ZoneSource>,
    name: &str,
) -> Result<crate::native::timezone::TimeZone, EngineError> {
    source.timezone(name)?.ok_or_else(|| {
        EngineError::InvalidArgument(format!(
            "unknown time zone {name:?}; names are matched exactly as the zone source spells \
             them (the bundled database as IANA does), plus Etc/Unknown"
        ))
    })
}

fn timezone_resolution(
    source: &Arc<ZoneSource>,
    name: &str,
    civil: &hegel_datetime_t,
) -> Result<hegel_timezone_resolution_t, EngineError> {
    use crate::native::timezone::Kind;
    let zone = known_timezone(source, name)?;
    let r = zone.resolve(&rust_datetime(civil), false)?;
    Ok(hegel_timezone_resolution_t {
        kind: match r.kind {
            Kind::Unique => hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_UNIQUE,
            Kind::Gap => hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_GAP,
            Kind::Fold => hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_FOLD,
        },
        offset_before: r.offset_before,
        offset_after: r.offset_after,
        offset_seconds: r.offset,
        offset_known: r.offset_known,
        timestamp: hegel_timestamp_t {
            second: r.timestamp.second,
            nanosecond: r.timestamp.nanosecond,
        },
    })
}

/// Classify a wall-clock time against a time zone and resolve it to an
/// instant. A query, not a draw: it lets a frontend without a capable
/// native date library check a generated value, and makes libhegel's
/// evaluator testable from every binding.
///
/// Parameters:
/// `name`: A time zone name the process's default zone source knows,
///   exactly as it spells it (for the bundled database, as the IANA
///   database spells it, link names included), or `Etc/Unknown`, the zone
///   with a known instant and an unknown offset, in which the civil time
///   is read as UTC.
/// `civil`: A valid naive datetime (see `hegel_generate_datetime`).
/// `out`: Receives the classification, the offsets and the resolved
///   instant; see `hegel_timezone_resolution_t`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an unknown name, an
/// invalid datetime, or a wall time whose instant in the zone lies
/// outside the timestamp range (within an offset's width of the civil
/// range's ends). `hegel_timezone_resolve_in` asks a given source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_resolve(
    ctx: *mut HegelContext,
    name: hegel_string_t,
    civil: hegel_datetime_t,
    out: *mut hegel_timezone_resolution_t,
) -> hegel_result_t {
    unsafe {
        timezone_query(
            ctx,
            "hegel_timezone_resolve",
            ptr::null(),
            name,
            out,
            |name, source| timezone_resolution(source, name, &civil),
        )
    }
}

/// `hegel_timezone_resolve` against the zone data of `source`, or of the
/// process's default zone source when `source` is NULL. A name whose data
/// the source has not loaded is loaded through its loader; a loader's
/// failure, or a declared name with no loader to supply it, is
/// `HEGEL_E_INVALID_ARG`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_resolve_in(
    ctx: *mut HegelContext,
    source: *const HegelZoneSource,
    name: hegel_string_t,
    civil: hegel_datetime_t,
    out: *mut hegel_timezone_resolution_t,
) -> hegel_result_t {
    unsafe {
        timezone_query(
            ctx,
            "hegel_timezone_resolve_in",
            source,
            name,
            out,
            |name, source| timezone_resolution(source, name, &civil),
        )
    }
}

fn timezone_offset(
    source: &Arc<ZoneSource>,
    name: &str,
    timestamp: &hegel_timestamp_t,
) -> Result<hegel_timezone_offset_t, EngineError> {
    use crate::native::timezone::UNKNOWN_ABBREVIATION_CSTR;
    let zone = known_timezone(source, name)?;
    let offset = zone.offset_at(rust_timestamp(timestamp))?;
    let abbreviation = match (zone.data(), zone.c_strings()?) {
        (Some(data), Some(strings)) => hegel_internal_unwrap!(
            data.abbreviations
                .iter()
                .position(|a| a == offset.abbreviation)
                .and_then(|i| strings.abbreviations.get(i)),
            "zone {} has no abbreviation {:?}",
            data.name,
            offset.abbreviation
        )
        .as_c_str(),
        _ => UNKNOWN_ABBREVIATION_CSTR,
    };
    Ok(hegel_timezone_offset_t {
        offset_seconds: offset.seconds,
        offset_known: offset.known,
        is_dst: offset.is_dst,
        abbreviation: static_c_string(abbreviation),
    })
}

/// The offset a time zone has in force at an instant.
///
/// Parameters:
/// `name`: As for `hegel_timezone_resolve`.
/// `timestamp`: The instant; `second` must fall in the civil range of
///   `hegel_generate_datetime`, years `[-999999, 999999]`, and `nanosecond`
///   must be at most 999999999.
/// `out`: Receives the offset, its DST flag and abbreviation; see
///   `hegel_timezone_offset_t`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for an unknown name or an
/// out-of-range timestamp. `hegel_timezone_offset_at_in` asks a given
/// source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_offset_at(
    ctx: *mut HegelContext,
    name: hegel_string_t,
    timestamp: hegel_timestamp_t,
    out: *mut hegel_timezone_offset_t,
) -> hegel_result_t {
    unsafe {
        timezone_query(
            ctx,
            "hegel_timezone_offset_at",
            ptr::null(),
            name,
            out,
            |name, source| timezone_offset(source, name, &timestamp),
        )
    }
}

/// `hegel_timezone_offset_at` against the zone data of `source`, or of the
/// process's default zone source when `source` is NULL, loading data as
/// `hegel_timezone_resolve_in` does.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_offset_at_in(
    ctx: *mut HegelContext,
    source: *const HegelZoneSource,
    name: hegel_string_t,
    timestamp: hegel_timestamp_t,
    out: *mut hegel_timezone_offset_t,
) -> hegel_result_t {
    unsafe {
        timezone_query(
            ctx,
            "hegel_timezone_offset_at_in",
            source,
            name,
            out,
            |name, source| timezone_offset(source, name, &timestamp),
        )
    }
}

fn timezone_info(
    source: &Arc<ZoneSource>,
    name: &str,
) -> Result<hegel_timezone_info_t, EngineError> {
    use crate::native::timezone::{UNKNOWN_NAME, UNKNOWN_NAME_CSTR, c_strings_of};
    if name == UNKNOWN_NAME {
        return Ok(hegel_timezone_info_t {
            known: true,
            primary_name: static_c_string(UNKNOWN_NAME_CSTR),
            is_link: false,
            rank: u16::MAX,
            tags: HEGEL_TIMEZONE_TAG_UNDEFINED,
        });
    }
    let Some(description) = source.describe(name)? else {
        return Ok(hegel_timezone_info_t {
            known: false,
            primary_name: hegel_string_t::default(),
            is_link: false,
            rank: 0,
            tags: 0,
        });
    };
    let primary_name = match description.catalogued {
        Some(entry) => c_strings_of(entry)?.primary_name.as_c_str(),
        None => crate::native::zone_source::intern_c_string("name", &description.primary)?,
    };
    Ok(hegel_timezone_info_t {
        known: true,
        primary_name: static_c_string(primary_name),
        is_link: description.is_link,
        rank: description.rank()?,
        tags: c_timezone_tags(description.tags),
    })
}

/// What the process's default zone source knows about a time zone name.
///
/// Parameters:
/// `name`: Any string; an unknown name is not an error but reports
///   `known` false.
/// `out`: Receives the description; see `hegel_timezone_info_t`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `out`, a
/// `name` that is not UTF-8, or a failure to load the name's data (see
/// `hegel_timezone_info_in`, which asks a given source).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_info(
    ctx: *mut HegelContext,
    name: hegel_string_t,
    out: *mut hegel_timezone_info_t,
) -> hegel_result_t {
    unsafe {
        timezone_query(
            ctx,
            "hegel_timezone_info",
            ptr::null(),
            name,
            out,
            |name, source| timezone_info(source, name),
        )
    }
}

/// `hegel_timezone_info` for the names of `source`, or of the process's
/// default zone source when `source` is NULL: a name is known when the
/// source knows it. A name the bundled catalogue has reports the
/// catalogue's primary name, link flag, rank and tags; one it lacks
/// reports the source's link target, the rank after every catalogued
/// name, and the tags of its data (loaded through the source's loader
/// when the source has one and not the data) and of its spelling, which
/// never makes it legacy.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` when loading the name's
/// data fails.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_info_in(
    ctx: *mut HegelContext,
    source: *const HegelZoneSource,
    name: hegel_string_t,
    out: *mut hegel_timezone_info_t,
) -> hegel_result_t {
    unsafe {
        timezone_query(
            ctx,
            "hegel_timezone_info_in",
            source,
            name,
            out,
            |name, source| timezone_info(source, name),
        )
    }
}

/// A source of time zone data
///
/// The zone data the time zone and zoned datetime draws and the
/// `hegel_timezone_*` queries classify, target and resolve against: the
/// database the code under test uses, rather than the one bundled in
/// libhegel. Build an empty source with `hegel_zone_source_new`, fill it
/// with `hegel_zone_source_add_*`, `hegel_zone_source_declare` and
/// `hegel_zone_source_set_loader`, and free it with
/// `hegel_zone_source_free`; `hegel_zone_source_bundled` gives a handle to
/// the bundled database. Make it the process's default with
/// `hegel_set_default_zone_source`, or attach it to one time zone spec with
/// `hegel_timezone_spec_set_source`. Freeing a handle does not invalidate
/// the default or a spec using the source, which keep it alive.
///
/// A source may be used by any number of threads, including while it is
/// being filled; a spec reads the names a source knows when the spec is
/// first validated or drawn from, so add or declare names before then.
/// Data added for a name replaces what the source had for it.
///
/// Zone data is never freed. The engine keeps one copy of each distinct
/// zone (its name, types, transitions and rule) ever added to any source,
/// and of each distinct version and primary-name string, for the life of
/// the process, which is what lets it hand their strings out as static
/// ones. Freeing a source releases its table of names and its loader, not
/// the zones. Adding the same data again costs nothing; a program that
/// keeps adding zones that differ (an oracle probed over ever-changing
/// ranges, say) grows without bound.
pub struct HegelZoneSource {
    source: Arc<ZoneSource>,
}

/// Create an empty zone source.
///
/// On success writes a caller-owned handle into `*out_source` (release
/// with `hegel_zone_source_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_source`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_new(
    ctx: *mut HegelContext,
    out_source: *mut *mut HegelZoneSource,
) -> hegel_result_t {
    unsafe {
        write_zone_source(
            ctx,
            "hegel_zone_source_new",
            out_source,
            ZoneSource::new().into(),
        )
    }
}

/// Get a handle to the bundled time zone database as a zone source, for
/// attaching to a spec when the process's default is another source. It
/// cannot be changed.
///
/// On success writes a caller-owned handle into `*out_source` (release
/// with `hegel_zone_source_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_source`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_bundled(
    ctx: *mut HegelContext,
    out_source: *mut *mut HegelZoneSource,
) -> hegel_result_t {
    unsafe {
        write_zone_source(
            ctx,
            "hegel_zone_source_bundled",
            out_source,
            ZoneSource::bundled(),
        )
    }
}

unsafe fn write_zone_source(
    ctx: *mut HegelContext,
    fn_name: &str,
    out_source: *mut *mut HegelZoneSource,
    source: Arc<ZoneSource>,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_source.is_null() {
        set_last_error(ctx, &format!("{fn_name}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    unsafe { *out_source = Box::into_raw(Box::new(HegelZoneSource { source })) };
    HEGEL_OK
}

/// Free a handle returned by `hegel_zone_source_new` or
/// `hegel_zone_source_bundled`. The source lives on while it is the
/// process's default or attached to a spec. Safe to call with NULL (a
/// no-op that returns `HEGEL_OK`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_free(
    ctx: *mut HegelContext,
    source: *mut HegelZoneSource,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !source.is_null() {
        drop(unsafe { Box::from_raw(source) });
    }
    HEGEL_OK
}

/// Shared prologue of the `hegel_zone_source_*` mutators: resolve the
/// handle, read the string argument `arg` as UTF-8 and apply `change`,
/// reporting what it rejects as `HEGEL_E_INVALID_ARG`.
unsafe fn zone_source_change(
    ctx: *mut HegelContext,
    fn_name: &str,
    source: *mut HegelZoneSource,
    arg: (&str, hegel_string_t),
    change: impl FnOnce(&ZoneSource, &str) -> Result<(), EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(handle) = (unsafe { source.as_ref() }) else {
        set_last_error(ctx, &format!("{fn_name}: source pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    let value = match unsafe { arg.1.as_str() } {
        Ok(value) => value,
        Err(message) => {
            set_last_error(ctx, &format!("{fn_name}: {} {message}", arg.0));
            return HEGEL_E_INVALID_ARG;
        }
    };
    match change(&handle.source, value) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, named(fn_name, e)),
    }
}

/// Add a zone to a source from a TZif file (RFC 9636, version 2 or later),
/// such as one under `/usr/share/zoneinfo`.
///
/// Parameters:
/// `name`: The name the zone is drawn and queried by; not empty, without
///   NUL bytes and not `Etc/Unknown`.
/// `bytes`, `len`: The file's contents. Its 64-bit block and its footer
///   (the POSIX TZ string giving the rule after the last transition) are
///   read; the version 1 block and leap-second records are skipped.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a malformed file, an offset of two days or
/// more, a bad name, NULL `bytes` with a nonzero `len`, or the bundled
/// source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_add_tzif(
    ctx: *mut HegelContext,
    source: *mut HegelZoneSource,
    name: hegel_string_t,
    bytes: *const u8,
    len: usize,
) -> hegel_result_t {
    let bytes = hegel_string_t {
        data: bytes.cast(),
        len,
    };
    unsafe {
        zone_source_change(
            ctx,
            "hegel_zone_source_add_tzif",
            source,
            ("name", name),
            |s, name| {
                let bytes = bytes
                    .as_bytes()
                    .map_err(|m| EngineError::InvalidArgument(format!("bytes {m}")))?;
                s.add_tzif(name, bytes)
            },
        )
    }
}

/// What a zone has in force after its explicit transitions; see
/// `hegel_zone_data_t` and `hegel_zone_oracle_t`.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_zone_after_t {
    /// The last transition's type, or the initial type, for ever.
    HEGEL_ZONE_AFTER_HOLD = 0,
    /// The yearly rule in the data's `standard`, `dst`, `dst_start` and
    /// `dst_end` fields.
    HEGEL_ZONE_AFTER_RULE = 1,
    /// A yearly rule inferred from the transitions of the last year the
    /// data covers and the year before it: none when neither year has a
    /// transition, daylight saving between the same two types on dates one
    /// rule names in both years, or else the last type held. Of the rules
    /// that name both years' dates, the one that also names the dates of
    /// the most consecutive earlier years (up to 28) is taken, so that a
    /// rule such as "the last Sunday of March at 01:00" wins over one that
    /// fits two years by coincidence.
    HEGEL_ZONE_AFTER_INFER = 2,
}

/// How a `hegel_zone_rule_date_t` names its day (RFC 9636 §3.3.1).
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_zone_rule_day_t {
    /// `Jn`: day `day` of the year in `[1, 365]`, never counting February
    /// 29.
    HEGEL_ZONE_RULE_DAY_JULIAN = 0,
    /// `n`: day `day` of the year in `[0, 365]`, counting February 29.
    HEGEL_ZONE_RULE_DAY_ZERO_BASED = 1,
    /// `Mm.w.d`: weekday `weekday` (0 is Sunday) of week `week` (1 to 5, 5
    /// meaning the last) of month `month`.
    HEGEL_ZONE_RULE_DAY_MONTH_WEEK_DAY = 2,
}

/// A local time type: an offset, its DST flag and its abbreviation.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_zone_type_t {
    /// Seconds east of UT, less than two days in magnitude.
    pub utoff: i32,
    /// Informational: reported by `hegel_timezone_offset_at`, never used
    /// to classify.
    pub is_dst: bool,
    /// Such as `"EST"`; no NUL bytes.
    pub abbreviation: hegel_string_t,
}

/// An explicit transition: from `instant` (Unix seconds) on, `local_type`
/// is in force.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_zone_transition_t {
    pub instant: i64,
    pub local_type: hegel_zone_type_t,
}

/// When a yearly rule's transition happens: `time` seconds (within ±167
/// hours) after local midnight of the day `kind` and its fields name, in
/// the offset in force before the transition.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_zone_rule_date_t {
    /// A `hegel_zone_rule_day_t`, 32 bits wide.
    pub kind: u32,
    /// The day of the year, for the Julian and zero-based forms.
    pub day: u16,
    /// For the month form: the month in `[1, 12]`.
    pub month: u8,
    /// For the month form: the week in `[1, 5]`, 5 meaning the last.
    pub week: u8,
    /// For the month form: the weekday in `[0, 6]`, 0 being Sunday, as
    /// in a POSIX TZ string. (The weekday mask of
    /// `hegel_date_options_set_weekdays` counts differently: its bit 0 is
    /// Monday.)
    pub weekday: u8,
    pub time: i32,
}

/// A zone's data, given as fields: the TZif model of RFC 9636.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_zone_data_t {
    /// The type in force before the first transition.
    pub initial: hegel_zone_type_t,
    /// `transition_count` transitions, strictly ascending by instant; may
    /// be NULL when the count is 0.
    pub transitions: *const hegel_zone_transition_t,
    pub transition_count: usize,
    /// A `hegel_zone_after_t`, 32 bits wide.
    pub after: u32,
    /// For `HEGEL_ZONE_AFTER_RULE`: the standard type, and when `has_dst`
    /// the daylight type in force from `dst_start` to `dst_end` each year.
    pub standard: hegel_zone_type_t,
    pub has_dst: bool,
    pub dst: hegel_zone_type_t,
    pub dst_start: hegel_zone_rule_date_t,
    pub dst_end: hegel_zone_rule_date_t,
    /// For `HEGEL_ZONE_AFTER_INFER`: the last year the transitions cover,
    /// in `[-999999, 999999]`.
    pub last_year: i32,
}

/// The local time type at `t`, which must be valid for reads. `is_dst` is
/// read as a byte, any nonzero value meaning true, since a callback or a
/// host that wrote something other than 0 or 1 there must not be undefined
/// behaviour.
unsafe fn zone_type(what: &str, t: *const hegel_zone_type_t) -> Result<ZoneType, EngineError> {
    let (utoff, is_dst, abbreviation) = unsafe {
        (
            ptr::addr_of!((*t).utoff).read(),
            ptr::addr_of!((*t).is_dst).cast::<u8>().read() != 0,
            ptr::addr_of!((*t).abbreviation).read(),
        )
    };
    let abbreviation = unsafe { abbreviation.as_str() }
        .map_err(|m| EngineError::InvalidArgument(format!("{what}.abbreviation {m}")))?;
    Ok(ZoneType {
        utoff,
        is_dst,
        abbreviation: abbreviation.to_string(),
    })
}

fn rule_date(
    what: &str,
    r: &hegel_zone_rule_date_t,
) -> Result<crate::tzdata::RuleDate, EngineError> {
    use crate::tzdata::{RuleDate, RuleDay};
    use hegel_zone_rule_day_t as c;
    let day = match r.kind {
        x if x == c::HEGEL_ZONE_RULE_DAY_JULIAN as u32 => RuleDay::Julian(r.day),
        x if x == c::HEGEL_ZONE_RULE_DAY_ZERO_BASED as u32 => RuleDay::ZeroBased(r.day),
        x if x == c::HEGEL_ZONE_RULE_DAY_MONTH_WEEK_DAY as u32 => RuleDay::MonthWeekDay {
            month: r.month,
            week: r.week,
            weekday: r.weekday,
        },
        other => {
            return Err(EngineError::InvalidArgument(format!(
                "{what}.kind {other} is not a hegel_zone_rule_day_t"
            )));
        }
    };
    Ok(RuleDate { day, time: r.time })
}

unsafe fn zone_data(d: &hegel_zone_data_t) -> Result<ZoneData, EngineError> {
    use crate::native::zone_source::After;
    use crate::tzdata::tzif::FooterRule;
    use hegel_zone_after_t as c;
    if d.transitions.is_null() && d.transition_count != 0 {
        return Err(EngineError::InvalidArgument(
            "transitions is null with a nonzero transition_count".to_string(),
        ));
    }
    if d.transition_count > isize::MAX as usize / core::mem::size_of::<hegel_zone_transition_t>() {
        return Err(EngineError::InvalidArgument(format!(
            "transition_count {} is too large",
            d.transition_count
        )));
    }
    let raw: &[hegel_zone_transition_t] = if d.transition_count == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(d.transitions, d.transition_count) }
    };
    let transitions = raw
        .iter()
        .map(|t| {
            Ok((t.instant, unsafe {
                zone_type("transition", &t.local_type)
            }?))
        })
        .collect::<Result<Vec<(i64, ZoneType)>, EngineError>>()?;
    let after = match d.after {
        x if x == c::HEGEL_ZONE_AFTER_HOLD as u32 => After::Hold,
        x if x == c::HEGEL_ZONE_AFTER_RULE as u32 => After::Rule(FooterRule {
            standard: unsafe { zone_type("standard", &d.standard) }?,
            dst: if d.has_dst {
                Some((
                    unsafe { zone_type("dst", &d.dst) }?,
                    rule_date("dst_start", &d.dst_start)?,
                    rule_date("dst_end", &d.dst_end)?,
                ))
            } else {
                None
            },
        }),
        x if x == c::HEGEL_ZONE_AFTER_INFER as u32 => After::Infer {
            last_year: d.last_year,
        },
        other => {
            return Err(EngineError::InvalidArgument(format!(
                "after {other} is not a hegel_zone_after_t"
            )));
        }
    };
    Ok(ZoneData {
        initial: unsafe { zone_type("initial", &d.initial) }?,
        transitions,
        after,
    })
}

/// Add a zone to a source from its data given as fields.
///
/// Parameters:
/// `name`: As for `hegel_zone_source_add_tzif`.
/// `data`: The zone's data; see `hegel_zone_data_t`. Read during the call
///   only.
///
/// A rule whose daylight type is its standard type (the same offset, flag
/// and abbreviation) changes nothing and is read as the standard type
/// alone.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a NULL `data`, transitions out of order, an
/// offset of two days or more, a field out of range, a rule that does not
/// have the last transition's type in force at that transition, a string
/// that is not UTF-8 or holds a NUL byte, a bad name, or the bundled
/// source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_add_zone(
    ctx: *mut HegelContext,
    source: *mut HegelZoneSource,
    name: hegel_string_t,
    data: *const hegel_zone_data_t,
) -> hegel_result_t {
    unsafe {
        zone_source_change(
            ctx,
            "hegel_zone_source_add_zone",
            source,
            ("name", name),
            |s, name| {
                let data = data
                    .as_ref()
                    .ok_or_else(|| EngineError::InvalidArgument("data is null".to_string()))?;
                s.add_zone(name, &zone_data(data)?)
            },
        )
    }
}

/// The local time type in force at `instant` (Unix seconds), written to
/// `*out_type`; see `hegel_zone_oracle_t`. The abbreviation's bytes must
/// stay valid until the oracle is next called or
/// `hegel_zone_source_add_oracle` returns.
///
/// Returns 0 for success. Any other value fails the probe, and
/// `hegel_zone_source_add_oracle` then returns `HEGEL_E_INVALID_ARG` with
/// the message the callback set on `ctx` (with `hegel_context_set_error`,
/// or by a libhegel call that failed), or the value returned when it set
/// none. The return type is a plain `int32_t`, not `hegel_result_t`, so
/// that no value a callback returns is invalid.
#[allow(non_camel_case_types)]
pub type hegel_zone_offset_fn_t = Option<
    unsafe extern "C" fn(
        user_data: *mut c_void,
        ctx: *mut HegelContext,
        instant: i64,
        out_type: *mut hegel_zone_type_t,
    ) -> i32,
>;

/// The first instant after `after` at which the type in force changes,
/// written to `*out_instant` with `*out_found` set, or `*out_found` left
/// false when it never changes again; see `hegel_zone_oracle_t`. Returns
/// as `hegel_zone_offset_fn_t` does: 0 for success, any other value to
/// fail the probe.
#[allow(non_camel_case_types)]
pub type hegel_zone_next_transition_fn_t = Option<
    unsafe extern "C" fn(
        user_data: *mut c_void,
        ctx: *mut HegelContext,
        after: i64,
        out_found: *mut bool,
        out_instant: *mut i64,
    ) -> i32,
>;

/// An offset oracle: a library that answers lookups but does not expose
/// its zone data, probed into explicit transitions over the years
/// `first_year` to `last_year`.
///
/// With `next_transition` the probe asks for each transition in turn;
/// without it, it samples `offset_at` once a day and bisects each change to
/// the second, which misses a pair of changes less than a day apart.
/// Before `first_year` the type at its start holds; after `last_year`,
/// `after` decides: `HEGEL_ZONE_AFTER_HOLD` holds the last type (as
/// chrono-tz does after its table ends) and `HEGEL_ZONE_AFTER_INFER`
/// infers a yearly rule from the last two years as that value describes
/// (closer for a library that applies the IANA rule for ever, such as
/// `Temporal` and `Intl`), for which the range must span two years at
/// least.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_zone_oracle_t {
    /// Required.
    pub offset_at: hegel_zone_offset_fn_t,
    /// Optional; NULL to sample instead.
    pub next_transition: hegel_zone_next_transition_fn_t,
    /// Passed to both callbacks.
    pub user_data: *mut c_void,
    pub first_year: i32,
    pub last_year: i32,
    /// `HEGEL_ZONE_AFTER_HOLD` or `HEGEL_ZONE_AFTER_INFER`, 32 bits wide.
    pub after: u32,
}

/// The message of a failed callback: what it set on its context, or the
/// value it returned.
fn callback_error(what: &str, rc: i32, ctx: &HegelContext) -> EngineError {
    let message = &ctx.last_error.value[..ctx.last_error.string.len];
    if message.is_empty() {
        EngineError::InvalidArgument(format!("{what} failed, returning {rc}"))
    } else {
        EngineError::InvalidArgument(format!("{what} failed: {message}"))
    }
}

/// Add a zone to a source by probing an offset oracle; see
/// `hegel_zone_oracle_t`. The callbacks are called on this thread during
/// the call only.
///
/// Parameters:
/// `name`: As for `hegel_zone_source_add_tzif`.
/// `oracle`: The callbacks and the probe range.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a NULL `oracle` or `offset_at`, a probe range
/// out of order or outside `[-999999, 999999]`, an unknown `after`, a
/// callback that fails (returns a value other than 0) or answers an
/// invalid type, a next transition that is not later than the instant
/// asked about, more than 100000 transitions (found, or reported by
/// `next_transition` whether or not the type changes at them), a bad
/// name, or the bundled source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_add_oracle(
    ctx: *mut HegelContext,
    source: *mut HegelZoneSource,
    name: hegel_string_t,
    oracle: *const hegel_zone_oracle_t,
) -> hegel_result_t {
    use crate::native::zone_source::{Oracle, ProbeRange};
    use hegel_zone_after_t as c;
    unsafe {
        zone_source_change(
            ctx,
            "hegel_zone_source_add_oracle",
            source,
            ("name", name),
            |s, name| {
                let oracle = oracle
                    .as_ref()
                    .ok_or_else(|| EngineError::InvalidArgument("oracle is null".to_string()))?;
                let offset_fn = oracle.offset_at.ok_or_else(|| {
                    EngineError::InvalidArgument("oracle.offset_at is null".to_string())
                })?;
                let infer = match oracle.after {
                    x if x == c::HEGEL_ZONE_AFTER_HOLD as u32 => false,
                    x if x == c::HEGEL_ZONE_AFTER_INFER as u32 => true,
                    other => {
                        return Err(EngineError::InvalidArgument(format!(
                            "oracle.after {other} is neither HEGEL_ZONE_AFTER_HOLD nor \
                         HEGEL_ZONE_AFTER_INFER"
                        )));
                    }
                };
                let user_data = oracle.user_data;
                let mut offset_at = |instant: i64| -> Result<ZoneType, EngineError> {
                    let mut callback_ctx = HegelContext {
                        last_error: String::new().into(),
                    };
                    let mut out = core::mem::MaybeUninit::<hegel_zone_type_t>::zeroed();
                    let rc = offset_fn(user_data, &mut callback_ctx, instant, out.as_mut_ptr());
                    if rc != 0 {
                        return Err(callback_error(
                            &format!("the oracle's offset_at({instant})"),
                            rc,
                            &callback_ctx,
                        ));
                    }
                    zone_type("the oracle's answer", out.as_ptr())
                };
                let mut next_transition = oracle.next_transition.map(|next_fn| {
                    move |after: i64| -> Result<Option<i64>, EngineError> {
                        let mut callback_ctx = HegelContext {
                            last_error: String::new().into(),
                        };
                        let (mut found, mut instant) = (0u8, 0i64);
                        let rc = next_fn(
                            user_data,
                            &mut callback_ctx,
                            after,
                            ptr::addr_of_mut!(found).cast::<bool>(),
                            &mut instant,
                        );
                        if rc != 0 {
                            return Err(callback_error(
                                &format!("the oracle's next_transition({after})"),
                                rc,
                                &callback_ctx,
                            ));
                        }
                        Ok((found != 0).then_some(instant))
                    }
                });
                s.add_oracle(
                    name,
                    Oracle {
                        offset_at: &mut offset_at,
                        next_transition: next_transition
                            .as_mut()
                            .map(|f| f as &mut dyn FnMut(i64) -> Result<Option<i64>, EngineError>),
                    },
                    ProbeRange {
                        first_year: oracle.first_year,
                        last_year: oracle.last_year,
                        infer,
                    },
                )
            },
        )
    }
}

/// Make a name of a source a link to another name of it, whose data then
/// applies to both. The target need not have data, or be known, yet.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a bad name, a link to itself, or the bundled
/// source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_add_link(
    ctx: *mut HegelContext,
    source: *mut HegelZoneSource,
    name: hegel_string_t,
    target: hegel_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_zone_source_add_link";
    let target = match unsafe { required_utf8_arg(ctx, FN, "target", target) } {
        Ok(target) => target,
        Err(rc) => return rc,
    };
    unsafe {
        zone_source_change(ctx, FN, source, ("name", name), |s, name| {
            s.add_link(name, &target)
        })
    }
}

/// Declare names a source knows whose data comes later: from its loader
/// the first time a draw or query needs it, or, without a loader, from an
/// `hegel_zone_source_add_*` call the frontend makes before drawing a zoned
/// datetime in that zone. A name the source already has keeps what it has.
///
/// Without callbacks (the Wasm build), a frontend declares every name,
/// draws a name with `hegel_generate_timezone` from a spec using the
/// source (which needs no data), adds that zone's data, and then draws the
/// datetime in that zone with `hegel_generate_zoned_datetime_for_zone`.
/// The two draws record the zone node and then the datetime nodes, the
/// sequence `hegel_generate_zoned_datetime` records in one, except that
/// each is wrapped in its own span.
///
/// Parameters:
/// `names`, `len`: `len` names, each as for `hegel_zone_source_add_tzif`.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a bad or NULL name, or the bundled source,
/// which leaves the source as it was.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_declare(
    ctx: *mut HegelContext,
    source: *mut HegelZoneSource,
    names: *const hegel_string_t,
    len: usize,
) -> hegel_result_t {
    const FN: &str = "hegel_zone_source_declare";
    clear_last_error(ctx);
    let names = match unsafe { names_from_c_array(ctx, FN, "names", names, len) } {
        Ok(names) => names,
        Err(rc) => return rc,
    };
    unsafe {
        zone_source_change(ctx, FN, source, ("", hegel_string_t::default()), |s, _| {
            s.declare(names.iter().map(String::as_str))
        })
    }
}

/// Supplies a zone source's data for a name the first time a draw or a
/// query needs it: called with the `user_data` given to
/// `hegel_zone_source_set_loader`, a fresh context, the source and the
/// name, it adds that name's zone (or a link) with the
/// `hegel_zone_source_add_*` functions, or adds nothing when it does not
/// know the name.
///
/// - `source` is borrowed: it is valid only until the loader returns, and
///   the loader must not free it or keep it. (To use the source later,
///   keep the handle `hegel_zone_source_new` returned.)
/// - `name`'s bytes are valid only until the loader returns.
/// - It is called from whichever thread draws or queries, so it must be
///   safe to call from any thread, possibly concurrently, and more than
///   once for one name when threads race.
/// - The engine holds no lock of the source during the call, so the loader
///   may call any `hegel_zone_source_*` function on `source`. When a draw
///   needs the data, the call happens inside that draw, with the test
///   case's state locked: the loader must not draw from or otherwise use a
///   `hegel_test_case_t`, and must not wait for a thread that does.
///
/// Returns 0 for success (whether or not it added anything). Any other
/// value fails the draw or query with `HEGEL_E_INVALID_ARG`, carrying the
/// message the loader set on `ctx` (with `hegel_context_set_error`, or by
/// a libhegel call that failed), or the value returned when it set none.
/// The return type is a plain `int32_t`, not `hegel_result_t`, so that no
/// value a callback returns is invalid.
#[allow(non_camel_case_types)]
pub type hegel_zone_loader_t = Option<
    unsafe extern "C" fn(
        user_data: *mut c_void,
        ctx: *mut HegelContext,
        source: *mut HegelZoneSource,
        name: hegel_string_t,
    ) -> i32,
>;

/// Releases what a zone source's loader keeps alive: called with the
/// `user_data` given to `hegel_zone_source_set_loader`, once, when the
/// engine drops that loader. See `hegel_zone_source_set_loader`.
#[allow(non_camel_case_types)]
pub type hegel_zone_loader_release_t = Option<unsafe extern "C" fn(user_data: *mut c_void)>;

struct CZoneLoader {
    loader: unsafe extern "C" fn(
        user_data: *mut c_void,
        ctx: *mut HegelContext,
        source: *mut HegelZoneSource,
        name: hegel_string_t,
    ) -> i32,
    user_data: *mut c_void,
    release: hegel_zone_loader_release_t,
}

// SAFETY: the loader's documented contract is that it and its release
// callback may be called with its `user_data` from any thread, the loader
// concurrently.
unsafe impl Send for CZoneLoader {}
unsafe impl Sync for CZoneLoader {}

impl Drop for CZoneLoader {
    fn drop(&mut self) {
        if let Some(release) = self.release {
            unsafe { release(self.user_data) };
        }
    }
}

impl crate::native::zone_source::ZoneLoader for CZoneLoader {
    fn load(&self, source: &Arc<ZoneSource>, name: &str) -> Result<(), EngineError> {
        let mut ctx = HegelContext {
            last_error: String::new().into(),
        };
        let mut handle = HegelZoneSource {
            source: Arc::clone(source),
        };
        let name_string = StoredString::from(name.to_string());
        let rc =
            unsafe { (self.loader)(self.user_data, &mut ctx, &mut handle, name_string.string) };
        if rc != 0 {
            return Err(callback_error(
                &format!("the zone source's loader for {name:?}"),
                rc,
                &ctx,
            ));
        }
        Ok(())
    }
}

/// Set the loader a zone source asks for the data of a name it lacks
/// (see `hegel_zone_loader_t`), or with a NULL `loader` remove it. A
/// declared name, and an undeclared one a spec's explicit list or a query
/// names, is loaded the first time it is needed; a name the loader adds
/// nothing for is known to be unknown from then on.
///
/// Parameters:
/// `loader`: The loader, or NULL for none.
/// `user_data`: Passed to every call of `loader` and to `release`. The
///   source keeps it (and `loader`) past this call, for as long as it
///   keeps the loader.
/// `release`: NULL, or a callback that frees what `user_data` keeps
///   alive. With a non-NULL `loader`, the engine calls `release(user_data)`
///   exactly once, when it drops the loader: when a later
///   `hegel_zone_source_set_loader` on the source replaces or removes it,
///   when the last reference to the source goes away (its handles freed,
///   no spec using it, and not the process's default), or before this call
///   returns when this call fails. It is never called while a call of
///   `loader` is in flight, so it may run later than the event that
///   dropped the loader, and on whichever thread finished last: it must be
///   safe to call from any thread, and like the loader it must not use a
///   `hegel_test_case_t`. A source that is still the process's default
///   when the process exits is never released. With a NULL `loader`,
///   `user_data` and `release` are ignored.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for the bundled source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_set_loader(
    ctx: *mut HegelContext,
    source: *mut HegelZoneSource,
    loader: hegel_zone_loader_t,
    user_data: *mut c_void,
    release: hegel_zone_loader_release_t,
) -> hegel_result_t {
    let loader = loader.map(|loader| {
        Arc::new(CZoneLoader {
            loader,
            user_data,
            release,
        }) as Arc<dyn crate::native::zone_source::ZoneLoader>
    });
    unsafe {
        zone_source_change(
            ctx,
            "hegel_zone_source_set_loader",
            source,
            ("", hegel_string_t::default()),
            |s, _| s.set_loader(loader),
        )
    }
}

/// Record which release of its database a source holds, such as the
/// `tzdata` package's `IANA_VERSION`. Failure output does not report it.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a string that is not UTF-8 or holds a NUL
/// byte, or the bundled source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_set_version(
    ctx: *mut HegelContext,
    source: *mut HegelZoneSource,
    version: hegel_string_t,
) -> hegel_result_t {
    unsafe {
        zone_source_change(
            ctx,
            "hegel_zone_source_set_version",
            source,
            ("version", version),
            |s, v| s.set_version(v),
        )
    }
}

/// Parameters:
/// `out_version`: Receives the release of a zone source's database: for
///   the bundled source the bundled release (as `hegel_tzdb_version`), for
///   another what `hegel_zone_source_set_version` recorded, or an empty
///   string when nothing was. A string valid for the program's lifetime.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a NULL `out_version`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_version(
    ctx: *mut HegelContext,
    source: *const HegelZoneSource,
    out_version: *mut hegel_string_t,
) -> hegel_result_t {
    unsafe {
        zone_source_read(ctx, "hegel_zone_source_version", source, out_version, |s| {
            Ok(static_c_string(s.version()))
        })
    }
}

/// Shared body of the `hegel_zone_source_*` readers: resolve the handle,
/// require a non-null `out`, and write what `read` returns to `*out`,
/// reporting what it rejects as `HEGEL_E_INVALID_ARG`.
unsafe fn zone_source_read<T>(
    ctx: *mut HegelContext,
    fn_name: &str,
    source: *const HegelZoneSource,
    out: *mut T,
    read: impl FnOnce(&ZoneSource) -> Result<T, EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(handle) = (unsafe { source.as_ref() }) else {
        set_last_error(ctx, &format!("{fn_name}: source pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    if out.is_null() {
        set_last_error(ctx, &format!("{fn_name}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    match read(&handle.source) {
        Ok(value) => {
            unsafe { *out = value };
            HEGEL_OK
        }
        Err(e) => translate_construct_error(ctx, named(fn_name, e)),
    }
}

/// Parameters:
/// `out_count`: Receives how many names the source knows: for the bundled
///   source every name of the bundled database, links and legacy names
///   included; for another every name it was given data for or had
///   declared. Read the names with `hegel_zone_source_name`, and what each
///   is with `hegel_timezone_info_in`.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a NULL `out_count`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_name_count(
    ctx: *mut HegelContext,
    source: *const HegelZoneSource,
    out_count: *mut usize,
) -> hegel_result_t {
    unsafe {
        zone_source_read(
            ctx,
            "hegel_zone_source_name_count",
            source,
            out_count,
            |s| Ok(s.name_count()?),
        )
    }
}

/// Parameters:
/// `index`: Which of the source's names, from 0 to one less than
///   `hegel_zone_source_name_count` reports. The names are in ascending
///   byte order, so an index stands for the same name until the source's
///   names change.
/// `out_name`: Receives the name, as a string valid for the program's
///   lifetime.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `source`, or
/// `HEGEL_E_INVALID_ARG` for a NULL `out_name` or an `index` past the
/// source's last name.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zone_source_name(
    ctx: *mut HegelContext,
    source: *const HegelZoneSource,
    index: usize,
    out_name: *mut hegel_string_t,
) -> hegel_result_t {
    unsafe {
        zone_source_read(ctx, "hegel_zone_source_name", source, out_name, |s| {
            Ok(static_c_string(s.name_at(index)?))
        })
    }
}

/// Set the process-wide default zone source: the one a time zone spec
/// reads when `hegel_timezone_spec_new` creates it or
/// `hegel_timezone_spec_set_source` resets it to NULL, and the one
/// `hegel_timezone_resolve`, `hegel_timezone_offset_at`,
/// `hegel_timezone_info`, their `_in` forms given a NULL source and
/// `hegel_generate_zoned_datetime_for_zone` given a NULL source ask at the
/// time of the call. Until a frontend sets one it is the bundled database;
/// NULL restores it. A frontend sets its standard library's database once,
/// at startup; specs created earlier keep the source they read.
///
/// Returns `HEGEL_OK`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_set_default_zone_source(
    ctx: *mut HegelContext,
    source: *const HegelZoneSource,
) -> hegel_result_t {
    clear_last_error(ctx);
    let source = unsafe { source.as_ref() }.map(|handle| Arc::clone(&handle.source));
    crate::native::zone_source::set_default_source(source);
    HEGEL_OK
}

/// Set the message a callback reports through the context libhegel passed
/// it (a zone source's loader or oracle), for the error libhegel raises
/// when the callback returns a failure code.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a message that is not
/// UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_context_set_error(
    ctx: *mut HegelContext,
    message: hegel_string_t,
) -> hegel_result_t {
    match unsafe { message.as_str() } {
        Ok(message) => {
            set_last_error(ctx, message);
            HEGEL_OK
        }
        Err(e) => {
            set_last_error(ctx, &format!("hegel_context_set_error: message {e}"));
            HEGEL_E_INVALID_ARG
        }
    }
}

/// The allowed names of a time zone draw
///
/// Build one with `hegel_timezone_spec_new`, which allows every name of
/// the process's default zone source (the bundled database unless
/// `hegel_set_default_zone_source` set another) with link names in and
/// legacy names out, change it with the `hegel_timezone_spec_set_*`
/// setters, check it with `hegel_timezone_spec_validate`, and free it with
/// `hegel_timezone_spec_free` once no draws will use it again.
///
/// The setters may be called in any order: each checks only its own
/// argument. What depends on several settings together (an explicit name
/// the source lacks when opaque names are not accepted, a set with no
/// name at all) is checked once, by `hegel_timezone_spec_validate` or by
/// the first draw after the last setter, and that is also when the
/// source's names are read and the source is asked about each (which may
/// call its loader). A frontend calls `hegel_timezone_spec_validate` when
/// it builds its generator, after the setters, to report a bad
/// configuration there rather than at the first draw.
///
/// A spec may be validated and drawn from by any number of test cases and
/// threads at once; each setter call requires exclusive access.
pub struct HegelTimezoneSpec {
    spec: crate::native::draws::timezone::TimeZoneSpec,
}

/// Create a time zone spec allowing every name of the process's default
/// zone source, with link names such as `Asia/Calcutta` included, legacy
/// names such as `EST5EDT` excluded and `Etc/Unknown` excluded. The spec
/// reads which source is the default now, and keeps it whatever
/// `hegel_set_default_zone_source` does later; it reads that source's
/// names when it is first validated or drawn from.
///
/// On success writes a caller-owned handle into `*out_spec` (release with
/// `hegel_timezone_spec_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_spec`. It cannot otherwise fail:
/// it does not read the source's names or call its loader.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_new(
    ctx: *mut HegelContext,
    out_spec: *mut *mut HegelTimezoneSpec,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_spec.is_null() {
        set_last_error(ctx, "hegel_timezone_spec_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let spec = HegelTimezoneSpec {
        spec: crate::native::draws::timezone::TimeZoneSpec::new(),
    };
    unsafe { *out_spec = into_raw_send_sync(spec) };
    HEGEL_OK
}

/// Free a spec previously returned by `hegel_timezone_spec_new`. Safe to
/// call with NULL (a no-op that returns `HEGEL_OK`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_free(
    ctx: *mut HegelContext,
    spec: *mut HegelTimezoneSpec,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !spec.is_null() {
        drop(unsafe { Box::from_raw(spec) });
    }
    HEGEL_OK
}

/// Shared prologue of the `hegel_timezone_spec_set_*` setters: resolve
/// the handle and apply `set`, reporting an argument it rejects as
/// `HEGEL_E_INVALID_ARG`.
unsafe fn timezone_spec_set(
    ctx: *mut HegelContext,
    fn_name: &str,
    spec: *mut HegelTimezoneSpec,
    set: impl FnOnce(&mut crate::native::draws::timezone::TimeZoneSpec) -> Result<(), EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(handle) = (unsafe { spec.as_mut() }) else {
        set_last_error(ctx, &format!("{fn_name}: spec pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    match set(&mut handle.spec) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, named(fn_name, e)),
    }
}

/// Restrict the draw to an explicit list of names.
///
/// Parameters:
/// `names`, `len`: `len` names, each exactly as the spec's zone source
///   spells it (the bundled database as IANA does), or `Etc/Unknown`. The
///   link and legacy flags do not apply to an explicit list. Whether the
///   source knows each name is checked when the spec is validated or
///   first drawn from, not here: a name it lacks is then an argument
///   error unless `hegel_timezone_spec_set_opaque` accepted it.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` for an empty list or a NULL or non-UTF-8 name,
/// which leaves the spec as it was.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_set_names(
    ctx: *mut HegelContext,
    spec: *mut HegelTimezoneSpec,
    names: *const hegel_string_t,
    len: usize,
) -> hegel_result_t {
    const FN: &str = "hegel_timezone_spec_set_names";
    clear_last_error(ctx);
    let names = match unsafe { names_from_c_array(ctx, FN, "names", names, len) } {
        Ok(names) => names,
        Err(rc) => return rc,
    };
    unsafe { timezone_spec_set(ctx, FN, spec, |s| s.set_names(names)) }
}

/// Whether the default set includes link names such as `Asia/Calcutta`
/// (on by default).
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_set_links(
    ctx: *mut HegelContext,
    spec: *mut HegelTimezoneSpec,
    links: bool,
) -> hegel_result_t {
    unsafe {
        timezone_spec_set(ctx, "hegel_timezone_spec_set_links", spec, |s| {
            s.set_links(links);
            Ok(())
        })
    }
}

/// Whether the default set includes legacy names such as `EST5EDT` and
/// `US/Eastern` (off by default).
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_set_legacy(
    ctx: *mut HegelContext,
    spec: *mut HegelTimezoneSpec,
    legacy: bool,
) -> hegel_result_t {
    unsafe {
        timezone_spec_set(ctx, "hegel_timezone_spec_set_legacy", spec, |s| {
            s.set_legacy(legacy);
            Ok(())
        })
    }
}

/// Whether `Etc/Unknown`, the zone with a known instant and an unknown
/// offset, is drawn (off by default).
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_set_unknown(
    ctx: *mut HegelContext,
    spec: *mut HegelTimezoneSpec,
    unknown: bool,
) -> hegel_result_t {
    unsafe {
        timezone_spec_set(ctx, "hegel_timezone_spec_set_unknown", spec, |s| {
            s.set_unknown(unknown);
            Ok(())
        })
    }
}

/// Whether a name in an explicit list that the spec's zone source lacks
/// is accepted as an opaque zone (off by default): one the frontend's own
/// database knows, drawn like any other name but evaluated like
/// `Etc/Unknown`, with its civil time read as UTC and an unknown offset.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`.
/// Turning it off while the explicit list holds a name the source lacks
/// is reported when the spec is next validated or drawn from.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_set_opaque(
    ctx: *mut HegelContext,
    spec: *mut HegelTimezoneSpec,
    opaque: bool,
) -> hegel_result_t {
    unsafe {
        timezone_spec_set(ctx, "hegel_timezone_spec_set_opaque", spec, |s| {
            s.set_opaque(opaque);
            Ok(())
        })
    }
}

/// Draw from, and evaluate with the zone data of, a zone source rather
/// than the process's default: the names it knows, filtered by the link
/// and legacy flags or intersected with an explicit list, with each name's
/// data loaded from the source when a zoned datetime is drawn in it.
///
/// Parameters:
/// `source`: The source, which the spec keeps alive; NULL for the
///   process's default zone source as it is now.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_HANDLE` for a NULL `spec`. The
/// source is not read here: a name of the spec's explicit list that it
/// lacks, a source whose names leave nothing to draw and a failure to
/// load a name's data are reported when the spec is next validated or
/// drawn from.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_set_source(
    ctx: *mut HegelContext,
    spec: *mut HegelTimezoneSpec,
    source: *const HegelZoneSource,
) -> hegel_result_t {
    let source = unsafe { source.as_ref() }.map(|handle| Arc::clone(&handle.source));
    unsafe {
        timezone_spec_set(ctx, "hegel_timezone_spec_set_source", spec, |s| {
            s.set_source(source);
            Ok(())
        })
    }
}

/// Check a time zone spec's settings against each other and against its
/// zone source, as the first draw from it would: read the source's names
/// (calling its loader for a name whose data it needs to describe) and
/// build the set of allowed names. A spec that validates keeps what it
/// built until a setter is next called, so draws from it do not read the
/// source's names again; one that does not is checked again by the next
/// call or draw.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` when the explicit list holds a name the source
/// lacks and opaque names are not accepted, when no name is allowed (the
/// source has none that the link and legacy flags admit), or when the
/// source's loader fails.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_timezone_spec_validate(
    ctx: *mut HegelContext,
    spec: *const HegelTimezoneSpec,
) -> hegel_result_t {
    const FN: &str = "hegel_timezone_spec_validate";
    clear_last_error(ctx);
    let Some(handle) = (unsafe { spec.as_ref() }) else {
        set_last_error(ctx, &format!("{FN}: spec pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    match handle.spec.validate() {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, named(FN, e)),
    }
}

/// `e` with the name of the C function reporting it in front of an
/// argument error's message.
fn ds_named(fn_name: &str, e: DataSourceError) -> DataSourceError {
    match e {
        DataSourceError::InvalidArgument(message) => {
            DataSourceError::InvalidArgument(format!("{fn_name}: {message}"))
        }
        other => other,
    }
}

/// Draw a time zone name allowed by `spec`.
///
/// Parameters:
/// `spec`: A spec built by `hegel_timezone_spec_new`.
/// `out_result`: Receives the name as a libhegel-allocated
///   `hegel_owned_string_t`; release with `hegel_owned_string_free`.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
/// for a spec `hegel_timezone_spec_validate` rejects, which a spec that
/// has not been validated since its last setter reports here.
///
/// Half the draws are uniform over the allowed names and half weighted by
/// the zones' feature tags, so that zones with a rare feature are drawn
/// at a rate a short run reaches. Shrinks down the rank ladder
/// `hegel_timezone_info_in` reports for the spec's source, to `UTC` when
/// it is allowed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_timezone(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    spec: *const HegelTimezoneSpec,
    out_result: *mut hegel_owned_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_generate_timezone";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let Some(spec) = (unsafe { spec.as_ref() }) else {
        set_last_error(ctx, &format!("{FN}: spec handle is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_result.is_null() {
        set_last_error(ctx, &format!("{FN}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    if let Err(e) = spec.spec.validate() {
        return translate_construct_error(ctx, named(FN, e));
    }
    match tc.stream.generate_timezone(&spec.spec) {
        Ok(s) => unsafe { write_string_result(out_result, s) },
        Err(e) => translate_ds_error(ctx, ds_named(FN, e)),
    }
}

/// What a zoned datetime draw does with a wall time the clocks skipped;
/// see `hegel_zoned_spec_set_imaginary`.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_imaginary_t {
    /// Report it, with kind `HEGEL_TIMEZONE_KIND_GAP`.
    HEGEL_IMAGINARY_ALLOW = 0,
    /// Draw another wall time, or move a replayed one past the gap.
    HEGEL_IMAGINARY_AVOID = 1,
}

/// Which instant a zoned datetime draw means by a wall time the clocks
/// repeated; see `hegel_zoned_spec_set_ambiguous`.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_ambiguous_t {
    /// Either, decided by a drawn fold.
    HEGEL_AMBIGUOUS_BOTH = 0,
    /// The earlier.
    HEGEL_AMBIGUOUS_EARLIER = 1,
    /// The later.
    HEGEL_AMBIGUOUS_LATER = 2,
}

/// The bounds and policies of a zoned datetime draw
///
/// Build one with `hegel_zoned_spec_new`, whose defaults are the whole
/// civil range of years `[-999999, 999999]` on the wall clock, nanosecond
/// precision, gap times allowed and both folds drawn; change it with the
/// `hegel_zoned_spec_set_*` setters, check it with
/// `hegel_zoned_spec_validate` and free it with `hegel_zoned_spec_free`.
///
/// The setters may be called in any order: each checks only its own
/// arguments. What depends on several settings together (bounds of both
/// kinds, bounds that hold no value at the precision) is checked by
/// `hegel_zoned_spec_validate` and by every draw. A frontend calls
/// `hegel_zoned_spec_validate` when it builds its generator, after the
/// setters, to report a bad configuration there rather than at the first
/// draw.
///
/// A spec may be validated and drawn from by any number of test cases and
/// threads at once; each setter call requires exclusive access.
pub struct HegelZonedSpec {
    settings: crate::native::draws::zoned::ZonedSettings,
}

/// Create a zoned datetime spec with every option at its default (see
/// `hegel_zoned_spec_t`).
///
/// On success writes a caller-owned handle into `*out_spec` (release with
/// `hegel_zoned_spec_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_spec`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zoned_spec_new(
    ctx: *mut HegelContext,
    out_spec: *mut *mut HegelZonedSpec,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_spec.is_null() {
        set_last_error(ctx, "hegel_zoned_spec_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let spec = Box::new(HegelZonedSpec {
        settings: crate::native::draws::zoned::ZonedSettings::default(),
    });
    unsafe { *out_spec = Box::into_raw(spec) };
    HEGEL_OK
}

/// Free a spec previously returned by `hegel_zoned_spec_new`. Safe to
/// call with NULL (a no-op that returns `HEGEL_OK`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zoned_spec_free(
    ctx: *mut HegelContext,
    spec: *mut HegelZonedSpec,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !spec.is_null() {
        drop(unsafe { Box::from_raw(spec) });
    }
    HEGEL_OK
}

/// Shared prologue of the `hegel_zoned_spec_set_*` setters: resolve the
/// handle and apply `set`, which leaves the settings as they were when it
/// rejects its arguments, reported as `HEGEL_E_INVALID_ARG`.
unsafe fn zoned_spec_set(
    ctx: *mut HegelContext,
    fn_name: &str,
    spec: *mut HegelZonedSpec,
    set: impl FnOnce(&mut crate::native::draws::zoned::ZonedSettings) -> Result<(), EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(handle) = (unsafe { spec.as_mut() }) else {
        set_last_error(ctx, &format!("{fn_name}: spec pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    match set(&mut handle.settings) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, named(fn_name, e)),
    }
}

/// Bound the draw on the wall clock of whatever zone is drawn. A spec is
/// bounded on the wall clock or on the instant, not both: one given both
/// kinds of bounds fails validation, and so does one whose civil bounds
/// hold no value at its precision.
///
/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds on the civil datetime, as
///   for `hegel_generate_datetime`.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` for invalid or inverted bounds, which leaves the
/// spec as it was.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zoned_spec_set_civil_bounds(
    ctx: *mut HegelContext,
    spec: *mut HegelZonedSpec,
    min_value: hegel_datetime_t,
    max_value: hegel_datetime_t,
) -> hegel_result_t {
    unsafe {
        zoned_spec_set(ctx, "hegel_zoned_spec_set_civil_bounds", spec, |s| {
            s.set_civil_bounds(rust_datetime(&min_value), rust_datetime(&max_value))
        })
    }
}

/// Bound the draw on the instant. A spec is bounded on the wall clock or
/// on the instant, not both: one given both kinds of bounds fails
/// validation.
///
/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds on the instant, each with
///   `second` in the civil range of years `[-999999, 999999]` and
///   `nanosecond` at most 999999999.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` for invalid or inverted bounds, which leaves the
/// spec as it was.
///
/// Whether the bounds hold a value at the spec's precision is checked
/// where it can be. At a precision of a second or finer it is the same in
/// every zone, since every UTC offset is a whole number of seconds: a
/// spec whose bounds hold no instant that is a whole number of units
/// (`{0, 1}` to `{0, 999}` at microseconds, say) fails validation. At
/// minutes and hours it depends on the drawn zone's offset: a draw whose
/// zone has no value rejects the test case, and one for which no allowed
/// zone has any fails with `HEGEL_E_INVALID_ARG`.
///
/// The bounds become a wall-clock window in the drawn zone, clamped to
/// the civil range; when that window holds no value at the precision, or
/// spans at most a day and lies within two days of a transition, the draw
/// picks the instant directly from the values in the bounds (the wall
/// times at the precision of each stretch of constant offset, the repeat
/// the ambiguous policy excludes left out, and the skipped wall times of
/// a gap included unless avoided) and reports it. Otherwise a wall time
/// whose instant falls outside the bounds (a fold on the wrong side of a
/// bound) rejects the test case, which can only happen within one
/// transition's width of a bound.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zoned_spec_set_instant_bounds(
    ctx: *mut HegelContext,
    spec: *mut HegelZonedSpec,
    min_value: hegel_timestamp_t,
    max_value: hegel_timestamp_t,
) -> hegel_result_t {
    unsafe {
        zoned_spec_set(ctx, "hegel_zoned_spec_set_instant_bounds", spec, |s| {
            s.set_instant_bounds(rust_timestamp(&min_value), rust_timestamp(&max_value))
        })
    }
}

/// Set the unit the time part is counted in.
///
/// Parameters:
/// `precision`: A `hegel_precision_t` value; the drawn time of day is a
///   whole number of these units, and shrinks toward midnight in them.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` for an unknown precision. A precision at which
/// the spec's civil bounds hold no value fails validation, and so does a
/// precision of a second or finer at which its instant bounds hold none;
/// see `hegel_zoned_spec_set_instant_bounds`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zoned_spec_set_precision(
    ctx: *mut HegelContext,
    spec: *mut HegelZonedSpec,
    precision: u32,
) -> hegel_result_t {
    unsafe {
        zoned_spec_set(ctx, "hegel_zoned_spec_set_precision", spec, |s| {
            s.precision = precision_of(precision)?;
            Ok(())
        })
    }
}

/// Set what the draw does with a wall time the clocks skipped.
///
/// Parameters:
/// `imaginary`: A `hegel_imaginary_t` value. Under
///   `HEGEL_IMAGINARY_ALLOW` (the default) such a time is reported with
///   kind `HEGEL_TIMEZONE_KIND_GAP`, both offsets and the instant it
///   resolves to with the pre-transition offset; under
///   `HEGEL_IMAGINARY_AVOID` the draw redraws such a time while generating,
///   and a replayed or shrunk value that lands in a gap (or one on a day
///   the clocks skipped entirely) is moved to the first wall time after
///   the gap, or when that lies past the bounds to the last wall time
///   before it, as a transform of the drawn value; when neither lies
///   within the bounds, which then lie within the gap, the zone has no
///   value in the bounds (see `hegel_generate_zoned_datetime`).
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` for an unknown policy.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zoned_spec_set_imaginary(
    ctx: *mut HegelContext,
    spec: *mut HegelZonedSpec,
    imaginary: u32,
) -> hegel_result_t {
    use crate::native::draws::zoned::Imaginary;
    use hegel_imaginary_t as c;
    unsafe {
        zoned_spec_set(ctx, "hegel_zoned_spec_set_imaginary", spec, |s| {
            s.imaginary = match imaginary {
                x if x == c::HEGEL_IMAGINARY_ALLOW as u32 => Imaginary::Allow,
                x if x == c::HEGEL_IMAGINARY_AVOID as u32 => Imaginary::Avoid,
                _ => {
                    return Err(EngineError::InvalidArgument(format!(
                        "unknown policy {imaginary}"
                    )));
                }
            };
            Ok(())
        })
    }
}

/// Set which instant the draw means by a wall time the clocks repeated.
///
/// Parameters:
/// `ambiguous`: A `hegel_ambiguous_t` value. Under `HEGEL_AMBIGUOUS_BOTH`
///   (the default) a fold is drawn, shrinking to the earlier instant;
///   under `HEGEL_AMBIGUOUS_EARLIER` or `HEGEL_AMBIGUOUS_LATER` that
///   instant is meant and no fold is drawn.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` for an unknown policy.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zoned_spec_set_ambiguous(
    ctx: *mut HegelContext,
    spec: *mut HegelZonedSpec,
    ambiguous: u32,
) -> hegel_result_t {
    use crate::native::draws::zoned::Ambiguous;
    use hegel_ambiguous_t as c;
    unsafe {
        zoned_spec_set(ctx, "hegel_zoned_spec_set_ambiguous", spec, |s| {
            s.ambiguous = match ambiguous {
                x if x == c::HEGEL_AMBIGUOUS_BOTH as u32 => Ambiguous::Both,
                x if x == c::HEGEL_AMBIGUOUS_EARLIER as u32 => Ambiguous::Earlier,
                x if x == c::HEGEL_AMBIGUOUS_LATER as u32 => Ambiguous::Later,
                _ => {
                    return Err(EngineError::InvalidArgument(format!(
                        "unknown policy {ambiguous}"
                    )));
                }
            };
            Ok(())
        })
    }
}

/// Check a zoned datetime spec's settings against each other, as every
/// draw from it does.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` when the spec was given both civil bounds and
/// instant bounds, when its civil bounds hold no value at its precision,
/// or when its instant bounds hold none at a precision of a second or
/// finer. Instant bounds at a precision of minutes or hours are not
/// checked here, since whether they hold a value depends on the zone
/// drawn; see `hegel_zoned_spec_set_instant_bounds`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_zoned_spec_validate(
    ctx: *mut HegelContext,
    spec: *const HegelZonedSpec,
) -> hegel_result_t {
    const FN: &str = "hegel_zoned_spec_validate";
    clear_last_error(ctx);
    let Some(handle) = (unsafe { spec.as_ref() }) else {
        set_last_error(ctx, &format!("{FN}: spec pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    match handle.settings.spec() {
        Ok(_) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, named(FN, e)),
    }
}

/// A drawn zoned datetime: the wall-clock time `civil` in the zone the
/// draw reports or was given, resolved as `hegel_timezone_resolve_in`
/// resolves it against the zone source drawn from.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_zoned_datetime_t {
    pub civil: hegel_datetime_t,
    /// The offset in force at `timestamp`; 0 when not `offset_known`.
    pub offset_seconds: i32,
    /// False for `Etc/Unknown` and for an opaque zone.
    pub offset_known: bool,
    /// Which instant of a repeated wall time the value means (the later
    /// when set); false for a unique or skipped wall time.
    pub fold: bool,
    /// A `hegel_timezone_kind_t`, 32 bits wide.
    pub kind: hegel_timezone_kind_t,
    /// For a gap or fold, the offsets before and after the transition;
    /// both `offset_seconds` otherwise.
    pub offset_before: i32,
    pub offset_after: i32,
    /// The resolved instant: the unique one, the one `fold` picks, or for
    /// a gap the wall time read with `offset_before`.
    pub timestamp: hegel_timestamp_t,
}

fn c_zoned_datetime(z: &crate::native::draws::zoned::ZonedDateTime) -> hegel_zoned_datetime_t {
    use crate::native::timezone::Kind;
    hegel_zoned_datetime_t {
        civil: hegel_datetime_t {
            date: c_date(z.civil.date),
            time: c_time(z.civil.time),
        },
        offset_seconds: z.offset_seconds,
        offset_known: z.offset_known,
        fold: z.fold,
        kind: match z.kind {
            Kind::Unique => hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_UNIQUE,
            Kind::Gap => hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_GAP,
            Kind::Fold => hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_FOLD,
        },
        offset_before: z.offset_before,
        offset_after: z.offset_after,
        timestamp: hegel_timestamp_t {
            second: z.timestamp.second,
            nanosecond: z.timestamp.nanosecond,
        },
    }
}

/// Draw a zoned datetime in a zone allowed by `tz_spec` within
/// `zoned_spec`'s bounds.
///
/// Parameters:
/// `tz_spec`: A spec built by `hegel_timezone_spec_new`.
/// `zoned_spec`: A spec built by `hegel_zoned_spec_new`.
/// `out_value`: Receives the value; see `hegel_zoned_datetime_t`.
/// `out_zone`: Receives the zone name as a libhegel-allocated
///   `hegel_owned_string_t`; release with `hegel_owned_string_free`.
///
/// Returns:
/// - `HEGEL_OK` with the value written.
/// - `HEGEL_E_STOP_TEST` as any draw does.
/// - `HEGEL_E_ASSUME`, rejecting the test case, when the drawn zone has
///   no value in the bounds but another allowed zone does (instant
///   bounds holding no wall time of that zone at a precision of minutes
///   or hours, civil bounds whose instants in that zone all lie outside
///   the range of `hegel_timestamp_t`, or under `HEGEL_IMAGINARY_AVOID`
///   bounds that lie within a gap of that zone), or when the drawn wall
///   time's instant falls outside instant bounds (a fold on the wrong
///   side of a bound). As after any `HEGEL_E_ASSUME`, the frontend
///   abandons the test case.
/// - `HEGEL_E_INVALID_ARG` for a spec `hegel_timezone_spec_validate` or
///   `hegel_zoned_spec_validate` rejects, for bounds in which no allowed
///   zone has a value, for a drawn name the source declared but has no
///   data for and no loader to ask, and for a loader that fails or
///   supplies no data for a declared name.
/// - `HEGEL_E_INVALID_HANDLE` for a NULL spec.
///
/// The draw is a zone, then a wall-clock time within the bounds in that
/// zone, then the fold when the wall time is ambiguous. One draw in
/// twenty on average targets a transition of the zone or one of the
/// instants every zone targets (the Unix epoch, 2000-01-01, the 32-bit
/// boundaries, the leap-second boundaries and jiff's extremes), drawing
/// within a second, an hour or a day of it, which is how gap times, both
/// folds and the exact boundary instants are reached. A frontend builds
/// its native value from `civil`, the zone name and `fold`, or for a gap
/// from `timestamp`, rather than from the offsets, so that a newer
/// database on its side changes what a value means but never makes it
/// invalid. Shrinks down the zone ladder, then toward 2000-01-01T00:00
/// within the bounds, preferring a unique wall time to a repeated one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_zoned_datetime(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    tz_spec: *const HegelTimezoneSpec,
    zoned_spec: *const HegelZonedSpec,
    out_value: *mut hegel_zoned_datetime_t,
    out_zone: *mut hegel_owned_string_t,
) -> hegel_result_t {
    const FN: &str = "hegel_generate_zoned_datetime";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let Some(tz_spec) = (unsafe { tz_spec.as_ref() }) else {
        set_last_error(ctx, &format!("{FN}: time zone spec handle is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    let Some(zoned_spec) = (unsafe { zoned_spec.as_ref() }) else {
        set_last_error(ctx, &format!("{FN}: zoned spec handle is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_value.is_null() || out_zone.is_null() {
        set_last_error(ctx, &format!("{FN}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    let spec = match tz_spec
        .spec
        .validate()
        .and_then(|()| zoned_spec.settings.spec())
    {
        Ok(spec) => spec,
        Err(e) => return translate_construct_error(ctx, named(FN, e)),
    };
    match tc.stream.generate_zoned_datetime(&tz_spec.spec, &spec) {
        Ok(z) => unsafe {
            *out_value = c_zoned_datetime(&z);
            write_string_result(out_zone, z.zone)
        },
        Err(e) => translate_ds_error(ctx, ds_named(FN, e)),
    }
}

/// Draw a zoned datetime within `zoned_spec`'s bounds in a zone the
/// caller names, for a frontend that chose the zone some other way (from
/// a generator of its own, say): the draw `hegel_generate_zoned_datetime`
/// makes once it has drawn its zone. It records the choices that draw
/// records after the zone (the wall-clock time and, when the wall time is
/// ambiguous, the fold) and no choice for the zone, so the caller's own
/// draw of the name is what replays and shrinks it.
///
/// Parameters:
/// `source`: The zone source `name` is resolved against, or NULL for the
///   process's default zone source as it is at this call.
/// `name`: A name the source knows, exactly as it spells it, or
///   `Etc/Unknown`, in which the civil time is read as UTC with an
///   unknown offset. The name's data is loaded through the source's
///   loader if the source does not have it yet.
/// `zoned_spec`: A spec built by `hegel_zoned_spec_new`.
/// `out_value`: Receives the value; see `hegel_zoned_datetime_t`. The
///   zone is `name`.
///
/// Returns:
/// - `HEGEL_OK` with the value written.
/// - `HEGEL_E_STOP_TEST` as any draw does.
/// - `HEGEL_E_ASSUME`, rejecting the test case, when the zone has no
///   value in the bounds (instant bounds holding no wall time of the
///   zone at a precision of minutes or hours, civil bounds whose
///   instants in the zone all lie outside the range of
///   `hegel_timestamp_t`, or under `HEGEL_IMAGINARY_AVOID` bounds that
///   lie within a gap of the zone), or when the drawn wall time's
///   instant falls outside instant bounds. It is never an argument error
///   for this zone to have no value where another might, since the
///   engine cannot see what other zones the caller might have named.
/// - `HEGEL_E_INVALID_ARG` for a name the source does not know (the
///   message names it; it is never drawn as an opaque zone), a name that
///   is not UTF-8, a spec `hegel_zoned_spec_validate` rejects, a NULL
///   `out_value`, a name the source declared but has no data for and no
///   loader to ask, and a loader that fails or supplies no data.
/// - `HEGEL_E_INVALID_HANDLE` for a NULL `zoned_spec`.
///
/// Targets and shrinks as `hegel_generate_zoned_datetime` does within one
/// zone.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_zoned_datetime_for_zone(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    source: *const HegelZoneSource,
    name: hegel_string_t,
    zoned_spec: *const HegelZonedSpec,
    out_value: *mut hegel_zoned_datetime_t,
) -> hegel_result_t {
    const FN: &str = "hegel_generate_zoned_datetime_for_zone";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let Some(zoned_spec) = (unsafe { zoned_spec.as_ref() }) else {
        set_last_error(ctx, &format!("{FN}: zoned spec handle is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    let name = match unsafe { name.as_str() } {
        Ok(name) => name,
        Err(message) => {
            set_last_error(ctx, &format!("{FN}: name {message}"));
            return HEGEL_E_INVALID_ARG;
        }
    };
    if out_value.is_null() {
        set_last_error(ctx, &format!("{FN}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    let source = unsafe { source_or_default(source) };
    let prepared = zoned_spec
        .settings
        .spec()
        .and_then(|spec| Ok((spec, known_timezone(&source, name)?)));
    let (spec, zone) = match prepared {
        Ok(prepared) => prepared,
        Err(e) => return translate_construct_error(ctx, named(FN, e)),
    };
    match tc.stream.generate_zoned_datetime_in(name, zone, &spec) {
        Ok(z) => {
            unsafe { *out_value = c_zoned_datetime(&z) };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, ds_named(FN, e)),
    }
}

/// Draw an instant in `[min_value, max_value]`.
///
/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds, each with `second` in the
///   civil range of years `[-999999, 999999]` and `nanosecond` at most
///   999999999.
/// `precision`: A `hegel_precision_t` value; the drawn instant is a whole
///   number of these units since the epoch.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
/// for invalid or inverted bounds, an unknown precision or bounds holding
/// no value at it.
///
/// Shrinks toward 2000-01-01T00:00:00Z, or the nearest bound when that is
/// out of range. One draw in twenty on average targets an interesting
/// instant in the bounds: a bound, the Unix epoch and its neighbours,
/// 2000-01-01, the 32-bit and 64-bit second and nanosecond boundaries,
/// the leap-second boundaries, the leap days of the century rules, jiff's
/// extremes or a transition of any bundled time zone.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_timestamp(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_value: hegel_timestamp_t,
    max_value: hegel_timestamp_t,
    precision: u32,
    out_value: *mut hegel_timestamp_t,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_timestamp",
            out_value.is_null(),
            |tc| {
                let precision = rust_precision("hegel_generate_timestamp", precision)
                    .map_err(|e| DataSourceError::InvalidArgument(e.to_string()))?;
                tc.stream.generate_timestamp(
                    rust_timestamp(&min_value),
                    rust_timestamp(&max_value),
                    precision,
                )
            },
            |t| {
                *out_value = hegel_timestamp_t {
                    second: t.second,
                    nanosecond: t.nanosecond,
                }
            },
        )
    }
}

/// The values a UTC offset draw restricts itself to; see
/// `hegel_generate_offset`.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_offset_granularity_t {
    HEGEL_OFFSET_GRANULARITY_HOURS = 0,
    HEGEL_OFFSET_GRANULARITY_QUARTER_HOURS = 1,
    HEGEL_OFFSET_GRANULARITY_MINUTES = 2,
    HEGEL_OFFSET_GRANULARITY_SECONDS = 3,
}

/// Check the arguments of a `hegel_generate_timestamp` call without
/// drawing; see `hegel_validate_date`.
///
/// Parameters:
/// `min_value` / `max_value` / `precision`: As for
///   `hegel_generate_timestamp`.
///
/// Returns `HEGEL_OK` when `hegel_generate_timestamp` accepts these
/// arguments, and otherwise `HEGEL_E_INVALID_ARG` with the message that
/// draw would report: for a bound outside the civil range or with an
/// invalid nanosecond, for inverted bounds, for an unknown precision
/// (reported under this function's name) and for bounds holding no value
/// at the precision.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_validate_timestamp(
    ctx: *mut HegelContext,
    min_value: hegel_timestamp_t,
    max_value: hegel_timestamp_t,
    precision: u32,
) -> hegel_result_t {
    validate_arguments(ctx, || {
        let precision = rust_precision("hegel_validate_timestamp", precision)?;
        crate::native::draws::scalar::timestamp_bounds(
            &rust_timestamp(&min_value),
            &rust_timestamp(&max_value),
            precision,
        )?;
        Ok(())
    })
}

/// A drawn UTC offset: `seconds` east of UT, 0 when not `known`.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_offset_t {
    pub seconds: i32,
    pub known: bool,
}

/// Draw a UTC offset in `[min_seconds, max_seconds]`.
///
/// Parameters:
/// `min_seconds` / `max_seconds`: Inclusive bounds in seconds east of
///   UT, each within ±93599 (25:59:59).
/// `granularity`: A `hegel_offset_granularity_t` value; the drawn offset
///   is a whole number of hours, quarter-hours, minutes or seconds.
/// `allow_unknown`: Whether the draw may yield the unknown offset (RFC
///   3339's `-00:00`), reported with `known` false and `seconds` 0.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
/// for out-of-range or inverted bounds, an unknown granularity or bounds
/// holding no offset at it.
///
/// Shrinks to a known offset, then toward 0 or the nearest bound. One
/// draw in twenty on average targets an offset any bundled time zone has
/// ever used, or one of the limits ±01:00, ±18:00, ±23:59:59, ±25:59:59
/// and ±00:00:01, when it lies in the bounds at the granularity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_offset(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_seconds: i32,
    max_seconds: i32,
    granularity: u32,
    allow_unknown: bool,
    out_value: *mut hegel_offset_t,
) -> hegel_result_t {
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_offset",
            out_value.is_null(),
            |tc| {
                let granularity = rust_granularity("hegel_generate_offset", granularity)
                    .map_err(|e| DataSourceError::InvalidArgument(e.to_string()))?;
                tc.stream
                    .generate_offset(min_seconds, max_seconds, granularity, allow_unknown)
            },
            |o| {
                *out_value = hegel_offset_t {
                    seconds: o.seconds,
                    known: o.known,
                }
            },
        )
    }
}

/// The granularity `granularity` names, or an argument error naming
/// `fn_name`, the C function it was passed to.
fn rust_granularity(
    fn_name: &str,
    granularity: u32,
) -> Result<crate::native::draws::scalar::Granularity, EngineError> {
    use crate::native::draws::scalar::Granularity;
    use hegel_offset_granularity_t as c;
    Ok(match granularity {
        x if x == c::HEGEL_OFFSET_GRANULARITY_HOURS as u32 => Granularity::Hours,
        x if x == c::HEGEL_OFFSET_GRANULARITY_QUARTER_HOURS as u32 => Granularity::QuarterHours,
        x if x == c::HEGEL_OFFSET_GRANULARITY_MINUTES as u32 => Granularity::Minutes,
        x if x == c::HEGEL_OFFSET_GRANULARITY_SECONDS as u32 => Granularity::Seconds,
        _ => {
            return Err(EngineError::InvalidArgument(format!(
                "{fn_name}: unknown granularity {granularity}"
            )));
        }
    })
}

/// Check the arguments of a `hegel_generate_offset` call without
/// drawing; see `hegel_validate_date`.
///
/// Parameters:
/// `min_seconds` / `max_seconds` / `granularity` / `allow_unknown`: As
///   for `hegel_generate_offset`. `allow_unknown` has no invalid value
///   and is taken so that the two calls take the same arguments.
///
/// Returns `HEGEL_OK` when `hegel_generate_offset` accepts these
/// arguments, and otherwise `HEGEL_E_INVALID_ARG` with the message that
/// draw would report: for a bound outside ±93599, for inverted bounds,
/// for an unknown granularity (reported under this function's name) and
/// for bounds holding no offset at the granularity.
#[expect(
    unused_variables,
    reason = "allow_unknown is taken so the call mirrors hegel_generate_offset's"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_validate_offset(
    ctx: *mut HegelContext,
    min_seconds: i32,
    max_seconds: i32,
    granularity: u32,
    allow_unknown: bool,
) -> hegel_result_t {
    validate_arguments(ctx, || {
        let granularity = rust_granularity("hegel_validate_offset", granularity)?;
        crate::native::draws::scalar::offset_bounds(min_seconds, max_seconds, granularity)?;
        Ok(())
    })
}

/// A duration: `seconds` plus `nanoseconds` of the same sign, the latter
/// within ±999999999, so -1.5 s is `{-1, -500000000}`. (A
/// `hegel_timestamp_t` splits differently: its `nanosecond` counts forward
/// from the second, so -1.5 s is `{-2, 500000000}`.)
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_duration_t {
    pub seconds: i64,
    pub nanoseconds: i32,
}

/// Draw a duration in `[min_value, max_value]`.
///
/// Parameters:
/// `min_value` / `max_value`: Inclusive bounds, each a valid
///   `hegel_duration_t`.
/// `precision`: A `hegel_precision_t` value; the drawn duration is a
///   whole number of these units.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
/// for invalid or inverted bounds, an unknown precision or bounds holding
/// no value at it.
///
/// Shrinks toward zero, or the nearest bound when that is out of range.
/// One draw in twenty on average targets a bound or a duration of one
/// unit, second, minute, hour, 23, 24, 25 or 36 hours, week or year, or
/// the i32 seconds or i64 nanoseconds limit, of either sign, when it lies
/// in the bounds at the precision.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_duration(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    min_value: hegel_duration_t,
    max_value: hegel_duration_t,
    precision: u32,
    out_value: *mut hegel_duration_t,
) -> hegel_result_t {
    use crate::native::draws::scalar::Duration;
    unsafe {
        typed_draw(
            ctx,
            tc,
            "hegel_generate_duration",
            out_value.is_null(),
            |tc| {
                let precision = rust_precision("hegel_generate_duration", precision)
                    .map_err(|e| DataSourceError::InvalidArgument(e.to_string()))?;
                tc.stream.generate_duration(
                    Duration {
                        seconds: min_value.seconds,
                        nanoseconds: min_value.nanoseconds,
                    },
                    Duration {
                        seconds: max_value.seconds,
                        nanoseconds: max_value.nanoseconds,
                    },
                    precision,
                )
            },
            |d| {
                *out_value = hegel_duration_t {
                    seconds: d.seconds,
                    nanoseconds: d.nanoseconds,
                }
            },
        )
    }
}

/// Check the arguments of a `hegel_generate_duration` call without
/// drawing; see `hegel_validate_date`.
///
/// Parameters:
/// `min_value` / `max_value` / `precision`: As for
///   `hegel_generate_duration`.
///
/// Returns `HEGEL_OK` when `hegel_generate_duration` accepts these
/// arguments, and otherwise `HEGEL_E_INVALID_ARG` with the message that
/// draw would report: for a bound that is not a valid duration, for
/// inverted bounds, for an unknown precision (reported under this
/// function's name) and for bounds holding no value at the precision.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_validate_duration(
    ctx: *mut HegelContext,
    min_value: hegel_duration_t,
    max_value: hegel_duration_t,
    precision: u32,
) -> hegel_result_t {
    use crate::native::draws::scalar::Duration;
    validate_arguments(ctx, || {
        let precision = rust_precision("hegel_validate_duration", precision)?;
        crate::native::draws::scalar::duration_bounds(
            &Duration {
                seconds: min_value.seconds,
                nanoseconds: min_value.nanoseconds,
            },
            &Duration {
                seconds: max_value.seconds,
                nanoseconds: max_value.nanoseconds,
            },
            precision,
        )?;
        Ok(())
    })
}

/// A unit of a calendar span; see `hegel_span_spec_set_unit_bounds`.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_span_unit_t {
    HEGEL_SPAN_UNIT_YEARS = 0,
    HEGEL_SPAN_UNIT_MONTHS = 1,
    HEGEL_SPAN_UNIT_WEEKS = 2,
    HEGEL_SPAN_UNIT_DAYS = 3,
    HEGEL_SPAN_UNIT_HOURS = 4,
    HEGEL_SPAN_UNIT_MINUTES = 5,
    HEGEL_SPAN_UNIT_SECONDS = 6,
    HEGEL_SPAN_UNIT_MILLISECONDS = 7,
    HEGEL_SPAN_UNIT_MICROSECONDS = 8,
    HEGEL_SPAN_UNIT_NANOSECONDS = 9,
}

/// How the signs of a span's units are drawn; see
/// `hegel_span_spec_set_sign`.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(non_camel_case_types)]
pub enum hegel_span_sign_t {
    /// One sign for every unit.
    HEGEL_SPAN_SIGN_UNIFORM = 0,
    /// Each unit signed on its own.
    HEGEL_SPAN_SIGN_MIXED = 1,
    /// Magnitudes only.
    HEGEL_SPAN_SIGN_NONNEGATIVE = 2,
}

/// The bounds and sign policy of a calendar span draw
///
/// Build one with `hegel_span_spec_new`, which enables no unit and draws
/// one sign for every unit; enable units with
/// `hegel_span_spec_set_unit_bounds`, set the policy with
/// `hegel_span_spec_set_sign`, check it with `hegel_span_spec_validate`
/// and free it with `hegel_span_spec_free`.
///
/// The setters may be called in any order: each checks only its own
/// arguments. What depends on several settings together (whether the sign
/// policy admits a value within the units' bounds, whether any unit is
/// enabled) is checked by `hegel_span_spec_validate` and by every draw. A
/// frontend calls `hegel_span_spec_validate` when it builds its
/// generator, after the setters, to report a bad configuration there
/// rather than at the first draw.
///
/// A spec may be validated and drawn from by any number of test cases and
/// threads at once; each setter call requires exclusive access.
pub struct HegelSpanSpec {
    spec: crate::native::draws::scalar::SpanSpec,
}

/// Create a span spec with no unit enabled and the uniform sign policy.
///
/// On success writes a caller-owned handle into `*out_spec` (release with
/// `hegel_span_spec_free`) and returns `HEGEL_OK`. Returns
/// `HEGEL_E_INVALID_ARG` for a NULL `out_spec`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_span_spec_new(
    ctx: *mut HegelContext,
    out_spec: *mut *mut HegelSpanSpec,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out_spec.is_null() {
        set_last_error(ctx, "hegel_span_spec_new: out parameter is null");
        return HEGEL_E_INVALID_ARG;
    }
    let spec = Box::new(HegelSpanSpec {
        spec: crate::native::draws::scalar::SpanSpec::default(),
    });
    unsafe { *out_spec = Box::into_raw(spec) };
    HEGEL_OK
}

/// Free a spec previously returned by `hegel_span_spec_new`. Safe to call
/// with NULL (a no-op that returns `HEGEL_OK`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_span_spec_free(
    ctx: *mut HegelContext,
    spec: *mut HegelSpanSpec,
) -> hegel_result_t {
    clear_last_error(ctx);
    if !spec.is_null() {
        drop(unsafe { Box::from_raw(spec) });
    }
    HEGEL_OK
}

/// Shared prologue of the `hegel_span_spec_set_*` setters: resolve the
/// handle and apply `set`, which leaves the spec as it was when it
/// rejects its arguments, reported as `HEGEL_E_INVALID_ARG`.
unsafe fn span_spec_set(
    ctx: *mut HegelContext,
    fn_name: &str,
    spec: *mut HegelSpanSpec,
    set: impl FnOnce(&mut crate::native::draws::scalar::SpanSpec) -> Result<(), EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    let Some(handle) = (unsafe { spec.as_mut() }) else {
        set_last_error(ctx, &format!("{fn_name}: spec pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    match set(&mut handle.spec) {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, named(fn_name, e)),
    }
}

/// Enable `unit` with the inclusive bounds `[min_value, max_value]` on
/// its signed value.
///
/// Parameters:
/// `unit`: A `hegel_span_unit_t` value.
/// `min_value` / `max_value`: Inclusive bounds on the unit's value. Under
///   the uniform sign policy a negative span draws each unit's magnitude
///   within `[max(-max_value, 0), -min_value]` and a non-negative one
///   within `[max(min_value, 0), max_value]`.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` for an unknown unit or inverted bounds, which
/// leaves the spec as it was. Whether the sign policy admits the bounds
/// (a negative `min_value` under the nonnegative policy, bounds that
/// leave the uniform policy no common sign) is checked at validation,
/// since the policy may be set afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_span_spec_set_unit_bounds(
    ctx: *mut HegelContext,
    spec: *mut HegelSpanSpec,
    unit: u32,
    min_value: i64,
    max_value: i64,
) -> hegel_result_t {
    use crate::native::draws::scalar::SpanUnit;
    unsafe {
        span_spec_set(ctx, "hegel_span_spec_set_unit_bounds", spec, |s| {
            let Some(unit) = usize::try_from(unit)
                .ok()
                .and_then(|i| SpanUnit::ALL.get(i))
            else {
                return Err(EngineError::InvalidArgument(format!("unknown unit {unit}")));
            };
            if min_value > max_value {
                return Err(EngineError::InvalidArgument(format!(
                    "min_value <= max_value is required for {unit}, got \
                     [{min_value}, {max_value}]"
                )));
            }
            s.set_unit_bounds(*unit, min_value, max_value);
            Ok(())
        })
    }
}

/// Set how the signs of the units are drawn.
///
/// Parameters:
/// `sign`: A `hegel_span_sign_t` value. Under `HEGEL_SPAN_SIGN_UNIFORM`
///   (the default) every unit has the one drawn sign, as a jiff `Span` or
///   Temporal `Duration` does; under `HEGEL_SPAN_SIGN_MIXED` each unit is
///   signed on its own, as a java `Period` is; under
///   `HEGEL_SPAN_SIGN_NONNEGATIVE` only magnitudes are drawn and every
///   enabled unit's `min_value` must be at least 0.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` for an unknown policy. Whether the enabled
/// units' bounds admit the policy is checked at validation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_span_spec_set_sign(
    ctx: *mut HegelContext,
    spec: *mut HegelSpanSpec,
    sign: u32,
) -> hegel_result_t {
    use crate::native::draws::scalar::SpanSign;
    use hegel_span_sign_t as c;
    unsafe {
        span_spec_set(ctx, "hegel_span_spec_set_sign", spec, |s| {
            s.sign = match sign {
                x if x == c::HEGEL_SPAN_SIGN_UNIFORM as u32 => SpanSign::Uniform,
                x if x == c::HEGEL_SPAN_SIGN_MIXED as u32 => SpanSign::Mixed,
                x if x == c::HEGEL_SPAN_SIGN_NONNEGATIVE as u32 => SpanSign::NonNegative,
                _ => {
                    return Err(EngineError::InvalidArgument(format!(
                        "unknown sign policy {sign}"
                    )));
                }
            };
            Ok(())
        })
    }
}

/// Check a span spec's settings against each other, as every draw from
/// it does.
///
/// Returns `HEGEL_OK`, `HEGEL_E_INVALID_HANDLE` for a NULL `spec`, or
/// `HEGEL_E_INVALID_ARG` when no unit is enabled, when a unit's
/// `min_value` is negative under the nonnegative sign policy, or when the
/// units' bounds leave the uniform policy no sign every unit admits.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_span_spec_validate(
    ctx: *mut HegelContext,
    spec: *const HegelSpanSpec,
) -> hegel_result_t {
    const FN: &str = "hegel_span_spec_validate";
    clear_last_error(ctx);
    let Some(handle) = (unsafe { spec.as_ref() }) else {
        set_last_error(ctx, &format!("{FN}: spec pointer is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    match handle.spec.validate() {
        Ok(()) => HEGEL_OK,
        Err(e) => translate_construct_error(ctx, named(FN, e)),
    }
}

/// A calendar span: one value per unit, 0 for a unit the spec that drew
/// it did not enable.
#[repr(C)]
#[allow(non_camel_case_types)]
#[derive(Clone, Copy)]
pub struct hegel_span_t {
    pub years: i64,
    pub months: i64,
    pub weeks: i64,
    pub days: i64,
    pub hours: i64,
    pub minutes: i64,
    pub seconds: i64,
    pub milliseconds: i64,
    pub microseconds: i64,
    pub nanoseconds: i64,
}

/// Draw a calendar span within `spec`'s bounds.
///
/// Parameters:
/// `spec`: A spec built by `hegel_span_spec_new` with at least one unit
///   enabled.
///
/// Returns `HEGEL_OK` or `HEGEL_E_STOP_TEST`, or `HEGEL_E_INVALID_ARG`
/// for a spec `hegel_span_spec_validate` rejects.
///
/// The draw is the sign, when the policy is uniform and a span of either
/// sign other than zero lies in the bounds, then one value per enabled
/// unit, largest unit first.
/// Shrinks to the zero span, or the nearest value to it in each unit's
/// bounds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_generate_span(
    ctx: *mut HegelContext,
    tc: *mut HegelTestCase,
    spec: *const HegelSpanSpec,
    out_value: *mut hegel_span_t,
) -> hegel_result_t {
    const FN: &str = "hegel_generate_span";
    clear_last_error(ctx);
    let (tc, _guard) = match unsafe { tc_guard(ctx, FN, tc) } {
        Ok(t) => t,
        Err(rc) => return rc,
    };
    let Some(spec) = (unsafe { spec.as_ref() }) else {
        set_last_error(ctx, &format!("{FN}: spec handle is null"));
        return HEGEL_E_INVALID_HANDLE;
    };
    if out_value.is_null() {
        set_last_error(ctx, &format!("{FN}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    match tc.stream.generate_span(&spec.spec) {
        Ok(span) => {
            let [
                years,
                months,
                weeks,
                days,
                hours,
                minutes,
                seconds,
                milliseconds,
                microseconds,
                nanoseconds,
            ] = span.units;
            unsafe {
                *out_value = hegel_span_t {
                    years,
                    months,
                    weeks,
                    days,
                    hours,
                    minutes,
                    seconds,
                    milliseconds,
                    microseconds,
                    nanoseconds,
                }
            };
            HEGEL_OK
        }
        Err(e) => translate_ds_error(ctx, ds_named(FN, e)),
    }
}

/// Shared prologue of the `hegel_format_*` functions: clear the error
/// channel, require a non-null `out` and write `text()` to it.
unsafe fn format_value(
    ctx: *mut HegelContext,
    fn_name: &str,
    out: *mut hegel_owned_string_t,
    text: impl FnOnce() -> Result<String, EngineError>,
) -> hegel_result_t {
    clear_last_error(ctx);
    if out.is_null() {
        set_last_error(ctx, &format!("{fn_name}: out parameter is null"));
        return HEGEL_E_INVALID_ARG;
    }
    match text() {
        Ok(text) => unsafe { write_string_result(out, text) },
        Err(e) => translate_construct_error(ctx, named(fn_name, e)),
    }
}

/// The canonical text of a date: `YYYY-MM-DD`, the year four digits from
/// 0 to 9999 and otherwise a sign and at least six digits (ISO 8601's
/// expanded year). `{2024, 3, 10}` is `2024-03-10`, `{10000, 1, 1}` is
/// `+010000-01-01` and `{-1, 12, 31}` is `-000001-12-31`.
///
/// This and the other `hegel_format_*` functions give the text every
/// frontend prints its own temporal value types as, so that a value reads
/// the same in every language. They never fail on a value: a field
/// outside its documented range is printed as it stands.
///
/// Parameters:
/// `out`: Receives the text as a libhegel-allocated
///   `hegel_owned_string_t`; release with `hegel_owned_string_free`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `out`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_format_date(
    ctx: *mut HegelContext,
    value: hegel_date_t,
    out: *mut hegel_owned_string_t,
) -> hegel_result_t {
    use crate::native::draws::format;
    unsafe {
        format_value(ctx, "hegel_format_date", out, || {
            Ok(format::date(&rust_date(&value)))
        })
    }
}

/// The canonical text of a time of day: `HH:MM:SS`, followed when the
/// nanosecond is not zero by `.` and its nine digits without trailing
/// zeros. `{2, 30, 0, 0}` is `02:30:00` and `{2, 30, 0, 500000000}` is
/// `02:30:00.5`.
///
/// Parameters and return codes are as for `hegel_format_date`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_format_time(
    ctx: *mut HegelContext,
    value: hegel_time_t,
    out: *mut hegel_owned_string_t,
) -> hegel_result_t {
    use crate::native::draws::format;
    unsafe {
        format_value(ctx, "hegel_format_time", out, || {
            Ok(format::time(&rust_time(&value)))
        })
    }
}

/// The canonical text of a naive datetime: the date as
/// `hegel_format_date` gives it, `T`, and the time as `hegel_format_time`
/// gives it, such as `2024-03-10T02:30:00`.
///
/// Parameters and return codes are as for `hegel_format_date`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_format_datetime(
    ctx: *mut HegelContext,
    value: hegel_datetime_t,
    out: *mut hegel_owned_string_t,
) -> hegel_result_t {
    use crate::native::draws::format;
    unsafe {
        format_value(ctx, "hegel_format_datetime", out, || {
            Ok(format::datetime(&rust_datetime(&value)))
        })
    }
}

/// The canonical text of an instant: its UTC datetime as
/// `hegel_format_datetime` gives it, and `Z`. `{946684800, 0}` is
/// `2000-01-01T00:00:00Z` and `{-2, 500000000}` (-1.5 s) is
/// `1969-12-31T23:59:58.5Z`. Any `second` is printed, with a year of as
/// many digits as it needs.
///
/// Parameters and return codes are as for `hegel_format_date`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_format_timestamp(
    ctx: *mut HegelContext,
    value: hegel_timestamp_t,
    out: *mut hegel_owned_string_t,
) -> hegel_result_t {
    use crate::native::draws::format;
    unsafe {
        format_value(ctx, "hegel_format_timestamp", out, || {
            Ok(format::timestamp(&rust_timestamp(&value)))
        })
    }
}

/// The canonical text of a UTC offset: `+HH:MM` or `-HH:MM`, followed by
/// `:SS` when the seconds are not zero, and `-00:00` (RFC 3339's unknown
/// offset) when `known` is false. `{19800, true}` is `+05:30`,
/// `{-2670, true}` is `-00:44:30`, `{0, true}` is `+00:00` and
/// `{0, false}` is `-00:00`.
///
/// Parameters and return codes are as for `hegel_format_date`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_format_offset(
    ctx: *mut HegelContext,
    value: hegel_offset_t,
    out: *mut hegel_owned_string_t,
) -> hegel_result_t {
    use crate::native::draws::format;
    use crate::native::draws::scalar::UtcOffset;
    unsafe {
        format_value(ctx, "hegel_format_offset", out, || {
            Ok(format::offset(&UtcOffset {
                seconds: value.seconds,
                known: value.known,
            }))
        })
    }
}

/// The canonical text of a duration: ISO 8601's `PT` form in hours,
/// minutes and seconds, each present when it is not zero, the seconds
/// carrying the fraction without trailing zeros, with a leading `-` when
/// the duration is negative and `PT0S` for zero. `{5405, 500000000}` is
/// `PT1H30M5.5S`, `{0, -500000000}` is `-PT0.5S` and `{86400, 0}` is
/// `PT24H`: there is no day unit, since a duration is an exact number of
/// seconds.
///
/// Parameters and return codes are as for `hegel_format_date`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_format_duration(
    ctx: *mut HegelContext,
    value: hegel_duration_t,
    out: *mut hegel_owned_string_t,
) -> hegel_result_t {
    use crate::native::draws::format;
    use crate::native::draws::scalar::Duration;
    unsafe {
        format_value(ctx, "hegel_format_duration", out, || {
            Ok(format::duration(&Duration {
                seconds: value.seconds,
                nanoseconds: value.nanoseconds,
            }))
        })
    }
}

/// The canonical text of a calendar span: its units that are not zero,
/// largest first, each the count and the unit's suffix (`y`, `mo`, `w`,
/// `d`, `h`, `m`, `s`, `ms`, `µs`, `ns`), separated by single spaces, and
/// `0s` for the zero span. The text is UTF-8: the microsecond suffix is
/// U+00B5 MICRO SIGN and `s`.
///
/// The signs are written so that two different spans never print the
/// same. A span with no negative unit has none: `1y 2mo 3d`. A span with
/// no positive unit has one leading `-` that applies to every unit:
/// `-3d 4h` is -3 days and -4 hours. A span with units of both signs
/// writes a `+` or `-` on every unit: `-3d +4h` is -3 days and +4 hours,
/// and `+1y -2mo` is 1 year and -2 months.
///
/// Parameters:
/// `value`: The span, read during the call only.
/// `out`: As for `hegel_format_date`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `value` or
/// `out`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_format_span(
    ctx: *mut HegelContext,
    value: *const hegel_span_t,
    out: *mut hegel_owned_string_t,
) -> hegel_result_t {
    use crate::native::draws::format;
    use crate::native::draws::scalar::Span;
    unsafe {
        format_value(ctx, "hegel_format_span", out, || {
            let v = value
                .as_ref()
                .ok_or_else(|| EngineError::InvalidArgument("value is null".to_string()))?;
            Ok(format::span(&Span {
                units: [
                    v.years,
                    v.months,
                    v.weeks,
                    v.days,
                    v.hours,
                    v.minutes,
                    v.seconds,
                    v.milliseconds,
                    v.microseconds,
                    v.nanoseconds,
                ],
            }))
        })
    }
}

/// The canonical text of a zoned datetime, in the form of RFC 9557: the
/// civil datetime as `hegel_format_datetime` gives it; the offset as
/// `hegel_format_offset` gives it, except that in the zone `Etc/Unknown`
/// it is `Z`; the zone name in brackets; and, for a wall time the clocks
/// skipped, `[gap]`, or for one they repeated `[fold=0]` (the earlier
/// instant) or `[fold=1]` (the later). For example
/// `2024-03-10T01:30:00-05:00[America/New_York]`,
/// `2024-03-10T02:30:00-04:00[America/New_York][gap]`,
/// `2024-11-03T01:30:00-05:00[America/New_York][fold=1]`,
/// `2000-01-01T00:00:00Z[Etc/Unknown]` and, for an opaque zone, whose
/// offset is not known, `2000-01-01T00:00:00-00:00[Mars/Base]`.
///
/// Parameters:
/// `value`: The value, read during the call only. Its `civil`,
///   `offset_seconds`, `offset_known`, `fold` and `kind` are what is
///   printed.
/// `zone`: The zone name, as the draw reported it or was given it.
/// `out`: As for `hegel_format_date`.
///
/// Returns `HEGEL_OK`, or `HEGEL_E_INVALID_ARG` for a NULL `value` or
/// `out`, a `zone` that is not UTF-8, or a `kind` that is not a
/// `hegel_timezone_kind_t`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hegel_format_zoned_datetime(
    ctx: *mut HegelContext,
    value: *const hegel_zoned_datetime_t,
    zone: hegel_string_t,
    out: *mut hegel_owned_string_t,
) -> hegel_result_t {
    use crate::native::draws::format;
    use crate::native::draws::scalar::UtcOffset;
    use crate::native::timezone::Kind;
    use hegel_timezone_kind_t as c;
    unsafe {
        format_value(ctx, "hegel_format_zoned_datetime", out, || {
            if value.is_null() {
                return Err(EngineError::InvalidArgument("value is null".to_string()));
            }
            let zone = zone
                .as_str()
                .map_err(|m| EngineError::InvalidArgument(format!("zone {m}")))?;
            let civil = ptr::addr_of!((*value).civil).read();
            let offset = UtcOffset {
                seconds: ptr::addr_of!((*value).offset_seconds).read(),
                known: ptr::addr_of!((*value).offset_known).cast::<u8>().read() != 0,
            };
            let fold = ptr::addr_of!((*value).fold).cast::<u8>().read() != 0;
            let kind = match ptr::addr_of!((*value).kind).cast::<u32>().read() {
                x if x == c::HEGEL_TIMEZONE_KIND_UNIQUE as u32 => Kind::Unique,
                x if x == c::HEGEL_TIMEZONE_KIND_GAP as u32 => Kind::Gap,
                x if x == c::HEGEL_TIMEZONE_KIND_FOLD as u32 => Kind::Fold,
                other => {
                    return Err(EngineError::InvalidArgument(format!(
                        "value.kind {other} is not a hegel_timezone_kind_t"
                    )));
                }
            };
            Ok(format::zoned_datetime(
                &rust_datetime(&civil),
                &offset,
                zone,
                kind,
                fold,
            ))
        })
    }
}

#[cfg(test)]
#[path = "../tests/embedded/lib_tests.rs"]
mod tests;
