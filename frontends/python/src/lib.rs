//! pyo3 bindings over the libhegel C ABI (the `hegeltest-c` crate), exposed
//! to Python as `hegel._native`. This layer is deliberately thin: it owns
//! handles, converts arguments, maps result codes to exceptions, and leaves
//! every policy decision to the Python package.

#![allow(clippy::too_many_arguments)]

use hegel_c as c;
use hegel_c::hegel_result_t as Rc;
use num_bigint::BigInt;
use pyo3::create_exception;
use pyo3::exceptions::{PyBaseException, PyException};
use pyo3::prelude::*;
use pyo3::types::PyModule;
use std::ffi::{c_char, c_void};
use std::sync::Arc;

mod grammar;
mod printer;
mod settings;
mod strings;
mod test_case;
mod time;
mod zone_source;

pub(crate) use grammar::{Grammar, GrammarBuilder, GrammarDraw};
pub(crate) use printer::Printer;
pub(crate) use settings::Settings;
pub(crate) use strings::StringGenerator;
pub(crate) use test_case::{
    Collection, Pool, Recursion, Repeat, Run, RunResult, StateMachine, TestCase,
};
pub(crate) use time::{DateOptions, TimeZoneSpec, ZonedSpec};
pub(crate) use zone_source::ZoneSource;

// Defined here, but exported (and so named) from hegel.errors.
create_exception!(
    hegel.errors,
    HegelError,
    PyException,
    "Base class for Hegel errors."
);
create_exception!(
    hegel.errors,
    InvalidArgument,
    HegelError,
    "An argument passed to Hegel was invalid."
);
create_exception!(
    hegel.errors,
    BackendError,
    HegelError,
    "The Hegel engine reported an error."
);
create_exception!(
    hegel.errors,
    InternalError,
    HegelError,
    "An internal error in Hegel. Please report this as a bug."
);
create_exception!(
    hegel.errors,
    StopTest,
    PyBaseException,
    "Control flow: the engine abandoned the current test case."
);
create_exception!(
    hegel.errors,
    AssumeFailed,
    PyBaseException,
    "Control flow: the current test case was rejected by an assumption."
);
create_exception!(
    hegel._native,
    RetrySignal,
    PyBaseException,
    "Control flow: a recursive generation attempt must be retried."
);

struct ThreadContext(*mut c::HegelContext);

impl Drop for ThreadContext {
    fn drop(&mut self) {
        // SAFETY: the pointer came from hegel_context_new and is freed once.
        let _ = unsafe { c::hegel_context_free(self.0) };
    }
}

thread_local! {
    static CONTEXT: ThreadContext = ThreadContext(c::hegel_context_new());
}

/// Run `f` with this thread's libhegel context.
pub(crate) fn with_ctx<R>(f: impl FnOnce(*mut c::HegelContext) -> R) -> R {
    CONTEXT.with(|ctx| f(ctx.0))
}

pub(crate) fn last_error() -> String {
    with_ctx(|ctx| {
        // SAFETY: ctx is a live context; the returned string is valid until
        // the next call on this context, and we copy it out immediately.
        let s = unsafe { c::hegel_context_last_error(ctx) };
        string_from(s)
    })
}

/// A borrowed engine string viewing `s`, valid while `s` is.
pub(crate) fn hstr(s: &str) -> c::hegel_string_t {
    hstr_bytes(s.as_bytes())
}

pub(crate) fn hstr_bytes(bytes: &[u8]) -> c::hegel_string_t {
    c::hegel_string_t {
        data: bytes.as_ptr() as *const c_char,
        len: bytes.len(),
    }
}

pub(crate) fn hstrs(items: &[String]) -> Vec<c::hegel_string_t> {
    items.iter().map(|s| hstr(s)).collect()
}

/// A text or bytes `max_size` (or a collection's, for its text default) as the engine takes it: `None` (no maximum
/// given) is `HEGEL_MAX_SIZE_DEFAULT`, for the engine's default, and a
/// maximum at or above that sentinel is no upper bound.
pub(crate) fn max_size_arg(max_size: Option<u64>) -> u64 {
    match max_size {
        None => c::HEGEL_MAX_SIZE_DEFAULT,
        Some(n) if n >= c::HEGEL_MAX_SIZE_DEFAULT => u64::MAX,
        Some(n) => n,
    }
}

/// Copy a borrowed engine string out. A NULL `data` is the empty string.
pub(crate) fn string_from(s: c::hegel_string_t) -> String {
    if s.data.is_null() {
        return String::new();
    }
    // SAFETY: the engine guarantees `len` readable bytes at `data`.
    let bytes = unsafe { std::slice::from_raw_parts(s.data as *const u8, s.len) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// Copy an optional borrowed engine string out: NULL means absent.
pub(crate) fn opt_string_from(p: *const c::hegel_string_t) -> Option<String> {
    if p.is_null() {
        None
    } else {
        // SAFETY: a non-NULL pointer refers to a live engine string.
        Some(string_from(unsafe { *p }))
    }
}

/// Map a libhegel result code to `Ok(())` or the matching Python exception.
pub(crate) fn check(rc: Rc) -> PyResult<()> {
    let callback_error = zone_source::take_callback_error();
    match rc {
        Rc::HEGEL_OK => Ok(()),
        Rc::HEGEL_E_STOP_TEST => Err(StopTest::new_err(())),
        Rc::HEGEL_E_ASSUME => Err(AssumeFailed::new_err(())),
        Rc::HEGEL_E_RETRY => Err(RetrySignal::new_err(())),
        Rc::HEGEL_E_INVALID_ARG => Err(zone_source::with_callback_cause(
            InvalidArgument::new_err(last_error()),
            callback_error,
        )),
        Rc::HEGEL_E_BACKEND => Err(BackendError::new_err(last_error())),
        // A test body can't see its own test case finish, so this means a
        // TestCase (or a pool or collection holding one) outlived its test.
        Rc::HEGEL_E_ALREADY_COMPLETE => Err(InvalidArgument::new_err(
            "this test case has already finished: a TestCase can only be used while \
             the test body it was passed to is running. Was it kept for later, or \
             used from a thread that outlived the test? Join any thread that draws \
             before the test returns.",
        )),
        other => Err(InternalError::new_err(format!(
            "libhegel returned {other:?}: {}",
            last_error()
        ))),
    }
}

/// A raw pointer that may cross a `Python::detach` boundary. The engine
/// serialises concurrent use of every handle itself.
pub(crate) struct SendPtr<T>(pub(crate) *mut T);
unsafe impl<T> Send for SendPtr<T> {}
unsafe impl<T> Sync for SendPtr<T> {}

impl<T> Clone for SendPtr<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for SendPtr<T> {}

impl<T> SendPtr<T> {
    /// Read the pointer through the wrapper, so a closure captures the
    /// wrapper (which is `Send`) rather than the raw pointer field.
    pub(crate) fn get(&self) -> *mut T {
        self.0
    }
}

/// Where the engine's output lines for one run go: a Python callable taking
/// each line.
pub(crate) struct OutputSink(Py<PyAny>);

impl OutputSink {
    pub(crate) fn new(sink: Py<PyAny>) -> Arc<Self> {
        Arc::new(OutputSink(sink))
    }

    pub(crate) fn user_data(self: &Arc<Self>) -> *mut c_void {
        Arc::as_ptr(self) as *mut c_void
    }
}

/// The output callback and its user data for a run printing to `output`;
/// no sink is no destination, so the engine prints nothing.
pub(crate) fn output_callback(
    output: Option<&Arc<OutputSink>>,
) -> (c::hegel_output_callback_t, SendPtr<c_void>) {
    match output {
        Some(output) => (Some(output_trampoline), SendPtr(output.user_data())),
        None => (None, SendPtr(std::ptr::null_mut())),
    }
}

#[pyclass(frozen, module = "hegel._native")]
struct ObservationListener(Arc<OutputSink>);

unsafe extern "C" fn observe_record(data: *mut c_void, record: c::hegel_string_t, _: u64) {
    unsafe { output_trampoline(data, record.data, record.len) };
}

unsafe extern "C" fn release_listener(data: *mut c_void) {
    // SAFETY: libhegel releases its Arc after the last in-flight delivery.
    drop(unsafe { Arc::from_raw(data.cast::<OutputSink>()) });
}

#[pymethods]
impl ObservationListener {
    #[new]
    fn new(sink: Py<PyAny>, all_threads: bool) -> PyResult<Self> {
        let sink = OutputSink::new(sink);
        let data = Arc::into_raw(sink.clone()).cast_mut().cast();
        let result = with_ctx(|ctx| {
            check(unsafe {
                c::hegel_add_observability_callback(
                    ctx,
                    Some(observe_record),
                    data,
                    all_threads,
                    Some(release_listener),
                )
            })
        });
        if let Err(error) = result {
            unsafe { release_listener(data) };
            return Err(error);
        }
        Ok(Self(sink))
    }

    fn remove(&self) -> PyResult<()> {
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_remove_observability_callback(
                    ctx,
                    Some(observe_record),
                    self.0.user_data(),
                )
            })
        })
    }
}

/// Invoked from inside libhegel calls on the calling thread, with or
/// without the GIL held. An exception from the sink cannot propagate into
/// the engine, so it is reported as unraisable.
pub(crate) unsafe extern "C" fn output_trampoline(
    user_data: *mut c_void,
    line: *const c_char,
    len: usize,
) {
    if user_data.is_null() {
        return;
    }
    // SAFETY: user_data is the Arc<OutputSink> pointer registered with the
    // run (kept alive until the run is freed); line is valid for len bytes
    // for the duration of the call.
    let sink = unsafe { &*(user_data as *const OutputSink) };
    let bytes = if line.is_null() {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(line as *const u8, len) }
    };
    let text = String::from_utf8_lossy(bytes);
    Python::attach(|py| {
        if let Err(error) = sink.0.call1(py, (text.as_ref(),)) {
            error.write_unraisable(py, Some(sink.0.bind(py)));
        }
    });
}

pub(crate) fn big_to_le(value: &BigInt) -> Vec<u8> {
    value.to_signed_bytes_le()
}

pub(crate) fn big_from_le(bytes: &[u8]) -> BigInt {
    BigInt::from_signed_bytes_le(bytes)
}

#[pyfunction]
fn version() -> PyResult<String> {
    let mut out = c::hegel_string_t::default();
    with_ctx(|ctx| check(unsafe { c::hegel_version(ctx, &mut out) }))?;
    Ok(string_from(out))
}

#[pyfunction]
fn label_from_name(name: &str) -> PyResult<u64> {
    let mut out = 0u64;
    with_ctx(|ctx| check(unsafe { c::hegel_label_from_name(ctx, hstr(name), &mut out) }))?;
    Ok(out)
}

#[pyfunction]
fn label_combine(labels: Vec<u64>) -> PyResult<u64> {
    let mut out = 0u64;
    with_ctx(|ctx| {
        check(unsafe { c::hegel_label_combine(ctx, labels.as_ptr(), labels.len(), &mut out) })
    })?;
    Ok(out)
}

#[pyfunction]
#[pyo3(signature = (name))]
fn set_default_profile(name: Option<&str>) -> PyResult<()> {
    let name = name.unwrap_or("");
    with_ctx(|ctx| check(unsafe { c::hegel_set_default_profile(ctx, hstr(name)) }))
}

#[pyfunction]
fn set_unicode_version(version: &str) -> PyResult<()> {
    with_ctx(|ctx| check(unsafe { c::hegel_set_unicode_version(ctx, hstr(version)) }))
}

#[pyfunction]
fn register_profile(name: &str, settings: &Settings) -> PyResult<()> {
    with_ctx(|ctx| {
        check(unsafe { c::hegel_settings_register_profile(ctx, hstr(name), settings.raw()) })
    })
}

/// Tell Antithesis that setup is over, then wait for the first rollout
/// (`hegel_antithesis_setup_complete`). It can block, so the GIL is
/// released around it.
#[pyfunction]
fn antithesis_setup_complete(py: Python<'_>) -> PyResult<()> {
    check(py.detach(|| with_ctx(|ctx| unsafe { c::hegel_antithesis_setup_complete(ctx) })))
}

#[pymodule]
fn _native(py: Python<'_>, m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("HegelError", py.get_type::<HegelError>())?;
    m.add("InvalidArgument", py.get_type::<InvalidArgument>())?;
    m.add("BackendError", py.get_type::<BackendError>())?;
    m.add("InternalError", py.get_type::<InternalError>())?;
    m.add("StopTest", py.get_type::<StopTest>())?;
    m.add("AssumeFailed", py.get_type::<AssumeFailed>())?;
    m.add("RetrySignal", py.get_type::<RetrySignal>())?;
    m.add_class::<Settings>()?;
    m.add_class::<Run>()?;
    m.add_class::<ObservationListener>()?;
    m.add_class::<RunResult>()?;
    m.add_class::<TestCase>()?;
    m.add_class::<Collection>()?;
    m.add_class::<Repeat>()?;
    m.add_class::<Recursion>()?;
    m.add_class::<Pool>()?;
    m.add_class::<StateMachine>()?;
    m.add_class::<StringGenerator>()?;
    m.add_class::<DateOptions>()?;
    m.add_class::<TimeZoneSpec>()?;
    m.add_class::<ZonedSpec>()?;
    m.add_class::<time::SpanSpec>()?;
    m.add_class::<ZoneSource>()?;
    m.add_class::<Printer>()?;
    m.add_class::<GrammarBuilder>()?;
    m.add_class::<Grammar>()?;
    m.add_class::<GrammarDraw>()?;
    m.add_function(wrap_pyfunction!(version, m)?)?;
    m.add_function(wrap_pyfunction!(time::tzdb_version, m)?)?;
    m.add_function(wrap_pyfunction!(time::timezone_info, m)?)?;
    m.add_function(wrap_pyfunction!(time::timezone_resolve, m)?)?;
    m.add_function(wrap_pyfunction!(time::timezone_offset_at, m)?)?;
    m.add_function(wrap_pyfunction!(time::format_span, m)?)?;
    m.add_function(wrap_pyfunction!(time::validate_date, m)?)?;
    m.add_function(wrap_pyfunction!(time::validate_time, m)?)?;
    m.add_function(wrap_pyfunction!(time::validate_datetime, m)?)?;
    m.add_function(wrap_pyfunction!(time::validate_timestamp, m)?)?;
    m.add_function(wrap_pyfunction!(time::validate_offset, m)?)?;
    m.add_function(wrap_pyfunction!(time::validate_duration, m)?)?;
    m.add_function(wrap_pyfunction!(zone_source::set_default_zone_source, m)?)?;
    m.add_function(wrap_pyfunction!(label_from_name, m)?)?;
    m.add_function(wrap_pyfunction!(label_combine, m)?)?;
    m.add_function(wrap_pyfunction!(set_default_profile, m)?)?;
    m.add_function(wrap_pyfunction!(set_unicode_version, m)?)?;
    m.add_function(wrap_pyfunction!(register_profile, m)?)?;
    m.add_function(wrap_pyfunction!(antithesis_setup_complete, m)?)?;
    m.add("FILTER_ATTEMPTS", c::HEGEL_FILTER_ATTEMPTS)?;
    m.add("STATUS_VALID", c::hegel_status_t::HEGEL_STATUS_VALID as u32)?;
    m.add(
        "STATUS_INVALID",
        c::hegel_status_t::HEGEL_STATUS_INVALID as u32,
    )?;
    m.add(
        "STATUS_OVERRUN",
        c::hegel_status_t::HEGEL_STATUS_OVERRUN as u32,
    )?;
    m.add(
        "STATUS_INTERESTING",
        c::hegel_status_t::HEGEL_STATUS_INTERESTING as u32,
    )?;
    m.add(
        "RUN_STATUS_PASSED",
        c::hegel_run_status_t::HEGEL_RUN_STATUS_PASSED as u32,
    )?;
    m.add(
        "RUN_STATUS_FAILED",
        c::hegel_run_status_t::HEGEL_RUN_STATUS_FAILED as u32,
    )?;
    m.add(
        "RUN_STATUS_ERROR",
        c::hegel_run_status_t::HEGEL_RUN_STATUS_ERROR as u32,
    )?;
    m.add(
        "NONDETERMINISM_QUIET",
        c::hegel_nondeterminism_strictness_t::HEGEL_NONDETERMINISM_QUIET as u32,
    )?;
    m.add(
        "NONDETERMINISM_WARN",
        c::hegel_nondeterminism_strictness_t::HEGEL_NONDETERMINISM_WARN as u32,
    )?;
    m.add(
        "NONDETERMINISM_ERROR",
        c::hegel_nondeterminism_strictness_t::HEGEL_NONDETERMINISM_ERROR as u32,
    )?;
    m.add(
        "VERBOSITY_QUIET",
        c::hegel_verbosity_t::HEGEL_VERBOSITY_QUIET as u32,
    )?;
    m.add(
        "VERBOSITY_NORMAL",
        c::hegel_verbosity_t::HEGEL_VERBOSITY_NORMAL as u32,
    )?;
    m.add(
        "VERBOSITY_VERBOSE",
        c::hegel_verbosity_t::HEGEL_VERBOSITY_VERBOSE as u32,
    )?;
    m.add(
        "VERBOSITY_DEBUG",
        c::hegel_verbosity_t::HEGEL_VERBOSITY_DEBUG as u32,
    )?;
    m.add(
        "BACKEND_DEFAULT",
        c::hegel_backend_t::HEGEL_BACKEND_DEFAULT as u32,
    )?;
    m.add(
        "BACKEND_URANDOM",
        c::hegel_backend_t::HEGEL_BACKEND_URANDOM as u32,
    )?;
    m.add(
        "PHASE_EXPLICIT",
        c::hegel_phase_t::HEGEL_PHASE_EXPLICIT as u32,
    )?;
    m.add("PHASE_REUSE", c::hegel_phase_t::HEGEL_PHASE_REUSE as u32)?;
    m.add(
        "PHASE_GENERATE",
        c::hegel_phase_t::HEGEL_PHASE_GENERATE as u32,
    )?;
    m.add("PHASE_TARGET", c::hegel_phase_t::HEGEL_PHASE_TARGET as u32)?;
    m.add("PHASE_SHRINK", c::hegel_phase_t::HEGEL_PHASE_SHRINK as u32)?;
    m.add(
        "HC_FILTER_TOO_MUCH",
        c::hegel_health_check_t::HEGEL_HC_FILTER_TOO_MUCH as u32,
    )?;
    m.add(
        "HC_TOO_SLOW",
        c::hegel_health_check_t::HEGEL_HC_TOO_SLOW as u32,
    )?;
    m.add(
        "HC_TEST_CASES_TOO_LARGE",
        c::hegel_health_check_t::HEGEL_HC_TEST_CASES_TOO_LARGE as u32,
    )?;
    m.add(
        "HC_LARGE_INITIAL_TEST_CASE",
        c::hegel_health_check_t::HEGEL_HC_LARGE_INITIAL_TEST_CASE as u32,
    )?;
    m.add(
        "RUN_ERROR_HEALTH_CHECK",
        c::hegel_run_error_kind_t::HEGEL_RUN_ERROR_HEALTH_CHECK as u32,
    )?;
    m.add(
        "RUN_ERROR_FLAKY",
        c::hegel_run_error_kind_t::HEGEL_RUN_ERROR_FLAKY as u32,
    )?;
    m.add(
        "RUN_ERROR_NONDETERMINISTIC",
        c::hegel_run_error_kind_t::HEGEL_RUN_ERROR_NONDETERMINISTIC as u32,
    )?;
    m.add(
        "RUN_ERROR_UNSATISFIABLE",
        c::hegel_run_error_kind_t::HEGEL_RUN_ERROR_UNSATISFIABLE as u32,
    )?;
    m.add(
        "TIMEZONE_KIND_UNIQUE",
        c::hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_UNIQUE as u32,
    )?;
    m.add(
        "TIMEZONE_KIND_GAP",
        c::hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_GAP as u32,
    )?;
    m.add(
        "TIMEZONE_KIND_FOLD",
        c::hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_FOLD as u32,
    )?;
    m.add(
        "ZONE_AFTER_HOLD",
        c::hegel_zone_after_t::HEGEL_ZONE_AFTER_HOLD as u32,
    )?;
    m.add(
        "ZONE_AFTER_RULE",
        c::hegel_zone_after_t::HEGEL_ZONE_AFTER_RULE as u32,
    )?;
    m.add(
        "ZONE_AFTER_INFER",
        c::hegel_zone_after_t::HEGEL_ZONE_AFTER_INFER as u32,
    )?;
    m.add(
        "ZONE_RULE_DAY_JULIAN",
        c::hegel_zone_rule_day_t::HEGEL_ZONE_RULE_DAY_JULIAN as u32,
    )?;
    m.add(
        "ZONE_RULE_DAY_ZERO_BASED",
        c::hegel_zone_rule_day_t::HEGEL_ZONE_RULE_DAY_ZERO_BASED as u32,
    )?;
    m.add(
        "ZONE_RULE_DAY_MONTH_WEEK_DAY",
        c::hegel_zone_rule_day_t::HEGEL_ZONE_RULE_DAY_MONTH_WEEK_DAY as u32,
    )?;
    m.add("TIMEZONE_TAG_LINK", c::HEGEL_TIMEZONE_TAG_LINK)?;
    m.add("TIMEZONE_TAG_LEGACY", c::HEGEL_TIMEZONE_TAG_LEGACY)?;
    m.add(
        "PRECISION_MICROSECONDS",
        c::hegel_precision_t::HEGEL_PRECISION_MICROSECONDS as u32,
    )?;
    m.add(
        "PRECISION_MILLISECONDS",
        c::hegel_precision_t::HEGEL_PRECISION_MILLISECONDS as u32,
    )?;
    m.add(
        "PRECISION_SECONDS",
        c::hegel_precision_t::HEGEL_PRECISION_SECONDS as u32,
    )?;
    m.add(
        "PRECISION_MINUTES",
        c::hegel_precision_t::HEGEL_PRECISION_MINUTES as u32,
    )?;
    m.add(
        "PRECISION_HOURS",
        c::hegel_precision_t::HEGEL_PRECISION_HOURS as u32,
    )?;
    m.add(
        "GRANULARITY_HOURS",
        c::hegel_offset_granularity_t::HEGEL_OFFSET_GRANULARITY_HOURS as u32,
    )?;
    m.add(
        "GRANULARITY_QUARTER_HOURS",
        c::hegel_offset_granularity_t::HEGEL_OFFSET_GRANULARITY_QUARTER_HOURS as u32,
    )?;
    m.add(
        "GRANULARITY_MINUTES",
        c::hegel_offset_granularity_t::HEGEL_OFFSET_GRANULARITY_MINUTES as u32,
    )?;
    m.add(
        "GRANULARITY_SECONDS",
        c::hegel_offset_granularity_t::HEGEL_OFFSET_GRANULARITY_SECONDS as u32,
    )?;
    m.add(
        "AMBIGUOUS_BOTH",
        c::hegel_ambiguous_t::HEGEL_AMBIGUOUS_BOTH as u32,
    )?;
    m.add(
        "AMBIGUOUS_EARLIER",
        c::hegel_ambiguous_t::HEGEL_AMBIGUOUS_EARLIER as u32,
    )?;
    m.add(
        "AMBIGUOUS_LATER",
        c::hegel_ambiguous_t::HEGEL_AMBIGUOUS_LATER as u32,
    )?;
    m.add(
        "SPAN_SIGN_UNIFORM",
        c::hegel_span_sign_t::HEGEL_SPAN_SIGN_UNIFORM as u32,
    )?;
    m.add(
        "SPAN_SIGN_MIXED",
        c::hegel_span_sign_t::HEGEL_SPAN_SIGN_MIXED as u32,
    )?;
    m.add(
        "SPAN_SIGN_NONNEGATIVE",
        c::hegel_span_sign_t::HEGEL_SPAN_SIGN_NONNEGATIVE as u32,
    )?;
    for (name, unit) in [
        (
            "SPAN_UNIT_YEARS",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_YEARS,
        ),
        (
            "SPAN_UNIT_MONTHS",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_MONTHS,
        ),
        (
            "SPAN_UNIT_WEEKS",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_WEEKS,
        ),
        ("SPAN_UNIT_DAYS", c::hegel_span_unit_t::HEGEL_SPAN_UNIT_DAYS),
        (
            "SPAN_UNIT_HOURS",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_HOURS,
        ),
        (
            "SPAN_UNIT_MINUTES",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_MINUTES,
        ),
        (
            "SPAN_UNIT_SECONDS",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_SECONDS,
        ),
        (
            "SPAN_UNIT_MILLISECONDS",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_MILLISECONDS,
        ),
        (
            "SPAN_UNIT_MICROSECONDS",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_MICROSECONDS,
        ),
        (
            "SPAN_UNIT_NANOSECONDS",
            c::hegel_span_unit_t::HEGEL_SPAN_UNIT_NANOSECONDS,
        ),
    ] {
        m.add(name, unit as u32)?;
    }
    Ok(())
}
