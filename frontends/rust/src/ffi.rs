//! The libhegel C-ABI boundary.
//!
//! hegeltest drives the engine the same way every other language binding
//! does: through the `hegel_*` C functions exported by the `hegeltest-c` crate in `libhegel/`
//! (lib name `hegel_c`), passing typed values and opaque handles and reading
//! back `hegel_result_t` codes. This module is the single place that touches
//! those raw functions; the rest of the frontend works against the safe
//! wrappers here.
//!
//! The wrappers deliberately do *not* know about hegeltest's control-flow
//! unwinds: the per-test-case methods return `Result<_, hegel_result_t>` and
//! leave it to [`crate::test_case`] to translate a non-`HEGEL_OK` code into the
//! right [`crate::control`] payload (a `StopTest` / `AssumeFailed` /
//! invalid-argument unwind). Keeping that split means the unsafe boundary stays
//! small and the control-flow policy stays with the test lifecycle.

mod observability;
pub(crate) mod sys;
mod zone_source;

pub(crate) use observability::*;
pub(crate) use zone_source::*;

use self::sys as hegel_c;

use crate::runner::{
    Backend, Database, HealthCheck, NondeterminismStrictness, Observability, Phase, Settings,
    TestLocation, Verbosity,
};
use crate::test_case::OutputSink;
use hegel_c::hegel_result_t;
use std::borrow::Cow;
use std::ffi::c_void;
use std::os::raw::c_char;
use std::path::Path;
use std::ptr;

/// The precision of a draw at whole nanoseconds, the finest the engine
/// offers.
pub(crate) const NANOSECONDS: u32 = hegel_c::hegel_precision_t::HEGEL_PRECISION_NANOSECONDS as u32;

/// Owns a `*mut HegelContext` — libhegel's explicit per-call error channel —
/// and frees it on drop.
struct Context {
    raw: *mut hegel_c::HegelContext,
}

impl Context {
    fn new() -> Self {
        let context = Context {
            raw: hegel_c::hegel_context_new(),
        };
        UNICODE_VERSION_SET.call_once(|| {
            let version = unicode_version();
            // SAFETY: `context.raw` is live and `version` outlives the call.
            require_ok(unsafe {
                hegel_c::hegel_set_unicode_version(context.raw, view(version.as_bytes()))
            });
        });
        context
    }

    fn as_ptr(&self) -> *mut hegel_c::HegelContext {
        self.raw
    }

    /// Copy out the most recent error message recorded on this context.
    /// libhegel's buffer is borrowed and invalidated by the next call taking
    /// this context, so we copy immediately.
    fn last_error(&self) -> String {
        // SAFETY: self.raw is a live, non-null context handle.
        let p = unsafe { hegel_c::hegel_context_last_error(self.raw) };
        if p.len == 0 {
            return String::new();
        }
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(p.data.cast::<u8>(), p.len) })
            .into_owned()
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_context_new and is freed exactly once.
        require_ok(unsafe { hegel_c::hegel_context_free(self.raw) });
    }
}

/// Set once per process, by the first [`Context`] created, so the engine's
/// string generators follow the Unicode tables of the Rust standard library
/// this crate was compiled with (`hegel_set_unicode_version`).
static UNICODE_VERSION_SET: std::sync::Once = std::sync::Once::new();

/// The Unicode version of this crate's `char` methods, as the engine takes
/// it: `"major.minor.patch"`.
pub(crate) fn unicode_version() -> String {
    let (major, minor, patch) = char::UNICODE_VERSION;
    format!("{major}.{minor}.{patch}")
}

/// The engine's version string, from `hegel_version`.
pub(crate) fn engine_version() -> String {
    with_context(|ctx| {
        let mut version = hegel_c::hegel_string_t::default();
        // SAFETY: ctx is this thread's live context and `version` is a valid
        // out-parameter; the engine's pointer is static.
        require_ok(unsafe { hegel_c::hegel_version(ctx, &mut version) });
        string_value(version)
    })
}

thread_local! {
    /// This thread's libhegel error context.
    ///
    /// libhegel reports a failed call's diagnostic on an explicit context
    /// handle rather than its own thread-local state — deliberately, so that
    /// callers running on green threads / fibers that migrate between OS
    /// threads mid-call (e.g. Go's goroutines) are not pinned to thread-local
    /// error storage. The hegel-rust frontend has no such constraint: it
    /// drives the engine from ordinary OS threads, and a failed call and the
    /// [`last_error_string`] that reads its message always run on the same
    /// thread. So it is sound — and simplest — to keep one context per thread
    /// here and pass it to every fallible call. Each thread gets its own, so
    /// no two threads ever share one (and it is freed when the thread exits).
    static CONTEXT: Context = Context::new();
}

/// Run `f` with this thread's libhegel error-context pointer.
fn with_context<R>(f: impl FnOnce(*mut hegel_c::HegelContext) -> R) -> R {
    CONTEXT.with(|c| f(c.as_ptr()))
}

/// Run a libhegel free function from a `Drop` impl.
///
/// A handle a user caches in their own thread-local can be dropped during
/// thread teardown after this thread's [`CONTEXT`] has already been
/// destroyed (thread-local destructors run last-initialized-first, and the
/// user's slot may well be initialized before our context). `LocalKey::with`
/// panics on a destroyed key, and a panic inside a thread-local destructor
/// aborts the process — so this uses `try_with` and skips the free when the
/// context is gone. The engine-side allocation leaks at thread exit, which
/// is harmless by comparison.
fn free_on_drop(f: impl FnOnce(*mut hegel_c::HegelContext) -> hegel_c::hegel_result_t) {
    let _ = CONTEXT.try_with(|c| require_ok(f(c.as_ptr())));
}

/// The most recent error message libhegel recorded on this thread's context,
/// or an empty string if the last call on it succeeded. Read synchronously on
/// the same thread that made the failing call, before any later call can
/// overwrite it.
pub(crate) fn last_error_string() -> String {
    CONTEXT.with(|c| c.last_error())
}

/// Report setup complete to Antithesis and wait for the first rollout
/// (`hegel_antithesis_setup_complete`).
pub(crate) fn antithesis_setup_complete() {
    require_ok(with_context(|ctx| unsafe {
        hegel_c::hegel_antithesis_setup_complete(ctx)
    }));
}

fn view(bytes: &[u8]) -> hegel_c::hegel_string_t {
    hegel_c::hegel_string_t {
        data: if bytes.is_empty() {
            ptr::null()
        } else {
            bytes.as_ptr().cast()
        },
        len: bytes.len(),
    }
}

/// Convert an engine-produced string buffer into an owned `String`, raising
/// an internal error if the engine violated its guarantee of returning valid
/// UTF-8.
fn string_from_engine_bytes(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| {
        crate::control::hegel_internal_error!("libhegel returned invalid UTF-8: {e}")
    })
}

/// Copy the string a `hegel_generate_*` call that fills a
/// `hegel_owned_string_t` produced, freeing the engine's buffer, or
/// pass the call's failure code through.
fn take_string_result(
    rc: hegel_result_t,
    mut result: hegel_c::hegel_owned_string_t,
) -> Result<String, hegel_result_t> {
    if rc != hegel_result_t::HEGEL_OK {
        return Err(rc);
    }
    // SAFETY: on success the result holds a valid engine-allocated UTF-8
    // buffer that this frontend owns; it is copied out and freed exactly
    // once.
    let bytes =
        unsafe { std::slice::from_raw_parts(result.data.cast::<u8>(), result.len) }.to_vec();
    require_ok(with_context(|ctx| unsafe {
        hegel_c::hegel_owned_string_free(ctx, &mut result)
    }));
    Ok(string_from_engine_bytes(bytes))
}

/// Owns a `*mut HegelSettings` and frees it on drop. Built from a frontend
/// [`Settings`] plus the test's database key and location by
/// [`SettingsHandle::build`].
pub(crate) struct SettingsHandle {
    raw: *mut hegel_c::HegelSettings,
}

impl SettingsHandle {
    /// Materialize a libhegel settings handle from the frontend settings,
    /// translating every field through the corresponding `hegel_settings_*`
    /// setter. The handle starts from the engine's immutable `base` profile
    /// rather than the default profile — every field is overwritten below,
    /// and `base` keeps a broken default-profile setting from failing runs
    /// whose settings were already resolved. `database_key` is the key the
    /// test macros derive, used when the settings carry no key of their own.
    pub(crate) fn build(
        settings: &Settings,
        database_key: Option<&str>,
        test_location: Option<&TestLocation>,
    ) -> Self {
        with_context(|ctx| {
            let mut raw: *mut hegel_c::HegelSettings = ptr::null_mut();
            // SAFETY: ctx is this thread's live context; &mut raw is a valid
            // out-parameter.
            unsafe {
                require_ok(hegel_c::hegel_settings_new_for_profile(
                    ctx,
                    view(b"base"),
                    &mut raw,
                ));
                require_ok(hegel_c::hegel_settings_set_test_cases(
                    ctx,
                    raw,
                    settings.test_cases,
                ));
                require_ok(hegel_c::hegel_settings_set_verbosity(
                    ctx,
                    raw,
                    map_verbosity(settings.verbosity),
                ));
                require_ok(hegel_c::hegel_settings_set_nondeterminism_strictness(
                    ctx,
                    raw,
                    map_nondeterminism_strictness(settings.nondeterminism_strictness),
                ));
                require_ok(match settings.seed {
                    Some(seed) => hegel_c::hegel_settings_set_seed(ctx, raw, seed, true),
                    None => hegel_c::hegel_settings_set_seed(ctx, raw, 0, false),
                });
                require_ok(hegel_c::hegel_settings_set_derandomize(
                    ctx,
                    raw,
                    settings.derandomize,
                ));
                require_ok(hegel_c::hegel_settings_set_report_multiple_failures(
                    ctx,
                    raw,
                    settings.report_multiple_failures,
                ));
                require_ok(hegel_c::hegel_settings_set_stop_on_first_failure(
                    ctx,
                    raw,
                    settings.stop_on_first_failure,
                ));
                require_ok(hegel_c::hegel_settings_set_show_statistics(
                    ctx,
                    raw,
                    settings.show_statistics,
                ));
                match &settings.database {
                    Database::Disabled => {
                        require_ok(hegel_c::hegel_settings_set_database(ctx, raw, &view(b"")));
                    }
                    Database::Path(path) => {
                        require_ok(hegel_c::hegel_settings_set_database(
                            ctx,
                            raw,
                            &view(path.as_bytes()),
                        ));
                    }
                    Database::Default => {
                        require_ok(hegel_c::hegel_settings_set_database(ctx, raw, ptr::null()));
                    }
                }
                match &settings.observability {
                    Observability::Disabled => {
                        require_ok(hegel_c::hegel_settings_set_observability(
                            ctx,
                            raw,
                            ptr::null(),
                        ));
                    }
                    Observability::Path(path) => {
                        // Convert paths that collide with keywords to avoid misinterpretation.
                        let dir = match path.as_str() {
                            "" | "disabled" | "false" | "0" | "default" | "true" | "1" => {
                                Cow::Owned(format!("./{path}"))
                            }
                            _ => Cow::Borrowed(path),
                        };
                        require_ok(hegel_c::hegel_settings_set_observability(
                            ctx,
                            raw,
                            &view(dir.as_bytes()),
                        ));
                    }
                    Observability::Default => {
                        require_ok(hegel_c::hegel_settings_set_observability(
                            ctx,
                            raw,
                            &view(b""),
                        ));
                    }
                }
                require_ok(hegel_c::hegel_settings_set_print_blob(
                    ctx,
                    raw,
                    settings.print_blob,
                ));
                require_ok(hegel_c::hegel_settings_set_unbounded_choices(
                    ctx,
                    raw,
                    settings.unbounded_choices,
                ));
                if let Some(key) = settings.database_key.as_deref().or(database_key) {
                    require_ok(hegel_c::hegel_settings_set_database_key(
                        ctx,
                        raw,
                        &view(key.as_bytes()),
                    ));
                }
                if let Some(location) = test_location {
                    require_ok(hegel_c::hegel_settings_set_test_location(
                        ctx,
                        raw,
                        view(location.file.as_bytes()),
                        location.begin_line,
                        view(location.class.as_bytes()),
                        view(location.function.as_bytes()),
                    ));
                }
                require_ok(hegel_c::hegel_settings_set_phases(
                    ctx,
                    raw,
                    phases_bitmask(&settings.phases),
                ));
                require_ok(hegel_c::hegel_settings_set_observability_phases(
                    ctx,
                    raw,
                    phases_bitmask(&settings.observability_phases),
                ));
                require_ok(hegel_c::hegel_settings_set_suppress_health_check(
                    ctx,
                    raw,
                    health_check_bitmask(&settings.suppress_health_check),
                ));
                require_ok(hegel_c::hegel_settings_set_backend(
                    ctx,
                    raw,
                    map_backend(settings.backend),
                ));
            }
            SettingsHandle { raw }
        })
    }

    pub(crate) fn as_ptr(&self) -> *const hegel_c::HegelSettings {
        self.raw
    }
}

impl Drop for SettingsHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_settings_new and is freed exactly once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_settings_free(ctx, self.raw) });
    }
}

/// The engine's span label for a generator identified by `name`
/// (`hegel_label_from_name`). Called without a context: the call cannot
/// fail for a valid string and out pointer, so there is no diagnostic to
/// read back.
pub(crate) fn label_from_name(name: &str) -> u64 {
    let mut label = 0u64;
    // SAFETY: the name view and the out pointer outlive the call.
    require_ok(unsafe {
        hegel_c::hegel_label_from_name(ptr::null_mut(), view(name.as_bytes()), &mut label)
    });
    label
}

/// The engine's combination of `labels`, in order (`hegel_label_combine`).
pub(crate) fn combine_labels(labels: &[u64]) -> u64 {
    let mut label = 0u64;
    // SAFETY: the slice pointer is valid for `labels.len()` reads, and the
    // out pointer outlives the call.
    require_ok(unsafe {
        hegel_c::hegel_label_combine(ptr::null_mut(), labels.as_ptr(), labels.len(), &mut label)
    });
    label
}

/// Materialize a frontend [`Settings`] from an engine-resolved profile: the
/// one `name` names, or the `default` alias for `None`. The engine owns
/// profile resolution (shipped profiles, `hegel.toml`, default-profile
/// selection, registrations), and this reads the resolved handle back field
/// by field through the `hegel_settings_get_*` functions. The `Err` carries
/// the engine's diagnostic (an unknown profile, a malformed `hegel.toml`).
pub(crate) fn settings_from_profile(name: Option<&str>) -> Result<Settings, String> {
    with_context(|ctx| {
        let mut raw: *mut hegel_c::HegelSettings = ptr::null_mut();
        // SAFETY: ctx is this thread's live context; &mut raw is a valid
        // out-parameter, and the name pointer outlives the call.
        let rc = unsafe {
            match name {
                Some(name) => {
                    hegel_c::hegel_settings_new_for_profile(ctx, view(name.as_bytes()), &mut raw)
                }
                None => hegel_c::hegel_settings_new(ctx, &mut raw),
            }
        };
        if rc == hegel_result_t::HEGEL_E_INVALID_ARG {
            return Err(last_error_string());
        }
        require_ok(rc);
        let handle = SettingsHandle { raw };
        Ok(read_settings(ctx, handle.as_ptr()))
    })
}

/// Read every field of an engine settings handle into a frontend
/// [`Settings`].
fn read_settings(ctx: *mut hegel_c::HegelContext, raw: *const hegel_c::HegelSettings) -> Settings {
    let mut test_cases = 0u64;
    let mut verbosity = hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_NORMAL;
    let mut seed = 0u64;
    let mut has_seed = false;
    let mut derandomize = false;
    let mut database = ptr::null();
    let mut phases = 0u32;
    let mut observability_phases = 0u32;
    let mut observability = ptr::null();
    let mut suppress_health_check = 0u32;
    let mut report_multiple_failures = false;
    let mut stop_on_first_failure = false;
    let mut show_statistics = false;
    let mut print_blob = false;
    let mut unbounded_choices = false;
    let mut backend = hegel_c::hegel_backend_t::HEGEL_BACKEND_DEFAULT;
    let mut strictness = hegel_c::hegel_nondeterminism_strictness_t::HEGEL_NONDETERMINISM_QUIET;
    // SAFETY: ctx and raw are live handles, and every out pointer is a valid
    // local.
    unsafe {
        require_ok(hegel_c::hegel_settings_get_test_cases(
            ctx,
            raw,
            &mut test_cases,
        ));
        require_ok(hegel_c::hegel_settings_get_verbosity(
            ctx,
            raw,
            &mut verbosity,
        ));
        require_ok(hegel_c::hegel_settings_get_seed(
            ctx,
            raw,
            &mut seed,
            &mut has_seed,
        ));
        require_ok(hegel_c::hegel_settings_get_derandomize(
            ctx,
            raw,
            &mut derandomize,
        ));
        require_ok(hegel_c::hegel_settings_get_database(
            ctx,
            raw,
            &mut database,
        ));
        require_ok(hegel_c::hegel_settings_get_phases(ctx, raw, &mut phases));
        require_ok(hegel_c::hegel_settings_get_observability_phases(
            ctx,
            raw,
            &mut observability_phases,
        ));
        require_ok(hegel_c::hegel_settings_get_observability(
            ctx,
            raw,
            &mut observability,
        ));
        require_ok(hegel_c::hegel_settings_get_suppress_health_check(
            ctx,
            raw,
            &mut suppress_health_check,
        ));
        require_ok(hegel_c::hegel_settings_get_report_multiple_failures(
            ctx,
            raw,
            &mut report_multiple_failures,
        ));
        require_ok(hegel_c::hegel_settings_get_stop_on_first_failure(
            ctx,
            raw,
            &mut stop_on_first_failure,
        ));
        require_ok(hegel_c::hegel_settings_get_show_statistics(
            ctx,
            raw,
            &mut show_statistics,
        ));
        require_ok(hegel_c::hegel_settings_get_print_blob(
            ctx,
            raw,
            &mut print_blob,
        ));
        require_ok(hegel_c::hegel_settings_get_unbounded_choices(
            ctx,
            raw,
            &mut unbounded_choices,
        ));
        require_ok(hegel_c::hegel_settings_get_backend(ctx, raw, &mut backend));
        require_ok(hegel_c::hegel_settings_get_nondeterminism_strictness(
            ctx,
            raw,
            &mut strictness,
        ));
    }
    let database = match optional_string(database) {
        None => Database::Default,
        Some(path) if path.is_empty() => Database::Disabled,
        Some(path) => Database::Path(path),
    };
    let observability = match optional_string(observability) {
        None => Observability::Disabled,
        Some(path) if path.is_empty() => Observability::Default,
        Some(path) => Observability::Path(path),
    };
    Settings {
        test_cases,
        verbosity: verbosity_from_c(verbosity),
        seed: has_seed.then_some(seed),
        derandomize,
        database,
        database_key: None,
        unbounded_choices,
        suppress_health_check: health_checks_from_bitmask(suppress_health_check),
        phases: phases_from_bitmask(phases),
        observability_phases: phases_from_bitmask(observability_phases),
        observability,
        report_multiple_failures,
        stop_on_first_failure,
        show_statistics,
        print_blob,
        backend: backend_from_c(backend),
        nondeterminism_strictness: nondeterminism_strictness_from_c(strictness),
    }
}

/// `settings` with each `(key, value)` of `values` applied over it in
/// order, the engine parsing each value as `hegel_settings_set_from_string`
/// does: `key` is a `hegel.toml` key, or `unbounded_choices` or
/// `database_key`. The `Err` carries the index of the first pair the engine
/// rejected and its diagnostic.
pub(crate) fn settings_with_strings(
    settings: &Settings,
    values: &[(String, String)],
) -> Result<Settings, (usize, String)> {
    let handle = SettingsHandle::build(settings, None, None);
    let mut database_key = settings.database_key.clone();
    with_context(|ctx| {
        for (index, (key, value)) in values.iter().enumerate() {
            // SAFETY: ctx and the handle are live, and both views outlive
            // the call.
            let rc = unsafe {
                hegel_c::hegel_settings_set_from_string(
                    ctx,
                    handle.raw,
                    view(key.as_bytes()),
                    view(value.as_bytes()),
                )
            };
            if rc == hegel_result_t::HEGEL_E_INVALID_ARG {
                return Err((index, last_error_string()));
            }
            require_ok(rc);
            if key == "database_key" {
                database_key = Some(value.clone());
            }
        }
        let mut resolved = read_settings(ctx, handle.as_ptr());
        resolved.database_key = database_key;
        Ok(resolved)
    })
}

/// Set (or with `None` clear) the process-wide default profile through the
/// engine. The `Err` carries the engine's diagnostic (an invalid or
/// reserved name).
pub(crate) fn set_default_profile(name: Option<&str>) -> Result<(), String> {
    with_context(|ctx| {
        let name = name.map_or(hegel_c::hegel_string_t::default(), |s| view(s.as_bytes()));
        // SAFETY: ctx is this thread's live context, and the name pointer,
        // when non-null, outlives the call.
        let rc = unsafe { hegel_c::hegel_set_default_profile(ctx, name) };
        if rc == hegel_result_t::HEGEL_E_INVALID_ARG {
            return Err(last_error_string());
        }
        require_ok(rc);
        Ok(())
    })
}

/// Register `settings` as the named profile, process-wide, through the
/// engine's registry. The `Err` carries the engine's diagnostic (an invalid
/// name).
pub(crate) fn register_profile(name: &str, settings: &Settings) -> Result<(), String> {
    let handle = SettingsHandle::build(settings, None, None);
    with_context(|ctx| {
        // SAFETY: ctx is this thread's live context, and both pointers
        // outlive the call.
        let rc = unsafe {
            hegel_c::hegel_settings_register_profile(ctx, view(name.as_bytes()), handle.as_ptr())
        };
        if rc == hegel_result_t::HEGEL_E_INVALID_ARG {
            return Err(last_error_string());
        }
        require_ok(rc);
        Ok(())
    })
}

/// Engine-output trampoline passed to `hegel_run_start` /
/// `hegel_run_start_blob`: `user_data` points at the [`OutputSink`] the
/// run resolved at start, and each engine output line is forwarded to it. The
/// engine invokes this from inside its calls on the run and its test cases —
/// between test cases, and with a test case's printed output from whichever
/// thread prints, joins a state machine's workers, or completes the case —
/// so the sink is `Send + Sync`, and the pointee stays alive for as long as
/// the engine can emit — owned by the [`RunHandle`].
unsafe extern "C" fn engine_output_trampoline(
    user_data: *mut c_void,
    line: *const c_char,
    len: usize,
) {
    let sink = unsafe { &*user_data.cast::<OutputSink>() };
    let bytes = unsafe { std::slice::from_raw_parts(line.cast::<u8>(), len) };
    sink(&String::from_utf8_lossy(bytes));
}

/// The `(callback, user_data)` pair to pass to a creation call for output
/// going to the [`OutputSink`] at `sink_ptr`, or to libhegel's own stderr
/// writer (`hegel_output_stderr`) when `sink_ptr` is `None`. The pointee must stay valid
/// for as long as the engine can emit through it (the caller's concern).
fn output_args(
    sink_ptr: Option<*const OutputSink>,
) -> (hegel_c::hegel_output_callback_t, *mut c_void) {
    match sink_ptr {
        Some(p) => (Some(engine_output_trampoline), p.cast_mut().cast()),
        None => (hegel_c::hegel_output_stderr_callback(), ptr::null_mut()),
    }
}

/// Owns a `*mut HegelRun` and frees it on drop (which aborts and joins the
/// engine worker if the run was not drained to completion).
pub(crate) struct RunHandle {
    raw: *mut hegel_c::HegelRun,
    /// The engine-output sink registered for this run, or `None` when the
    /// run writes to stderr. The engine worker holds the raw `user_data`
    /// pointer to this allocation for the life of the run, so it is freed
    /// only in `Drop`, after `hegel_run_free` has joined the worker.
    output: Option<*mut OutputSink>,
}

impl RunHandle {
    /// Start a run whose engine output goes to `sink` (stderr when `None`).
    /// Returns `Err` with libhegel's diagnostic if the engine could not be
    /// started.
    pub(crate) fn start(
        settings: &SettingsHandle,
        sink: Option<&OutputSink>,
    ) -> Result<Self, String> {
        let output = sink.map(|s| Box::into_raw(Box::new(s.clone())));
        let (callback, user_data) = output_args(output.map(|p| p.cast_const()));
        let mut raw: *mut hegel_c::HegelRun = ptr::null_mut();
        // SAFETY: settings.as_ptr() is a live, non-null handle; &mut raw is a
        // valid out-parameter. The trampoline contract (thread-safe callback,
        // pointee outlives the engine's emissions) is upheld by holding the
        // sink box in `output` until Drop, after the worker is joined.
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_run_start(ctx, settings.as_ptr(), callback, user_data, &mut raw)
        });
        // Construct the handle before checking rc so the error path (raw is
        // still null, which hegel_run_free accepts) releases the sink box.
        let run = RunHandle { raw, output };
        if rc != hegel_result_t::HEGEL_OK {
            return Err(last_error_string()); // nocov
        }
        Ok(run)
    }

    /// [`start`](Self::start) for a blob-replay run (`hegel_run_start_blob`):
    /// the engine replays the blob instead of exploring. An undecodable blob
    /// is rejected here with `HEGEL_E_INVALID_ARG`, which panics with the
    /// engine's message.
    pub(crate) fn start_blob(
        settings: &SettingsHandle,
        blob: &str,
        sink: Option<&OutputSink>,
    ) -> Self {
        let output = sink.map(|s| Box::into_raw(Box::new(s.clone())));
        let (callback, user_data) = output_args(output.map(|p| p.cast_const()));
        let mut raw: *mut hegel_c::HegelRun = ptr::null_mut();
        // SAFETY: as in `start`; blob bytes remain alive for the
        // duration of the call (libhegel copies it).
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_run_start_blob(
                ctx,
                settings.as_ptr(),
                view(blob.as_bytes()),
                callback,
                user_data,
                &mut raw,
            )
        });
        // Construct the handle before checking rc so an error path (raw is
        // still null, which hegel_run_free accepts) releases the sink box.
        let run = RunHandle { raw, output };
        require_ok(rc);
        run
    }

    /// Pull the next test case the engine wants to run, or `None` when the run
    /// is finished. The returned handle holds its own reference to the test
    /// case (the run keeps a separate reference internally), so the frontend
    /// owns it and frees it on drop.
    pub(crate) fn next_test_case(&self) -> Option<CTestCase> {
        let mut raw: *mut hegel_c::HegelTestCase = ptr::null_mut();
        // SAFETY: self.raw is a live run handle; libhegel blocks until the next
        // test case is available or the run completes.
        let rc =
            with_context(|ctx| unsafe { hegel_c::hegel_next_test_case(ctx, self.raw, &mut raw) });
        require_ok(rc);
        if raw.is_null() {
            None
        } else {
            Some(CTestCase { raw })
        }
    }

    /// Add an `info` record titled `title` with the JSON `content` to the
    /// run's observations.
    #[cfg(feature = "coverage")]
    pub(crate) fn add_observation_info(&self, title: &str, content: &str) {
        // SAFETY: self.raw is a live run handle; both strings outlive the call.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_run_add_observation_info(
                ctx,
                self.raw,
                view(title.as_bytes()),
                view(content.as_bytes()),
            )
        }));
    }

    /// Read the aggregate result as an owned snapshot, independent of the
    /// run's lifetime; freed on drop.
    pub(crate) fn result(&self) -> RunResult {
        let mut raw: *mut hegel_c::HegelRunResult = ptr::null_mut();
        // SAFETY: called after the pull loop drained; &mut raw is valid.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_run_result(ctx, self.raw, &mut raw)
        }));
        RunResult { raw }
    }
}

impl Drop for RunHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_run_start and is freed exactly once;
        free_on_drop(|ctx| unsafe { hegel_c::hegel_run_free(ctx, self.raw) });
        if let Some(p) = self.output {
            // SAFETY: hegel_run_free joined the engine worker above, so
            // nothing can invoke the trampoline with this pointer any more;
            // the box came from Box::into_raw in `start` and is
            // reconstituted and freed exactly once.
            drop(unsafe { Box::from_raw(p) });
        }
    }
}

/// A libhegel test-case handle plus the per-primitive operations the frontend
/// drives it with.
///
/// Every `CTestCase` owns an independent libhegel handle — from
/// [`next_test_case`](RunHandle::next_test_case) or
/// [`clone_handle`](CTestCase::clone_handle) — and drops its reference via
/// `hegel_test_case_free` on drop; the shared test case is released once its
/// last reference is gone. Frontend code that needs several owners of *one*
/// handle (the lifecycle and the body's `TestCase`, a `TestCase` and its
/// children) shares it behind an `Arc<CTestCase>`.
pub(crate) struct CTestCase {
    raw: *mut hegel_c::HegelTestCase,
}

// SAFETY: libhegel guards every handle with its own lock — the draw primitives
// refuse concurrent use of a single handle (`HEGEL_E_CONCURRENT_USE`) and
// `hegel_mark_complete` waits for an in-flight operation — so a handle is
// sound to move between threads and to share by reference; clones (separate
// handles) carry their own locks.
unsafe impl Send for CTestCase {}
unsafe impl Sync for CTestCase {}

impl CTestCase {
    /// Clone this handle via `hegel_test_case_clone`, yielding a new libhegel
    /// handle onto the same underlying test case. Clones have independent
    /// per-handle locks, so two of them may draw concurrently; this is how a
    /// `TestCase` clone is moved to another thread. The clone holds its own
    /// reference to the shared test case and is freed independently on drop;
    /// the test case is released once its last handle is freed.
    pub(crate) fn clone_handle(&self) -> CTestCase {
        let mut raw: *mut hegel_c::HegelTestCase = ptr::null_mut();
        // SAFETY: self.raw is a live handle; &mut raw is a valid out-param.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_test_case_clone(ctx, self.raw, &mut raw)
        }));
        CTestCase { raw }
    }

    /// Whether the engine will use what this test case prints
    /// (`hegel_test_case_wants_output`): a verbose run streams it, and a case
    /// stamped for capture keeps it for its failure report. The answer is
    /// fixed when the case starts.
    pub(crate) fn wants_output(&self) -> bool {
        let mut out = false;
        // SAFETY: self.raw is a live handle; &mut out is a valid out-param.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_test_case_wants_output(ctx, self.raw, &mut out)
        }));
        out
    }

    /// Whether the engine will use this test case's full diagnostic if it
    /// fails (`hegel_test_case_wants_detail`): printed at debug verbosity,
    /// and kept for the failure report of a case stamped for capture. Only
    /// then is a backtrace worth capturing. Implies
    /// [`wants_output`](Self::wants_output); fixed when the case starts.
    pub(crate) fn wants_detail(&self) -> bool {
        let mut out = false;
        // SAFETY: self.raw is a live handle; &mut out is a valid out-param.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_test_case_wants_detail(ctx, self.raw, &mut out)
        }));
        out
    }

    /// Whether the engine will record this test case for observability
    /// (`hegel_test_case_wants_observation`), so its draws' arguments and
    /// timings are worth collecting. Implies [`wants_output`](Self::wants_output);
    /// fixed when the case starts.
    pub(crate) fn wants_observation(&self) -> bool {
        let mut out = false;
        // SAFETY: self.raw is a live handle; &mut out is a valid out-param.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_test_case_wants_observation(ctx, self.raw, &mut out)
        }));
        out
    }

    /// Supply the JSON object of this test case's observed arguments
    /// (`hegel_test_case_set_observation_data`), replacing any earlier one.
    pub(crate) fn set_observation_data(&self, arguments: &str) {
        // SAFETY: self.raw is a live handle; the view outlives the call.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_test_case_set_observation_data(ctx, self.raw, view(arguments.as_bytes()))
        }));
    }

    /// Supply the JSON object of this test case's frontend observation
    /// fields (`hegel_test_case_set_observation_metadata`), replacing any
    /// earlier one.
    pub(crate) fn set_observation_metadata(&self, metadata: &str) {
        // SAFETY: self.raw is a live handle; the view outlives the call.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_test_case_set_observation_metadata(
                ctx,
                self.raw,
                view(metadata.as_bytes()),
            )
        }));
    }

    /// Open a block on this handle via `hegel_test_case_block`: a new
    /// libhegel handle onto the *same* choice stream whose print region is
    /// nested in this handle's at the current position, every line of it
    /// indented `indent` columns further. This is how a stateful rule body
    /// or a `repeat` iteration prints under its heading. The block is used
    /// in place of this handle, never concurrently with it, and is freed
    /// independently on drop.
    pub(crate) fn block_handle(&self, indent: u64) -> CTestCase {
        let mut raw: *mut hegel_c::HegelTestCase = ptr::null_mut();
        // SAFETY: self.raw is a live handle; &mut raw is a valid out-param.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_test_case_block(ctx, self.raw, indent, &mut raw)
        }));
        CTestCase { raw }
    }

    /// Attribute the lines recorded through this handle — and through the
    /// blocks and clones derived from it afterwards — to concurrent worker
    /// `worker_index` (`hegel_test_case_set_worker`): the engine prefixes
    /// each with `[worker N +X.XXXms] `, stamped when the line is recorded.
    pub(crate) fn set_worker(&self, worker_index: i64) {
        // SAFETY: self.raw is a live handle.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_test_case_set_worker(ctx, self.raw, worker_index)
        }));
    }

    /// Draw an integer in `[min_value, max_value]` (both within `i64`).
    pub(crate) fn generate_integer(
        &self,
        min_value: i64,
        max_value: i64,
    ) -> Result<i64, hegel_result_t> {
        let mut out: i64 = 0;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_integer(ctx, self.raw, min_value, max_value, &mut out)
        });
        rc_to_value(rc, out)
    }

    /// Draw an integer with bounds given as two's-complement little-endian
    /// byte encodings, returning the drawn value's encoding sign-extended to
    /// fill a 17-byte buffer (wide enough for any `i128` or `u128` value).
    /// libhegel sign-fills the buffer beyond the minimal encoding, so the
    /// whole array reads directly as a fixed-width value.
    pub(crate) fn generate_integer_big(
        &self,
        min_value: &[u8],
        max_value: &[u8],
    ) -> Result<[u8; 17], hegel_result_t> {
        let mut out = [0u8; 17];
        let mut out_len: usize = 0;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_integer_big(
                ctx,
                self.raw,
                min_value.as_ptr(),
                min_value.len(),
                max_value.as_ptr(),
                max_value.len(),
                out.as_mut_ptr(),
                out.len(),
                &mut out_len,
            )
        });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(rc);
        }
        Ok(out)
    }

    /// Draw a float according to the full spec libhegel accepts.
    pub(crate) fn generate_float(
        &self,
        width: u32,
        min_value: f64,
        max_value: f64,
        allow_nan: bool,
        allow_infinity: bool,
        exclude_min: bool,
        exclude_max: bool,
        smallest_nonzero_magnitude: f64,
    ) -> Result<f64, hegel_result_t> {
        let mut out: f64 = 0.0;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_float(
                ctx,
                self.raw,
                width,
                min_value,
                max_value,
                allow_nan,
                allow_infinity,
                exclude_min,
                exclude_max,
                smallest_nonzero_magnitude,
                &mut out,
            )
        });
        rc_to_value(rc, out)
    }

    /// Draw a boolean that is `true` with probability `p`.
    pub(crate) fn generate_boolean(&self, p: f64) -> Result<bool, hegel_result_t> {
        let mut out = false;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_boolean(ctx, self.raw, p, false, false, &mut out)
        });
        rc_to_value(rc, out)
    }

    /// Draw a byte string with length in `[min_size, max_size]`, copying the
    /// engine-allocated buffer into an owned `Vec` and freeing it.
    pub(crate) fn generate_bytes(
        &self,
        min_size: u64,
        max_size: u64,
    ) -> Result<Vec<u8>, hegel_result_t> {
        let mut result = hegel_c::hegel_generate_bytes_result_t {
            data: ptr::null_mut(),
            len: 0,
        };
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_bytes(ctx, self.raw, min_size, max_size, &mut result)
        });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(rc);
        }
        // SAFETY: on success the result holds a valid engine-allocated buffer
        // that this frontend owns; it is copied out and freed exactly once.
        let bytes = unsafe { std::slice::from_raw_parts(result.data, result.len) }.to_vec();
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_generate_bytes_result_free(ctx, &mut result)
        }));
        Ok(bytes)
    }

    /// Draw a string described by `generator`, copying the engine-allocated
    /// buffer into an owned `String` and freeing it.
    pub(crate) fn generate_string(
        &self,
        generator: &StringGenerator,
    ) -> Result<String, hegel_result_t> {
        let mut result = hegel_c::hegel_owned_string_t {
            data: ptr::null(),
            len: 0,
        };
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_string(ctx, self.raw, generator.raw, &mut result)
        });
        take_string_result(rc, result)
    }

    /// Draw a string of the grammar described by a prebuilt libhegel
    /// grammar without explicit terminals, of at most `max_size`
    /// characters, or up to the grammar's own cap for 0.
    pub(crate) fn generate_grammar(
        &self,
        grammar: &Grammar,
        max_size: u64,
    ) -> Result<String, hegel_result_t> {
        let mut result = hegel_c::hegel_owned_string_t {
            data: ptr::null(),
            len: 0,
        };
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_grammar(ctx, self.raw, grammar.raw, max_size, &mut result)
        });
        take_string_result(rc, result)
    }

    /// Advance `draw` to the explicit terminal whose value is due next,
    /// drawing the grammar string from this test case when an attempt
    /// starts: `Some` of the terminal's index in the grammar's explicit
    /// terminals, or `None` once the string is complete.
    pub(crate) fn grammar_draw_next(
        &self,
        draw: &GrammarDraw<'_>,
    ) -> Result<Option<usize>, hegel_result_t> {
        let mut terminal = 0usize;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_grammar_draw_next(ctx, self.raw, draw.raw, &mut terminal)
        });
        if rc == hegel_result_t::HEGEL_E_NOT_FOUND {
            return Ok(None);
        }
        rc_to_value(rc, Some(terminal))
    }

    /// Draw a Gregorian calendar date in `[min, max]` on the weekdays and
    /// in the months `options` allows (every one for `None`).
    pub(crate) fn generate_date(
        &self,
        min: hegel_c::hegel_date_t,
        max: hegel_c::hegel_date_t,
        options: Option<&DateOptions>,
    ) -> Result<hegel_c::hegel_date_t, hegel_result_t> {
        let mut out = min;
        let options = options.map_or(ptr::null(), |o| o.raw.cast_const());
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_date(ctx, self.raw, min, max, options, &mut out)
        });
        rc_to_value(rc, out)
    }

    /// Draw a time of day in `[min, max]` as a whole number of the
    /// `hegel_precision_t` units `precision` names.
    pub(crate) fn generate_time(
        &self,
        min: hegel_c::hegel_time_t,
        max: hegel_c::hegel_time_t,
        precision: u32,
    ) -> Result<hegel_c::hegel_time_t, hegel_result_t> {
        let mut out = min;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_time(ctx, self.raw, min, max, precision, &mut out)
        });
        rc_to_value(rc, out)
    }

    /// Draw a naive datetime in `[min, max]` whose time is a whole number
    /// of the `hegel_precision_t` units `precision` names.
    pub(crate) fn generate_datetime(
        &self,
        min: hegel_c::hegel_datetime_t,
        max: hegel_c::hegel_datetime_t,
        precision: u32,
    ) -> Result<hegel_c::hegel_datetime_t, hegel_result_t> {
        let mut out = min;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_datetime(ctx, self.raw, min, max, precision, &mut out)
        });
        rc_to_value(rc, out)
    }

    /// Draw an instant in `[min, max]` as a whole number of the
    /// `hegel_precision_t` units `precision` names.
    pub(crate) fn generate_timestamp(
        &self,
        min: hegel_c::hegel_timestamp_t,
        max: hegel_c::hegel_timestamp_t,
        precision: u32,
    ) -> Result<hegel_c::hegel_timestamp_t, hegel_result_t> {
        let mut out = min;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_timestamp(ctx, self.raw, min, max, precision, &mut out)
        });
        rc_to_value(rc, out)
    }

    /// Draw a UTC offset in `[min_seconds, max_seconds]` at the
    /// `hegel_offset_granularity_t` unit `granularity` names, or the
    /// unknown offset when `allow_unknown`.
    pub(crate) fn generate_offset(
        &self,
        min_seconds: i32,
        max_seconds: i32,
        granularity: u32,
        allow_unknown: bool,
    ) -> Result<hegel_c::hegel_offset_t, hegel_result_t> {
        let mut out = hegel_c::hegel_offset_t {
            seconds: 0,
            known: true,
        };
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_offset(
                ctx,
                self.raw,
                min_seconds,
                max_seconds,
                granularity,
                allow_unknown,
                &mut out,
            )
        });
        rc_to_value(rc, out)
    }

    /// Draw a duration in `[min, max]` as a whole number of the
    /// `hegel_precision_t` units `precision` names.
    pub(crate) fn generate_duration(
        &self,
        min: hegel_c::hegel_duration_t,
        max: hegel_c::hegel_duration_t,
        precision: u32,
    ) -> Result<hegel_c::hegel_duration_t, hegel_result_t> {
        let mut out = min;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_duration(ctx, self.raw, min, max, precision, &mut out)
        });
        rc_to_value(rc, out)
    }

    /// Draw a calendar span within `spec`'s bounds.
    pub(crate) fn generate_span(
        &self,
        spec: &SpanSpec,
    ) -> Result<hegel_c::hegel_span_t, hegel_result_t> {
        let mut out = hegel_c::hegel_span_t {
            years: 0,
            months: 0,
            weeks: 0,
            days: 0,
            hours: 0,
            minutes: 0,
            seconds: 0,
            milliseconds: 0,
            microseconds: 0,
            nanoseconds: 0,
        };
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_span(ctx, self.raw, spec.raw, &mut out)
        });
        rc_to_value(rc, out)
    }

    /// Draw a time zone name `spec` allows, copying the engine-allocated
    /// buffer into an owned `String` and freeing it.
    pub(crate) fn generate_timezone(&self, spec: &TimeZoneSpec) -> Result<String, hegel_result_t> {
        let mut result = hegel_c::hegel_owned_string_t {
            data: ptr::null(),
            len: 0,
        };
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_timezone(ctx, self.raw, spec.raw, &mut result)
        });
        take_string_result(rc, result)
    }

    /// Draw a zoned datetime in a zone `tz_spec` allows within
    /// `zoned_spec`'s bounds, returning the value and the zone's name.
    pub(crate) fn generate_zoned_datetime(
        &self,
        tz_spec: &TimeZoneSpec,
        zoned_spec: &ZonedSpec,
    ) -> Result<(hegel_c::hegel_zoned_datetime_t, String), hegel_result_t> {
        let mut result = hegel_c::hegel_owned_string_t {
            data: ptr::null(),
            len: 0,
        };
        let mut out = BLANK_ZONED_DATETIME;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_zoned_datetime(
                ctx,
                self.raw,
                tz_spec.raw,
                zoned_spec.raw,
                &mut out,
                &mut result,
            )
        });
        let zone = take_string_result(rc, result)?;
        Ok((out, zone))
    }

    /// Draw a zoned datetime within `zoned_spec`'s bounds in the zone
    /// `name` of `source`, recording no choice for the zone.
    pub(crate) fn generate_zoned_datetime_for_zone(
        &self,
        source: &ZoneSourceHandle,
        name: &str,
        zoned_spec: &ZonedSpec,
    ) -> Result<hegel_c::hegel_zoned_datetime_t, hegel_result_t> {
        let mut out = BLANK_ZONED_DATETIME;
        // SAFETY: the name outlives the call and &mut out is a valid
        // out-parameter.
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_zoned_datetime_for_zone(
                ctx,
                self.raw,
                source.as_ptr(),
                view(name.as_bytes()),
                zoned_spec.raw,
                &mut out,
            )
        });
        rc_to_value(rc, out)
    }

    /// Draw a UUID's 16 big-endian bytes, optionally forcing the RFC 4122
    /// version nibble.
    pub(crate) fn generate_uuid(&self, version: Option<u8>) -> Result<[u8; 16], hegel_result_t> {
        let mut out = [0u8; 16];
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_uuid(
                ctx,
                self.raw,
                version.unwrap_or(0),
                version.is_some(),
                out.as_mut_ptr(),
            )
        });
        rc_to_value(rc, out)
    }

    /// Draw an IPv4 address.
    pub(crate) fn generate_ipv4(&self) -> Result<std::net::Ipv4Addr, hegel_result_t> {
        let mut out = [0u8; 4];
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_ipv4(ctx, self.raw, out.as_mut_ptr())
        });
        rc_to_value(rc, std::net::Ipv4Addr::from(out))
    }

    /// Draw an IPv6 address.
    pub(crate) fn generate_ipv6(&self) -> Result<std::net::Ipv6Addr, hegel_result_t> {
        let mut out = [0u8; 16];
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_generate_ipv6(ctx, self.raw, out.as_mut_ptr())
        });
        rc_to_value(rc, std::net::Ipv6Addr::from(out))
    }

    pub(crate) fn start_span(&self, label: u64) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_start_span(ctx, self.raw, label)
        }))
    }

    pub(crate) fn stop_span(&self, discard: bool) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_stop_span(ctx, self.raw, discard)
        }))
    }

    pub(crate) fn new_collection(
        &self,
        min_size: u64,
        max_size: Option<u64>,
    ) -> Result<CollectionHandle, hegel_result_t> {
        let mut raw: *mut hegel_c::HegelCollection = ptr::null_mut();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_new_collection(
                ctx,
                self.raw,
                min_size,
                max_size.unwrap_or(u64::MAX),
                &mut raw,
            )
        });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(rc);
        }
        Ok(CollectionHandle { raw })
    }

    pub(crate) fn collection_more(
        &self,
        collection: &CollectionHandle,
    ) -> Result<bool, hegel_result_t> {
        let mut more = false;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_collection_more(ctx, self.raw, collection.raw, &mut more)
        });
        rc_to_value(rc, more)
    }

    pub(crate) fn collection_reject(
        &self,
        collection: &CollectionHandle,
        why: Option<&str>,
    ) -> Result<(), hegel_result_t> {
        let why_string = why.map(|s| view(s.as_bytes()));
        let why_ptr = why_string.as_ref().map_or(ptr::null(), |s| s);
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_collection_reject(ctx, self.raw, collection.raw, why_ptr)
        }))
    }

    /// Start a repeat loop (`hegel_new_repeat`): the engine draws its
    /// minimum length from this handle's stream.
    pub(crate) fn new_repeat(&self) -> Result<RepeatHandle, hegel_result_t> {
        let mut raw: *mut hegel_c::HegelRepeat = ptr::null_mut();
        let rc = with_context(|ctx| unsafe { hegel_c::hegel_new_repeat(ctx, self.raw, &mut raw) });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(rc);
        }
        Ok(RepeatHandle { raw })
    }

    /// Whether the engine wants another iteration of the loop.
    pub(crate) fn repeat_more(&self, repeat: &RepeatHandle) -> Result<bool, hegel_result_t> {
        let mut more = false;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_repeat_more(ctx, self.raw, repeat.raw, &mut more)
        });
        rc_to_value(rc, more)
    }

    /// Tell the engine the iteration just run failed, before the failure
    /// is rethrown.
    pub(crate) fn repeat_failed(&self, repeat: &RepeatHandle) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_repeat_failed(ctx, self.raw, repeat.raw)
        }))
    }

    pub(crate) fn new_recursion(
        &self,
        max_depth: u64,
        max_leaves: u64,
    ) -> Result<RecursionHandle, hegel_result_t> {
        let mut raw: *mut hegel_c::HegelRecursion = ptr::null_mut();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_new_recursion(ctx, self.raw, max_depth, max_leaves, &mut raw)
        });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(rc);
        }
        Ok(RecursionHandle { raw })
    }

    pub(crate) fn recursion_branch(
        &self,
        recursion: &RecursionHandle,
        depth: u64,
    ) -> Result<bool, hegel_result_t> {
        let mut branch = false;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_recursion_branch(ctx, self.raw, recursion.raw, depth, &mut branch)
        });
        rc_to_value(rc, branch)
    }

    pub(crate) fn recursion_leaf(&self, recursion: &RecursionHandle) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_recursion_leaf(ctx, self.raw, recursion.raw)
        }))
    }

    pub(crate) fn recursion_retry(
        &self,
        recursion: &RecursionHandle,
    ) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_recursion_retry(ctx, self.raw, recursion.raw)
        }))
    }

    pub(crate) fn recursion_finish(
        &self,
        recursion: &RecursionHandle,
    ) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_recursion_finish(ctx, self.raw, recursion.raw)
        }))
    }

    pub(crate) fn new_pool(&self) -> Result<PoolHandle, hegel_result_t> {
        let mut raw: *mut hegel_c::HegelPool = ptr::null_mut();
        let rc = with_context(|ctx| unsafe { hegel_c::hegel_new_pool(ctx, self.raw, &mut raw) });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(rc);
        }
        Ok(PoolHandle { raw })
    }

    pub(crate) fn pool_add(&self, pool: &PoolHandle) -> Result<i64, hegel_result_t> {
        let mut id: i64 = 0;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_pool_add(ctx, self.raw, pool.raw, &mut id)
        });
        rc_to_value(rc, id)
    }

    pub(crate) fn pool_generate(
        &self,
        pool: &PoolHandle,
        consume: bool,
    ) -> Result<i64, hegel_result_t> {
        let mut id: i64 = 0;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_pool_generate(ctx, self.raw, pool.raw, consume, &mut id)
        });
        rc_to_value(rc, id)
    }

    /// Put back `variable_id`, which a consuming [`Self::pool_generate`]
    /// removed from `pool`, so it can be drawn again.
    pub(crate) fn pool_restore(
        &self,
        pool: &PoolHandle,
        variable_id: i64,
    ) -> Result<(), hegel_result_t> {
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_pool_restore(ctx, self.raw, pool.raw, variable_id)
        });
        rc_to_unit(rc)
    }

    /// Create an empty state machine with its concurrency bounds and step
    /// count (the target number of counted rounds per test case). Declare
    /// its rules and invariants with [`Self::state_machine_add_rule`] and
    /// [`Self::state_machine_add_invariant`], then seal them with
    /// [`Self::state_machine_start`].
    pub(crate) fn new_state_machine(
        &self,
        min_concurrency: i64,
        max_concurrency: i64,
        step_count: i64,
    ) -> Result<StateMachineHandle, hegel_result_t> {
        let mut raw: *mut hegel_c::HegelStateMachine = ptr::null_mut();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_new_state_machine(
                ctx,
                self.raw,
                min_concurrency,
                max_concurrency,
                step_count,
                &mut raw,
            )
        });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(rc);
        }
        Ok(StateMachineHandle { raw })
    }

    /// Declare the machine's next rule: its index is the number of rules
    /// declared before it. `weight` is its selection weight (finite and
    /// strictly positive); `groups` the ids of the concurrency groups it
    /// belongs to (at least one, distinct). Group ids are arbitrary and
    /// the machine has one group per distinct id.
    pub(crate) fn state_machine_add_rule(
        &self,
        state_machine: &StateMachineHandle,
        name: &str,
        weight: f64,
        groups: &[i64],
    ) -> Result<(), hegel_result_t> {
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_state_machine_add_rule(
                ctx,
                self.raw,
                state_machine.raw,
                view(name.as_bytes()),
                weight,
                groups.as_ptr(),
                groups.len(),
            )
        });
        rc_to_unit(rc)
    }

    /// Declare the machine's next invariant: its index is the number of
    /// invariants declared before it. With `always_check`, the engine's
    /// sampling decision for it is always `true`.
    pub(crate) fn state_machine_add_invariant(
        &self,
        state_machine: &StateMachineHandle,
        name: &str,
        always_check: bool,
    ) -> Result<(), hegel_result_t> {
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_state_machine_add_invariant(
                ctx,
                self.raw,
                state_machine.raw,
                view(name.as_bytes()),
                always_check,
            )
        });
        rc_to_unit(rc)
    }

    /// Seal the machine's rules and invariants, returning `max_concurrency`:
    /// the number of workers to run.
    pub(crate) fn state_machine_start(
        &self,
        state_machine: &StateMachineHandle,
    ) -> Result<i64, hegel_result_t> {
        let mut concurrency: i64 = 0;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_state_machine_start(ctx, self.raw, state_machine.raw, &mut concurrency)
        });
        rc_to_value(rc, concurrency)
    }

    /// Start the machine's next round, yielding the id of the round's
    /// current concurrency group (as passed to
    /// [`Self::state_machine_add_rule`]) and the round's concurrency level;
    /// `None` once the engine has run enough rounds
    /// (`HEGEL_STATE_MACHINE_DONE`). Call on the root test-case handle at
    /// every join point, including before the first rule is requested.
    pub(crate) fn state_machine_next_group(
        &self,
        state_machine: &StateMachineHandle,
    ) -> Result<Option<(i64, i64)>, hegel_result_t> {
        let mut out: i64 = 0;
        let mut concurrency: i64 = 0;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_state_machine_next_group(
                ctx,
                self.raw,
                state_machine.raw,
                &mut out,
                &mut concurrency,
            )
        });
        let round = if out == hegel_c::HEGEL_STATE_MACHINE_DONE {
            None
        } else {
            Some((out, concurrency))
        };
        rc_to_value(rc, round)
    }

    /// Ask the engine for the next rule for worker `worker_index` to run
    /// this round; `None` once the worker's round budget is exhausted
    /// (`HEGEL_STATE_MACHINE_DONE`) and it should wait for the join point.
    pub(crate) fn state_machine_next_rule(
        &self,
        state_machine: &StateMachineHandle,
        worker_index: i64,
    ) -> Result<Option<i64>, hegel_result_t> {
        let mut out: i64 = 0;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_state_machine_next_rule(
                ctx,
                self.raw,
                state_machine.raw,
                worker_index,
                &mut out,
            )
        });
        let index = if out == hegel_c::HEGEL_STATE_MACHINE_DONE {
            None
        } else {
            Some(out)
        };
        rc_to_value(rc, index)
    }

    /// Report that the rule most recently drawn for worker `worker_index`
    /// was rejected (a violated assumption), so the engine does not count
    /// it toward the step budget.
    pub(crate) fn state_machine_rule_rejected(
        &self,
        state_machine: &StateMachineHandle,
        worker_index: i64,
    ) -> Result<(), hegel_result_t> {
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_state_machine_rule_rejected(
                ctx,
                self.raw,
                state_machine.raw,
                worker_index,
            )
        });
        rc_to_value(rc, ())
    }

    /// Ask the engine whether invariant `invariant_index` should run at the
    /// current join point: a recorded draw that is true with probability
    /// `max(0.01, 1 / step_count)`. The guaranteed initial and final checks
    /// are the caller's and run without asking.
    pub(crate) fn state_machine_should_check_invariant(
        &self,
        state_machine: &StateMachineHandle,
        invariant_index: i64,
    ) -> Result<bool, hegel_result_t> {
        let mut out = false;
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_state_machine_should_check_invariant(
                ctx,
                self.raw,
                state_machine.raw,
                invariant_index,
                &mut out,
            )
        });
        rc_to_value(rc, out)
    }

    /// Pause fault injection on this test case until [`unpause_faults`]
    /// (`hegel_pause_faults`): inside Antithesis, a stateful invariant
    /// declared with `pause_faults` runs between the pair, so no fault
    /// lands in the middle of the check; outside Antithesis nothing happens.
    ///
    /// [`unpause_faults`]: CTestCase::unpause_faults
    pub(crate) fn pause_faults(&self) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_pause_faults(ctx, self.raw)
        }))
    }

    /// Resume fault injection paused by [`pause_faults`]
    /// (`hegel_unpause_faults`).
    ///
    /// [`pause_faults`]: CTestCase::pause_faults
    pub(crate) fn unpause_faults(&self) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_unpause_faults(ctx, self.raw)
        }))
    }

    pub(crate) fn target(&self, score: f64, label: &str) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_target(ctx, self.raw, score, view(label.as_bytes()))
        }))
    }

    pub(crate) fn event(&self, label: &str) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_event(ctx, self.raw, view(label.as_bytes()))
        }))
    }

    pub(crate) fn event_value(&self, label: &str, value: f64) -> Result<(), hegel_result_t> {
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_event_value(ctx, self.raw, value, view(label.as_bytes()))
        }))
    }

    /// Fetch a root handle onto the document shared by this test case's
    /// family, creating it sized to `max_width` on first use. Every fetch
    /// passes the same `PRINTER_MAX_WIDTH`, so the engine's width-conflict
    /// check never fires. The document outlives the case's completion, so
    /// drawn values can be assembled during the body and read back after
    /// `mark_complete`.
    pub(crate) fn printer(&self, max_width: u64) -> PrinterHandle {
        let mut raw: *mut hegel_c::HegelPrinter = ptr::null_mut();
        with_printer_options(max_width, |options| {
            // SAFETY: self.raw is a live handle; &mut raw is a valid
            // out-param.
            require_ok(with_context(|ctx| unsafe {
                hegel_c::hegel_test_case_printer(ctx, self.raw, options, &mut raw)
            }));
        });
        PrinterHandle { raw }
    }

    /// Append a note to this handle's print region (`hegel_note`): whole
    /// lines, ordered with the handle's drawn values, indented with the
    /// region's block, prefixed with the handle's worker attribution, and
    /// held back by the engine while a drawn value is mid-print on the
    /// region.
    pub(crate) fn note(&self, text: &str) -> Result<(), PrinterCallError> {
        PrinterHandle::check(with_context(|ctx| unsafe {
            hegel_c::hegel_note(ctx, self.raw, view(text.as_bytes()))
        }))
    }

    /// Report the test case's outcome, with the [`FailureReport`] of an
    /// interesting (failing) status and `None` for any other. The engine
    /// rejects an incomplete call (`HEGEL_E_INVALID_ARG`), completing
    /// nothing.
    pub(crate) fn mark_complete(
        &self,
        status: hegel_c::hegel_status_t,
        failure: Option<&FailureReport<'_>>,
    ) -> Result<(), hegel_result_t> {
        let as_view = |s: Option<&str>| s.map(|s| view(s.as_bytes()));
        let origin = as_view(failure.map(|f| f.origin));
        let summary = as_view(failure.and_then(|f| f.summary));
        let detail = as_view(failure.and_then(|f| f.detail));
        let as_ptr = |s: &Option<hegel_c::hegel_string_t>| s.as_ref().map_or(ptr::null(), |s| s);
        // SAFETY: self.raw is a live handle; each string view borrows bytes
        // that outlive the call, which copies them.
        rc_to_unit(with_context(|ctx| unsafe {
            hegel_c::hegel_mark_complete(
                ctx,
                self.raw,
                status as u32,
                as_ptr(&origin),
                as_ptr(&summary),
                as_ptr(&detail),
            )
        }))
    }
}

/// What a failing test case hands [`CTestCase::mark_complete`]: its origin,
/// its one-line summary when the engine wants the case's output, and its
/// complete diagnostic when the engine wants its detail.
pub(crate) struct FailureReport<'a> {
    pub(crate) origin: &'a str,
    pub(crate) summary: Option<&'a str>,
    pub(crate) detail: Option<&'a str>,
}

impl Drop for CTestCase {
    fn drop(&mut self) {
        // SAFETY: every `CTestCase` is an independent libhegel handle this
        // frontend created (next_test_case or clone_handle) and is freed
        // exactly once here, dropping its reference to the test case.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_test_case_free(ctx, self.raw) });
    }
}

/// An owned libhegel collection handle (`hegel_collection_t`), freed on drop.
///
/// Built by [`CTestCase::new_collection`] and driven through
/// [`CTestCase::collection_more`] / [`CTestCase::collection_reject`] with any
/// handle of the same test-case family. The handle is independent of the test
/// case and run it was created under, so dropping it is safe in any order.
pub(crate) struct CollectionHandle {
    raw: *mut hegel_c::HegelCollection,
}

// SAFETY: libhegel guards the collection's state with its own lock (rejecting
// concurrent use with `HEGEL_E_CONCURRENT_USE`), so moving or sharing the
// handle across threads is sound.
unsafe impl Send for CollectionHandle {}
unsafe impl Sync for CollectionHandle {}

impl Drop for CollectionHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from a successful hegel_new_collection call and
        // is freed exactly once here.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_collection_free(ctx, self.raw) });
    }
}

/// An owned libhegel repeat-loop handle (`hegel_repeat_t`), freed on drop.
///
/// Built by [`CTestCase::new_repeat`] and driven through
/// [`CTestCase::repeat_more`] / [`CTestCase::repeat_failed`] with any
/// handle of the same test-case family. The handle is independent of the
/// test case and run it was created under, so dropping it is safe in any
/// order.
pub(crate) struct RepeatHandle {
    raw: *mut hegel_c::HegelRepeat,
}

// SAFETY: libhegel guards the loop's state with its own lock (rejecting
// concurrent use with `HEGEL_E_CONCURRENT_USE`), so moving or sharing the
// handle across threads is sound.
unsafe impl Send for RepeatHandle {}
unsafe impl Sync for RepeatHandle {}

impl Drop for RepeatHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from a successful hegel_new_repeat call and is
        // freed exactly once here.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_repeat_free(ctx, self.raw) });
    }
}

/// An owned libhegel recursion handle (`hegel_recursion_t`), freed on drop.
///
/// Built by [`CTestCase::new_recursion`] and driven through
/// [`CTestCase::recursion_branch`] / [`CTestCase::recursion_leaf`] /
/// [`CTestCase::recursion_retry`] / [`CTestCase::recursion_finish`] with
/// any handle of the same test-case
/// family. The scope serializes concurrent use internally, so it may be
/// shared between clone handles on parallel threads; it is independent of
/// the test case and run it was created under, so dropping it is safe in
/// any order.
pub(crate) struct RecursionHandle {
    raw: *mut hegel_c::HegelRecursion,
}

// SAFETY: libhegel guards the recursion scope's state with its own lock
// (serializing concurrent operations), so moving or sharing the handle
// across threads is sound.
unsafe impl Send for RecursionHandle {}
unsafe impl Sync for RecursionHandle {}

impl Drop for RecursionHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from a successful hegel_new_recursion call and
        // is freed exactly once here.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_recursion_free(ctx, self.raw) });
    }
}

/// An owned libhegel variable-pool handle (`hegel_pool_t`), freed on drop.
///
/// Built by [`CTestCase::new_pool`] and driven through
/// [`CTestCase::pool_add`] / [`CTestCase::pool_generate`] /
/// [`CTestCase::pool_restore`] with any handle of the same test-case
/// family. The pool serializes concurrent use internally, so it may be
/// shared between clone handles on parallel threads; it is independent of
/// the test case and run it was created under, so dropping it is safe in
/// any order.
pub(crate) struct PoolHandle {
    raw: *mut hegel_c::HegelPool,
}

// SAFETY: libhegel guards the pool's state with its own lock (serializing
// concurrent operations), so moving or sharing the handle across threads is
// sound.
unsafe impl Send for PoolHandle {}
unsafe impl Sync for PoolHandle {}

impl Drop for PoolHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from a successful hegel_new_pool call and is
        // freed exactly once here.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_pool_free(ctx, self.raw) });
    }
}

/// An owned libhegel state-machine handle (`hegel_state_machine_t`), freed on
/// drop.
///
/// Built by [`CTestCase::new_state_machine`] and driven through
/// [`CTestCase::state_machine_next_rule`] with any handle of the same
/// test-case family. The machine serializes concurrent use internally; it is
/// independent of the test case and run it was created under, so dropping it
/// is safe in any order.
pub(crate) struct StateMachineHandle {
    raw: *mut hegel_c::HegelStateMachine,
}

// SAFETY: libhegel guards the machine's state with its own lock (serializing
// concurrent operations), so moving or sharing the handle across threads is
// sound.
unsafe impl Send for StateMachineHandle {}
unsafe impl Sync for StateMachineHandle {}

impl Drop for StateMachineHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from a successful hegel_new_state_machine call
        // and is freed exactly once here.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_state_machine_free(ctx, self.raw) });
    }
}

/// An owned libhegel string-generator handle (`hegel_string_generator_t`),
/// freed on drop.
///
/// Built by the constructor methods, each of which validates its parameters
/// eagerly and returns `Err` with libhegel's diagnostic on invalid input.
/// The handle is immutable after construction, so it may be shared across
/// test cases and threads; generators cache one per configuration.
pub(crate) struct StringGenerator {
    raw: *mut hegel_c::HegelStringGenerator,
}

// SAFETY: a string generator is immutable after construction — libhegel only
// ever reads through the pointer — so sharing across threads is sound.
unsafe impl Send for StringGenerator {}
unsafe impl Sync for StringGenerator {}

impl std::fmt::Debug for StringGenerator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StringGenerator").finish_non_exhaustive()
    }
}

impl StringGenerator {
    /// Build a text generator over the alphabet described by the fields.
    /// `max_codepoint` of `None` means unconstrained.
    pub(crate) fn text(
        min_size: u64,
        max_size: u64,
        codec: Option<&str>,
        min_codepoint: u32,
        max_codepoint: Option<u32>,
        categories: Option<&[String]>,
        exclude_categories: Option<&[String]>,
        include_characters: Option<&str>,
        exclude_characters: Option<&str>,
    ) -> Result<Self, String> {
        let category_ptrs: Option<Vec<hegel_c::hegel_string_t>> =
            categories.map(|cats| cats.iter().map(|c| view(c.as_bytes())).collect());
        let exclude_category_ptrs: Option<Vec<hegel_c::hegel_string_t>> =
            exclude_categories.map(|cats| cats.iter().map(|c| view(c.as_bytes())).collect());

        let mut raw: *mut hegel_c::HegelStringGenerator = ptr::null_mut();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_string_generator_text(
                ctx,
                min_size,
                max_size,
                codec
                    .map(|s| view(s.as_bytes()))
                    .as_ref()
                    .map_or(ptr::null(), |s| s),
                min_codepoint,
                max_codepoint.unwrap_or(u32::MAX),
                category_ptrs.as_ref().map_or(ptr::null(), |p| p.as_ptr()),
                category_ptrs.as_ref().map_or(0, |p| p.len()),
                exclude_category_ptrs
                    .as_ref()
                    .map_or(ptr::null(), |p| p.as_ptr()),
                exclude_category_ptrs.as_ref().map_or(0, |p| p.len()),
                include_characters
                    .map_or(hegel_c::hegel_string_t::default(), |s| view(s.as_bytes())),
                exclude_characters
                    .map_or(hegel_c::hegel_string_t::default(), |s| view(s.as_bytes())),
                &mut raw,
            )
        });
        Self::from_construction(rc, raw)
    }

    /// Build a regex generator; `alphabet` must be a text generator.
    pub(crate) fn regex(
        pattern: &str,
        fullmatch: bool,
        alphabet: Option<&StringGenerator>,
    ) -> Result<Self, String> {
        let mut raw: *mut hegel_c::HegelStringGenerator = ptr::null_mut();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_string_generator_regex(
                ctx,
                view(pattern.as_bytes()),
                fullmatch,
                alphabet.map_or(ptr::null(), |a| a.raw),
                &mut raw,
            )
        });
        Self::from_construction(rc, raw)
    }

    pub(crate) fn email() -> Result<Self, String> {
        let mut raw: *mut hegel_c::HegelStringGenerator = ptr::null_mut();
        let rc =
            with_context(|ctx| unsafe { hegel_c::hegel_string_generator_email(ctx, &mut raw) });
        Self::from_construction(rc, raw)
    }

    pub(crate) fn url() -> Result<Self, String> {
        let mut raw: *mut hegel_c::HegelStringGenerator = ptr::null_mut();
        let rc = with_context(|ctx| unsafe { hegel_c::hegel_string_generator_url(ctx, &mut raw) });
        Self::from_construction(rc, raw)
    }

    pub(crate) fn domain(max_length: u64) -> Result<Self, String> {
        let mut raw: *mut hegel_c::HegelStringGenerator = ptr::null_mut();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_string_generator_domain(ctx, max_length, &mut raw)
        });
        Self::from_construction(rc, raw)
    }

    fn from_construction(
        rc: hegel_result_t,
        raw: *mut hegel_c::HegelStringGenerator,
    ) -> Result<Self, String> {
        if rc != hegel_result_t::HEGEL_OK {
            return Err(last_error_string());
        }
        Ok(StringGenerator { raw })
    }
}

impl Drop for StringGenerator {
    fn drop(&mut self) {
        // SAFETY: `raw` came from a hegel_string_generator_* constructor and
        // is freed exactly once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_string_generator_free(ctx, self.raw) });
    }
}

/// An owned libhegel grammar handle (`hegel_grammar_t`), freed on drop.
///
/// Built by [`Grammar::new`] from a grammar in Lark's syntax, which libhegel
/// checks and compiles eagerly, returning `Err` with its diagnostic on a bad
/// grammar or option. The handle is immutable after construction, so it may
/// be shared across test cases and threads; the generator caches one per
/// configuration.
pub(crate) struct Grammar {
    raw: *mut hegel_c::HegelGrammar,
}

// SAFETY: `hegel_grammar_new` allocates the handle through libhegel's
// `into_raw_send_sync`, which requires the engine's grammar to be `Send`
// and `Sync`, so sharing the pointer across threads is sound.
unsafe impl Send for Grammar {}
unsafe impl Sync for Grammar {}

impl std::fmt::Debug for Grammar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grammar").finish_non_exhaustive()
    }
}

/// An owned grammar builder handle (`hegel_grammar_builder_t`), freed on
/// drop.
struct GrammarBuilder {
    raw: *mut hegel_c::HegelGrammarBuilder,
}

impl GrammarBuilder {
    /// A builder for `text` with every file it imports read from `dir`,
    /// or reported missing when `dir` has no such file (or is `None`).
    fn new(text: &str, dir: Option<&Path>) -> Result<Self, String> {
        let mut raw: *mut hegel_c::HegelGrammarBuilder = ptr::null_mut();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_grammar_builder_new(ctx, view(text.as_bytes()), &mut raw)
        });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(last_error_string());
        }
        let builder = GrammarBuilder { raw };
        let mut index = 0;
        while let Some(path) = builder.file(index) {
            let text = match dir {
                Some(dir) => read_grammar_file(&dir.join(&path))?,
                None => None,
            };
            let text = text.as_ref().map(|t| view(t.as_bytes()));
            let rc = with_context(|ctx| unsafe {
                hegel_c::hegel_grammar_builder_provide(
                    ctx,
                    builder.raw,
                    index,
                    text.as_ref().map_or(ptr::null(), std::ptr::from_ref),
                )
            });
            if rc != hegel_result_t::HEGEL_OK {
                return Err(last_error_string());
            }
            index += 1;
        }
        Ok(builder)
    }

    /// The path of the `index`th file the grammar needs, or `None` past
    /// the end of the list.
    fn file(&self, index: usize) -> Option<String> {
        let mut path = hegel_c::hegel_string_t::default();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_grammar_builder_file(ctx, self.raw, index, &mut path)
        });
        if rc == hegel_result_t::HEGEL_E_NOT_FOUND {
            return None;
        }
        require_ok(rc);
        Some(string_value(path))
    }
}

impl Drop for GrammarBuilder {
    fn drop(&mut self) {
        // SAFETY: `raw` came from `hegel_grammar_builder_new` and is freed
        // exactly once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_grammar_builder_free(ctx, self.raw) });
    }
}

/// The text of the grammar file `file`, or `None` when there is none.
fn read_grammar_file(file: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(format!("Could not read grammar `{}`: {e}", file.display())),
    }
}

impl Grammar {
    /// Compile `text`, a grammar in Lark's syntax, generating strings of the
    /// rule `start` (`None` for Lark's default, `start`). `max_size` and
    /// `max_depth` of `0` take the engine's defaults. `alphabet` constrains
    /// the characters of every terminal drawn from its pattern, `explicit`
    /// names the terminals whose values the caller supplies to a
    /// [`start_draw`](Self::start_draw), and `import_dir` is the
    /// directory `%import`ed grammars are read from.
    pub(crate) fn new(
        text: &str,
        start: Option<&str>,
        max_size: u64,
        max_depth: u32,
        alphabet: Option<&StringGenerator>,
        explicit: &[String],
        import_dir: Option<&Path>,
    ) -> Result<Self, String> {
        let builder = GrammarBuilder::new(text, import_dir)?;
        let c_start = start.map(|s| view(s.as_bytes()));
        let name_ptrs: Vec<hegel_c::hegel_string_t> =
            explicit.iter().map(|name| view(name.as_bytes())).collect();
        let mut raw: *mut hegel_c::HegelGrammar = ptr::null_mut();
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_grammar_new(
                ctx,
                builder.raw,
                c_start.as_ref().map_or(ptr::null(), std::ptr::from_ref),
                max_size,
                max_depth,
                alphabet.map_or(ptr::null(), |a| a.raw.cast_const()),
                name_ptrs.as_ptr(),
                explicit.len(),
                &mut raw,
            )
        });
        if rc != hegel_result_t::HEGEL_OK {
            return Err(last_error_string());
        }
        Ok(Grammar { raw })
    }

    /// Start a draw of a string of this grammar whose explicit terminals
    /// take values the caller supplies (`hegel_grammar_draw_new`), of at
    /// most `max_size` characters, values included, or up to the
    /// grammar's own cap for 0.
    pub(crate) fn start_draw(&self, max_size: u64) -> GrammarDraw<'_> {
        let mut raw: *mut hegel_c::HegelGrammarDraw = ptr::null_mut();
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_grammar_draw_new(ctx, self.raw, max_size, &mut raw)
        }));
        GrammarDraw {
            raw,
            _grammar: std::marker::PhantomData,
        }
    }
}

impl Drop for Grammar {
    fn drop(&mut self) {
        // SAFETY: `raw` came from `hegel_grammar_new` and is freed exactly
        // once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_grammar_free(ctx, self.raw) });
    }
}

/// An owned grammar draw handle (`hegel_grammar_draw_t`), freed on drop:
/// one string of a grammar with explicit terminals, which libhegel draws
/// and splices while the caller supplies each terminal's value. It borrows
/// the grammar, which must outlive it.
pub(crate) struct GrammarDraw<'g> {
    raw: *mut hegel_c::HegelGrammarDraw,
    _grammar: std::marker::PhantomData<&'g Grammar>,
}

impl GrammarDraw<'_> {
    /// Supply the value of the explicit terminal
    /// [`CTestCase::grammar_draw_next`] asked for.
    pub(crate) fn provide(&self, value: &str) {
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_grammar_draw_provide(ctx, self.raw, view(value.as_bytes()))
        }));
    }

    /// The finished string, once [`CTestCase::grammar_draw_next`] has
    /// reported that no terminal is left.
    pub(crate) fn result(&self) -> String {
        let mut result = hegel_c::hegel_owned_string_t {
            data: ptr::null(),
            len: 0,
        };
        let rc = with_context(|ctx| unsafe {
            hegel_c::hegel_grammar_draw_result(ctx, self.raw, &mut result)
        });
        take_string_result(rc, result).unwrap_or_else(|rc| crate::test_case::raise_for_rc(rc))
    }
}

impl Drop for GrammarDraw<'_> {
    fn drop(&mut self) {
        // SAFETY: `raw` came from `hegel_grammar_draw_new` and is freed
        // exactly once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_grammar_draw_free(ctx, self.raw) });
    }
}

/// An owned libhegel pretty-printer handle (`hegel_printer_t`), freed on
/// drop.
///
/// Wraps one handle onto an engine-side document; the engine shares the
/// document between handles (a deferred slot handle points into the same
/// document as its root), so dropping a handle never discards content.
/// Methods return `Err` with libhegel's diagnostic on misuse;
/// [`crate::pretty::PrettyPrinter`] decides which of those to tolerate and
/// which to raise.
pub(crate) struct PrinterHandle {
    raw: *mut hegel_c::HegelPrinter,
}

// SAFETY: the engine synchronizes every printer call on the document's own
// lock, so handles may be used and dropped from any thread.
unsafe impl Send for PrinterHandle {}
unsafe impl Sync for PrinterHandle {}

impl std::fmt::Debug for PrinterHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrinterHandle").finish_non_exhaustive()
    }
}

/// How a printer operation failed: the region it addresses is dead (a
/// straggling writer after the document was read — callers treat this as a
/// silent no-op), or genuine misuse carrying libhegel's diagnostic.
pub(crate) enum PrinterCallError {
    DeadRegion,
    Other(String),
}

/// Run `f` with an engine printer-options handle configured for `max_width`,
/// freeing the handle afterwards (options only parameterize construction, so
/// they never outlive the constructing call).
fn with_printer_options(max_width: u64, f: impl FnOnce(*const hegel_c::HegelPrinterOptions)) {
    let mut options: *mut hegel_c::HegelPrinterOptions = ptr::null_mut();
    require_ok(with_context(|ctx| unsafe {
        hegel_c::hegel_printer_options_new(ctx, &mut options)
    }));
    require_ok(with_context(|ctx| unsafe {
        hegel_c::hegel_printer_options_set_max_width(ctx, options, max_width)
    }));
    f(options);
    require_ok(with_context(|ctx| unsafe {
        hegel_c::hegel_printer_options_free(ctx, options)
    }));
}

impl PrinterHandle {
    /// Create a standalone document that keeps lines within `max_width`
    /// characters.
    pub(crate) fn new(max_width: u64) -> Self {
        let mut raw: *mut hegel_c::HegelPrinter = ptr::null_mut();
        with_printer_options(max_width, |options| {
            require_ok(with_context(|ctx| unsafe {
                hegel_c::hegel_printer_new(ctx, options, &mut raw)
            }));
        });
        PrinterHandle { raw }
    }

    fn check(rc: hegel_result_t) -> Result<(), PrinterCallError> {
        match rc {
            hegel_result_t::HEGEL_OK => Ok(()),
            // The handle pointer is always live here, so an invalid-handle
            // code can only mean its region has died (the document was
            // already read, or the region's anchor was retracted).
            hegel_result_t::HEGEL_E_INVALID_HANDLE => Err(PrinterCallError::DeadRegion),
            _ => Err(PrinterCallError::Other(last_error_string())),
        }
    }

    /// Whether this handle's region can still be written to: `false` once
    /// the document has been read, or — for a deferred slot — once the
    /// speculative region its anchor sat inside was aborted.
    pub(crate) fn is_live(&self) -> bool {
        let mut live = false;
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_is_live(ctx, self.raw, &mut live)
        }));
        live
    }

    /// Emit literal text. Must not contain newlines.
    pub(crate) fn text(&self, s: &str) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_text(ctx, self.raw, view(s.as_bytes()))
        }))
    }

    /// Emit a break point rendering as `sep` when the enclosing group fits.
    pub(crate) fn breakable(&self, sep: &str) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_breakable(ctx, self.raw, view(sep.as_bytes()))
        }))
    }

    /// Emit `text` only if the innermost open group renders broken.
    pub(crate) fn if_break(&self, text: &str) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_if_break(ctx, self.raw, view(text.as_bytes()))
        }))
    }

    /// Emit an unconditional newline plus the current indentation.
    pub(crate) fn hard_break(&self) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_hard_break(ctx, self.raw)
        }))
    }

    /// Attach a comment (passed in full rendered form) to the line currently
    /// being written: it is emitted at the end of that line, forces every
    /// open group to break, and is excluded from width accounting.
    pub(crate) fn comment(&self, text: &str) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_comment(ctx, self.raw, view(text.as_bytes()))
        }))
    }

    /// Open a group: emit `open`, then indent subsequent break points by
    /// `indent`.
    pub(crate) fn begin_group(&self, indent: u64, open: &str) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_begin_group(ctx, self.raw, indent, view(open.as_bytes()))
        }))
    }

    /// Close the innermost group: undo its `begin_group` indentation, then
    /// emit `close`.
    pub(crate) fn end_group(&self, close: &str) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_end_group(ctx, self.raw, view(close.as_bytes()))
        }))
    }

    /// Re-emit a flat debug representation through the document's groups
    /// and break points (see `hegel_printer_reflow`). Newlines are honored
    /// as hard breaks.
    pub(crate) fn reflow(&self, repr: &str) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_reflow(ctx, self.raw, ptr::null(), view(repr.as_bytes()))
        }))
    }

    /// Adjust the indentation applied by subsequent break points.
    pub(crate) fn shift_indent(&self, delta: i64) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_shift_indent(ctx, self.raw, delta)
        }))
    }

    /// Open a deferred hole at this handle's current position and return a
    /// handle onto its slot. Content written to the slot is spliced in at
    /// the hole's position when [`PrinterHandle::resolve`] runs.
    pub(crate) fn deferred(&self) -> Result<PrinterHandle, PrinterCallError> {
        let mut raw: *mut hegel_c::HegelPrinter = ptr::null_mut();
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_deferred(ctx, self.raw, &mut raw)
        }))?;
        Ok(PrinterHandle { raw })
    }

    /// Splice every deferred hole's content in at its position; all slots of
    /// the session die.
    pub(crate) fn resolve(&self) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_resolve(ctx, self.raw)
        }))
    }

    /// Open a speculative region: subsequent output buffers until committed
    /// or aborted.
    pub(crate) fn begin_speculative(&self) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_begin_speculative(ctx, self.raw)
        }))
    }

    /// Close the innermost speculative region, keeping its content.
    pub(crate) fn commit_speculative(&self) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_commit_speculative(ctx, self.raw)
        }))
    }

    /// Close the innermost speculative region, discarding its content.
    pub(crate) fn abort_speculative(&self) -> Result<(), PrinterCallError> {
        Self::check(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_abort_speculative(ctx, self.raw)
        }))
    }

    /// Flush pending break points and read everything printed so far.
    pub(crate) fn value(&self) -> Result<String, PrinterCallError> {
        // SAFETY: self.raw is a live handle and `out` a valid out-param.
        self.read_value(|ctx, out| unsafe { hegel_c::hegel_printer_value(ctx, self.raw, out) })
    }

    /// The innermost speculative region open on this handle, laid out on
    /// its own (`hegel_printer_speculative_value`): the representation of
    /// the draw printed inside it. The region stays open.
    pub(crate) fn speculative_value(&self) -> Result<String, PrinterCallError> {
        // SAFETY: self.raw is a live handle and `out` a valid out-param.
        self.read_value(|ctx, out| unsafe {
            hegel_c::hegel_printer_speculative_value(ctx, self.raw, out)
        })
    }

    /// Run a call that fills an engine-allocated value buffer, copy the
    /// text out and release the buffer.
    fn read_value(
        &self,
        call: impl FnOnce(
            *mut hegel_c::HegelContext,
            *mut hegel_c::hegel_printer_value_result_t,
        ) -> hegel_result_t,
    ) -> Result<String, PrinterCallError> {
        let mut result = hegel_c::hegel_printer_value_result_t {
            data: ptr::null_mut(),
            len: 0,
        };
        Self::check(with_context(|ctx| call(ctx, &mut result)))?;
        // SAFETY: on success the engine guarantees `data` is a non-null
        // engine-allocated buffer of `len` bytes; it is copied out and then
        // released exactly once via hegel_printer_value_result_free.
        let bytes =
            unsafe { std::slice::from_raw_parts(result.data.cast::<u8>(), result.len) }.to_vec();
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_printer_value_result_free(ctx, &mut result)
        }));
        Ok(string_from_engine_bytes(bytes))
    }
}

impl Drop for PrinterHandle {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_printer_new / hegel_printer_deferred /
        // hegel_test_case_printer and is freed exactly once here.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_printer_free(ctx, self.raw) });
    }
}

/// Why a run errored, as read from `hegel_run_result_error_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunErrorKind {
    /// A health check failed.
    HealthCheck(HealthCheck),
    /// The test behaved nondeterministically under the `error` strictness
    /// (both `HEGEL_RUN_ERROR_FLAKY` and `HEGEL_RUN_ERROR_NONDETERMINISTIC`).
    Flaky,
    /// No valid test case could be generated.
    Unsatisfiable,
    /// Any other run error: a usage error, or a bug in Hegel.
    Other,
}

/// Owned snapshot of a finished run's aggregate result, independent of the
/// [`RunHandle`] it was read from; released via `hegel_run_result_free` on
/// drop.
pub(crate) struct RunResult {
    raw: *mut hegel_c::HegelRunResult,
}

impl RunResult {
    pub(crate) fn status(&self) -> hegel_c::hegel_run_status_t {
        let mut status = hegel_c::hegel_run_status_t::HEGEL_RUN_STATUS_ERROR;
        // SAFETY: self.raw is this snapshot's live pointer; &mut status is valid.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_run_result_status(ctx, self.raw, &mut status)
        }));
        status
    }

    /// Run-level error message (failed health check, nondeterminism, engine
    /// panic), or `None` for a normal run.
    pub(crate) fn error(&self) -> Option<String> {
        let mut p = ptr::null();
        // SAFETY: self.raw is this snapshot's live pointer; &mut p is valid.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_run_result_error(ctx, self.raw, &mut p)
        }));
        optional_string(p)
    }

    /// Why the run errored (`hegel_run_result_error_kind`), for a run whose
    /// status is `HEGEL_RUN_STATUS_ERROR`.
    pub(crate) fn error_kind(&self) -> RunErrorKind {
        use hegel_c::hegel_run_error_kind_t as k;
        let mut kind = k::HEGEL_RUN_ERROR_NONE;
        let mut health_check = 0u32;
        // SAFETY: self.raw is this snapshot's live pointer; both out
        // pointers are valid.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_run_result_error_kind(ctx, self.raw, &mut kind, &mut health_check)
        }));
        run_error_kind(kind, health_check)
    }

    pub(crate) fn failure_count(&self) -> usize {
        let mut count = 0;
        // SAFETY: self.raw is this snapshot's live pointer; &mut count is valid.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_run_result_failure_count(ctx, self.raw, &mut count)
        }));
        count
    }

    /// The `index`-th distinct failure; `index` must be less than
    /// [`failure_count`](Self::failure_count) (libhegel rejects an
    /// out-of-range index). The strings are copied out and the libhegel
    /// failure snapshot released before returning.
    pub(crate) fn failure(&self, index: usize) -> Failure {
        let mut f: *mut hegel_c::HegelFailure = ptr::null_mut();
        // SAFETY: self.raw is this snapshot's live pointer; &mut f is valid.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_run_result_failure(ctx, self.raw, index, &mut f)
        }));
        let mut origin = hegel_c::hegel_string_t::default();
        let mut blob = ptr::null();
        let mut caveat = ptr::null();
        let mut output = ptr::null();
        let mut diagnostic = ptr::null();
        // SAFETY: f is the failure snapshot allocated above; it is freed
        // exactly once, after the strings have been copied out by string_value.
        with_context(|ctx| unsafe {
            require_ok(hegel_c::hegel_failure_origin(ctx, f, &mut origin));
            require_ok(hegel_c::hegel_failure_reproduction_blob(ctx, f, &mut blob));
            require_ok(hegel_c::hegel_failure_caveat(ctx, f, &mut caveat));
            require_ok(hegel_c::hegel_failure_output(ctx, f, &mut output));
            require_ok(hegel_c::hegel_failure_diagnostic(ctx, f, &mut diagnostic));
            let failure = Failure {
                origin: string_value(origin),
                reproduce_blob: optional_string(blob),
                caveat: optional_string(caveat),
                output: optional_string(output),
                diagnostic: optional_string(diagnostic),
            };
            require_ok(hegel_c::hegel_failure_free(ctx, f));
            failure
        })
    }
}

impl Drop for RunResult {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_run_result and is freed exactly once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_run_result_free(ctx, self.raw) });
    }
}

/// A distinct failure read out of a finished run: the origin it was
/// grouped under (matching the origin the client reported the failing
/// cases with), the reproduce blob when the engine produced one, the
/// confirmation caveat when the run handled nondeterminism, and what the
/// engine kept of a failing execution stamped for capture — its printed
/// lines and its diagnostic — when there was one.
pub(crate) struct Failure {
    pub(crate) origin: String,
    pub(crate) reproduce_blob: Option<String>,
    pub(crate) caveat: Option<String>,
    pub(crate) output: Option<String>,
    pub(crate) diagnostic: Option<String>,
}

/// Translate the code of a configuring or querying call into the engine's
/// diagnostic for the caller to report as a usage error.
fn rc_to_diagnostic(rc: hegel_result_t) -> Result<(), String> {
    rc_to_unit(rc).map_err(|_| last_error_string())
}

/// The engine's bundled time zone database release (`hegel_tzdb_version`).
pub(crate) fn tzdb_version() -> String {
    let mut p = hegel_c::hegel_string_t::default();
    // SAFETY: &mut p is a valid out-parameter; the engine sets it to a
    // static string.
    require_ok(with_context(|ctx| unsafe {
        hegel_c::hegel_tzdb_version(ctx, &mut p)
    }));
    static_string(p)
}

/// Copy a static string the engine returned.
fn static_string(p: hegel_c::hegel_string_t) -> String {
    if p.len == 0 {
        return String::new();
    }
    // SAFETY: the engine's static strings are valid for `len` bytes for
    // the program's lifetime.
    let bytes = unsafe { std::slice::from_raw_parts(p.data.cast::<u8>(), p.len) }.to_vec();
    string_from_engine_bytes(bytes)
}

/// The value a zoned datetime out-parameter holds before the engine
/// writes it.
const BLANK_ZONED_DATETIME: hegel_c::hegel_zoned_datetime_t = hegel_c::hegel_zoned_datetime_t {
    civil: crate::test_case::full_ranges::MIN_DATETIME,
    offset_seconds: 0,
    offset_known: false,
    fold: false,
    kind: hegel_c::hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_UNIQUE,
    offset_before: 0,
    offset_after: 0,
    timestamp: hegel_c::hegel_timestamp_t {
        second: 0,
        nanosecond: 0,
    },
};

/// The canonical text a `hegel_format_*` call writes, which no value makes
/// fail.
fn formatted(
    format: impl FnOnce(
        *mut hegel_c::HegelContext,
        *mut hegel_c::hegel_owned_string_t,
    ) -> hegel_result_t,
) -> String {
    let mut out = hegel_c::hegel_owned_string_t {
        data: ptr::null(),
        len: 0,
    };
    let rc = with_context(|ctx| format(ctx, &mut out));
    take_string_result(rc, out).unwrap_or_else(|rc| crate::test_case::raise_for_rc(rc))
}

/// The engine's text of a date (`hegel_format_date`).
pub(crate) fn format_date(value: hegel_c::hegel_date_t) -> String {
    // SAFETY: `out` is a valid out-parameter.
    formatted(|ctx, out| unsafe { hegel_c::hegel_format_date(ctx, value, out) })
}

/// The engine's text of a time of day (`hegel_format_time`).
pub(crate) fn format_time(value: hegel_c::hegel_time_t) -> String {
    // SAFETY: `out` is a valid out-parameter.
    formatted(|ctx, out| unsafe { hegel_c::hegel_format_time(ctx, value, out) })
}

/// The engine's text of a naive datetime (`hegel_format_datetime`).
pub(crate) fn format_datetime(value: hegel_c::hegel_datetime_t) -> String {
    // SAFETY: `out` is a valid out-parameter.
    formatted(|ctx, out| unsafe { hegel_c::hegel_format_datetime(ctx, value, out) })
}

/// The engine's text of an instant (`hegel_format_timestamp`).
pub(crate) fn format_timestamp(value: hegel_c::hegel_timestamp_t) -> String {
    // SAFETY: `out` is a valid out-parameter.
    formatted(|ctx, out| unsafe { hegel_c::hegel_format_timestamp(ctx, value, out) })
}

/// The engine's text of a UTC offset (`hegel_format_offset`).
pub(crate) fn format_offset(value: hegel_c::hegel_offset_t) -> String {
    // SAFETY: `out` is a valid out-parameter.
    formatted(|ctx, out| unsafe { hegel_c::hegel_format_offset(ctx, value, out) })
}

/// The engine's text of a duration (`hegel_format_duration`).
pub(crate) fn format_duration(value: hegel_c::hegel_duration_t) -> String {
    // SAFETY: `out` is a valid out-parameter.
    formatted(|ctx, out| unsafe { hegel_c::hegel_format_duration(ctx, value, out) })
}

/// The engine's text of a calendar span (`hegel_format_span`).
pub(crate) fn format_span(value: &hegel_c::hegel_span_t) -> String {
    // SAFETY: `value` is read during the call and `out` is a valid
    // out-parameter.
    formatted(|ctx, out| unsafe { hegel_c::hegel_format_span(ctx, value, out) })
}

/// The engine's text of a zoned datetime in the zone `zone`
/// (`hegel_format_zoned_datetime`).
pub(crate) fn format_zoned_datetime(value: &hegel_c::hegel_zoned_datetime_t, zone: &str) -> String {
    // SAFETY: `value` and the zone name are read during the call and `out`
    // is a valid out-parameter.
    formatted(|ctx, out| unsafe {
        hegel_c::hegel_format_zoned_datetime(ctx, value, view(zone.as_bytes()), out)
    })
}

/// Classify the wall time `civil` in the zone `name` of `source`, or of
/// the default source (`hegel_timezone_resolve_in`); `Err` carries the
/// engine's diagnostic for an unknown name, an invalid datetime or a
/// failed load.
pub(crate) fn timezone_resolve(
    source: Option<&ZoneSourceHandle>,
    name: &str,
    civil: hegel_c::hegel_datetime_t,
) -> Result<hegel_c::hegel_timezone_resolution_t, String> {
    let mut out = hegel_c::hegel_timezone_resolution_t {
        kind: hegel_c::hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_UNIQUE,
        offset_before: 0,
        offset_after: 0,
        offset_seconds: 0,
        offset_known: false,
        timestamp: hegel_c::hegel_timestamp_t {
            second: 0,
            nanosecond: 0,
        },
    };
    // SAFETY: the name outlives the call and &mut out is a valid
    // out-parameter.
    let rc = with_context(|ctx| unsafe {
        hegel_c::hegel_timezone_resolve_in(
            ctx,
            source_ptr(source),
            view(name.as_bytes()),
            civil,
            &mut out,
        )
    });
    rc_to_diagnostic(rc).map(|()| out)
}

/// The offset of a zone at an instant, with the abbreviation copied out
/// of the engine's static string.
pub(crate) struct ZoneOffsetRaw {
    pub(crate) seconds: i32,
    pub(crate) known: bool,
    pub(crate) is_dst: bool,
    pub(crate) abbreviation: String,
}

/// The offset the zone `name` of `source`, or of the default source, has
/// in force at `timestamp` (`hegel_timezone_offset_at_in`); `Err` carries
/// the engine's diagnostic for an unknown name, an out-of-range timestamp
/// or a failed load.
pub(crate) fn timezone_offset_at(
    source: Option<&ZoneSourceHandle>,
    name: &str,
    timestamp: hegel_c::hegel_timestamp_t,
) -> Result<ZoneOffsetRaw, String> {
    let mut out = hegel_c::hegel_timezone_offset_t {
        offset_seconds: 0,
        offset_known: false,
        is_dst: false,
        abbreviation: hegel_c::hegel_string_t::default(),
    };
    // SAFETY: the name outlives the call and &mut out is a valid
    // out-parameter; on success the abbreviation is a static string.
    let rc = with_context(|ctx| unsafe {
        hegel_c::hegel_timezone_offset_at_in(
            ctx,
            source_ptr(source),
            view(name.as_bytes()),
            timestamp,
            &mut out,
        )
    });
    rc_to_diagnostic(rc)?;
    Ok(ZoneOffsetRaw {
        seconds: out.offset_seconds,
        known: out.offset_known,
        is_dst: out.is_dst,
        abbreviation: static_string(out.abbreviation),
    })
}

/// What the engine knows about a time zone name, with the primary name
/// copied out of the engine's static string.
pub(crate) struct ZoneInfoRaw {
    pub(crate) primary_name: String,
    pub(crate) is_link: bool,
    pub(crate) rank: u16,
    pub(crate) tags: u32,
}

/// What the engine knows about the zone `name` of `source`, or of the
/// default source (`hegel_timezone_info_in`): `None` for a name the source
/// lacks, and `Err` with the engine's diagnostic when loading its data
/// fails.
pub(crate) fn timezone_info(
    source: Option<&ZoneSourceHandle>,
    name: &str,
) -> Result<Option<ZoneInfoRaw>, String> {
    let mut out = hegel_c::hegel_timezone_info_t {
        known: false,
        primary_name: hegel_c::hegel_string_t::default(),
        is_link: false,
        rank: 0,
        tags: 0,
    };
    // SAFETY: the name outlives the call and &mut out is a valid
    // out-parameter; a known name's primary name is a static string.
    rc_to_diagnostic(with_context(|ctx| unsafe {
        hegel_c::hegel_timezone_info_in(ctx, source_ptr(source), view(name.as_bytes()), &mut out)
    }))?;
    if !out.known {
        return Ok(None);
    }
    Ok(Some(ZoneInfoRaw {
        primary_name: static_string(out.primary_name),
        is_link: out.is_link,
        rank: out.rank,
        tags: out.tags,
    }))
}

/// An owned libhegel date-options handle (`hegel_date_options_t`), freed
/// on drop: the weekday and month masks of a date draw. Each setter
/// returns `Err` with the engine's diagnostic for a mask it rejects. The
/// handle is only read once configured, so it may be shared across test
/// cases and threads.
pub(crate) struct DateOptions {
    raw: *mut hegel_c::HegelDateOptions,
}

// SAFETY: the engine only reads the options during a draw, so sharing the
// configured handle across threads is sound.
unsafe impl Send for DateOptions {}
unsafe impl Sync for DateOptions {}

impl std::fmt::Debug for DateOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DateOptions").finish_non_exhaustive()
    }
}

impl DateOptions {
    /// Options allowing every weekday and month.
    pub(crate) fn new() -> Self {
        let mut raw: *mut hegel_c::HegelDateOptions = ptr::null_mut();
        // SAFETY: &mut raw is a valid out-parameter.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_date_options_new(ctx, &mut raw)
        }));
        DateOptions { raw }
    }

    /// Allow only the weekdays in `mask` (bit 0 Monday to bit 6 Sunday).
    pub(crate) fn set_weekdays(&mut self, mask: u32) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_date_options_set_weekdays(ctx, self.raw, mask)
        }))
    }

    /// Allow only the months in `mask` (bit 0 January to bit 11 December).
    pub(crate) fn set_months(&mut self, mask: u32) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_date_options_set_months(ctx, self.raw, mask)
        }))
    }
}

impl Drop for DateOptions {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_date_options_new and is freed
        // exactly once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_date_options_free(ctx, self.raw) });
    }
}

/// An owned libhegel span-spec handle (`hegel_span_spec_t`), freed on
/// drop: the per-unit bounds and sign policy of a calendar span draw. Each
/// setter returns `Err` with the engine's diagnostic for a configuration
/// it rejects. The handle is only read once configured, so it may be
/// shared across test cases and threads.
pub(crate) struct SpanSpec {
    raw: *mut hegel_c::HegelSpanSpec,
}

// SAFETY: the engine only reads the spec during a draw, so sharing the
// configured handle across threads is sound.
unsafe impl Send for SpanSpec {}
unsafe impl Sync for SpanSpec {}

impl std::fmt::Debug for SpanSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpanSpec").finish_non_exhaustive()
    }
}

impl SpanSpec {
    /// A spec with no unit enabled and the uniform sign policy.
    pub(crate) fn new() -> Self {
        let mut raw: *mut hegel_c::HegelSpanSpec = ptr::null_mut();
        // SAFETY: &mut raw is a valid out-parameter.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_span_spec_new(ctx, &mut raw)
        }));
        SpanSpec { raw }
    }

    /// Enable the `hegel_span_unit_t` unit `unit` with the inclusive
    /// bounds `[min, max]`.
    pub(crate) fn set_unit_bounds(&mut self, unit: u32, min: i64, max: i64) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_span_spec_set_unit_bounds(ctx, self.raw, unit, min, max)
        }))
    }

    /// Set the `hegel_span_sign_t` policy `sign`.
    pub(crate) fn set_sign(&mut self, sign: u32) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_span_spec_set_sign(ctx, self.raw, sign)
        }))
    }

    /// Check the settings together, as a draw from the spec would.
    pub(crate) fn validate(&self) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_span_spec_validate(ctx, self.raw)
        }))
    }
}

impl Drop for SpanSpec {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_span_spec_new and is freed exactly
        // once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_span_spec_free(ctx, self.raw) });
    }
}

/// An owned libhegel time-zone-spec handle (`hegel_timezone_spec_t`),
/// freed on drop: the names a time zone draw may yield. Each setter
/// returns `Err` with the engine's diagnostic for an argument it rejects,
/// and `validate` for settings that do not fit together. The handle is
/// only read once configured, so it may be shared across test cases and
/// threads.
pub(crate) struct TimeZoneSpec {
    raw: *mut hegel_c::HegelTimezoneSpec,
}

// SAFETY: the engine only reads the spec during a draw, so sharing the
// configured handle across threads is sound.
unsafe impl Send for TimeZoneSpec {}
unsafe impl Sync for TimeZoneSpec {}

impl std::fmt::Debug for TimeZoneSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TimeZoneSpec").finish_non_exhaustive()
    }
}

impl TimeZoneSpec {
    /// A spec allowing every bundled name, links in, legacy names and
    /// `Etc/Unknown` out.
    pub(crate) fn new() -> Self {
        let mut raw: *mut hegel_c::HegelTimezoneSpec = ptr::null_mut();
        // SAFETY: &mut raw is a valid out-parameter.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_timezone_spec_new(ctx, &mut raw)
        }));
        TimeZoneSpec { raw }
    }

    /// Draw from `source` rather than the default source.
    pub(crate) fn set_source(&mut self, source: &ZoneSourceHandle) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_timezone_spec_set_source(ctx, self.raw, source.as_ptr())
        }))
    }

    /// Restrict the draw to `names`.
    pub(crate) fn set_names(&mut self, names: &[String]) -> Result<(), String> {
        let views: Vec<hegel_c::hegel_string_t> =
            names.iter().map(|n| view(n.as_bytes())).collect();
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_timezone_spec_set_names(ctx, self.raw, views.as_ptr(), views.len())
        }))
    }

    /// Whether the default set includes link names.
    pub(crate) fn set_links(&mut self, links: bool) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_timezone_spec_set_links(ctx, self.raw, links)
        }))
    }

    /// Whether the default set includes legacy names.
    pub(crate) fn set_legacy(&mut self, legacy: bool) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_timezone_spec_set_legacy(ctx, self.raw, legacy)
        }))
    }

    /// Whether `Etc/Unknown` is drawn.
    pub(crate) fn set_unknown(&mut self, unknown: bool) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_timezone_spec_set_unknown(ctx, self.raw, unknown)
        }))
    }

    /// Whether an explicit name the engine's database lacks is accepted
    /// as an opaque zone.
    pub(crate) fn set_opaque(&mut self, opaque: bool) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_timezone_spec_set_opaque(ctx, self.raw, opaque)
        }))
    }

    /// Check the settings together and build the zone ladder, as a draw
    /// from the spec would.
    pub(crate) fn validate(&self) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_timezone_spec_validate(ctx, self.raw)
        }))
    }
}

impl Drop for TimeZoneSpec {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_timezone_spec_new and is freed
        // exactly once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_timezone_spec_free(ctx, self.raw) });
    }
}

/// An owned libhegel zoned-spec handle (`hegel_zoned_spec_t`), freed on
/// drop: the bounds, precision and policies of a zoned datetime draw.
/// Each setter returns `Err` with the engine's diagnostic for a
/// configuration it rejects. The handle is only read once configured, so
/// it may be shared across test cases and threads.
pub(crate) struct ZonedSpec {
    raw: *mut hegel_c::HegelZonedSpec,
}

// SAFETY: the engine only reads the spec during a draw, so sharing the
// configured handle across threads is sound.
unsafe impl Send for ZonedSpec {}
unsafe impl Sync for ZonedSpec {}

impl std::fmt::Debug for ZonedSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZonedSpec").finish_non_exhaustive()
    }
}

impl ZonedSpec {
    /// A spec with every option at the engine's default.
    pub(crate) fn new() -> Self {
        let mut raw: *mut hegel_c::HegelZonedSpec = ptr::null_mut();
        // SAFETY: &mut raw is a valid out-parameter.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_zoned_spec_new(ctx, &mut raw)
        }));
        ZonedSpec { raw }
    }

    /// Bound the draw on the wall clock of the drawn zone.
    pub(crate) fn set_civil_bounds(
        &mut self,
        min: hegel_c::hegel_datetime_t,
        max: hegel_c::hegel_datetime_t,
    ) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_zoned_spec_set_civil_bounds(ctx, self.raw, min, max)
        }))
    }

    /// Bound the draw on the instant.
    pub(crate) fn set_instant_bounds(
        &mut self,
        min: hegel_c::hegel_timestamp_t,
        max: hegel_c::hegel_timestamp_t,
    ) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_zoned_spec_set_instant_bounds(ctx, self.raw, min, max)
        }))
    }

    /// Set the `hegel_precision_t` unit of the time part.
    pub(crate) fn set_precision(&mut self, precision: u32) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_zoned_spec_set_precision(ctx, self.raw, precision)
        }))
    }

    /// Set the `hegel_imaginary_t` policy for skipped wall times.
    pub(crate) fn set_imaginary(&mut self, imaginary: u32) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_zoned_spec_set_imaginary(ctx, self.raw, imaginary)
        }))
    }

    /// Set the `hegel_ambiguous_t` policy for repeated wall times.
    pub(crate) fn set_ambiguous(&mut self, ambiguous: u32) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_zoned_spec_set_ambiguous(ctx, self.raw, ambiguous)
        }))
    }

    /// Check the settings together, as a draw from the spec would.
    pub(crate) fn validate(&self) -> Result<(), String> {
        rc_to_diagnostic(with_context(|ctx| unsafe {
            hegel_c::hegel_zoned_spec_validate(ctx, self.raw)
        }))
    }
}

impl Drop for ZonedSpec {
    fn drop(&mut self) {
        // SAFETY: `raw` came from hegel_zoned_spec_new and is freed exactly
        // once.
        free_on_drop(|ctx| unsafe { hegel_c::hegel_zoned_spec_free(ctx, self.raw) });
    }
}

fn rc_to_unit(rc: hegel_result_t) -> Result<(), hegel_result_t> {
    if rc == hegel_result_t::HEGEL_OK {
        Ok(())
    } else {
        Err(rc)
    }
}

/// Require that a libhegel call the frontend makes with controlled inputs
/// returned `HEGEL_OK`. These calls — the `hegel_settings_set_*` configuration
/// setters, the result/failure getters, and the `hegel_*_free` teardown calls —
/// cannot legitimately fail given the arguments the frontend passes, so an
/// unexpected non-OK code is an internal error. It is raised via
/// [`raise_for_rc`](crate::test_case::raise_for_rc); reached from a `Drop` impl
/// that would abort the process, which is acceptable for an invariant that
/// should never trip.
fn require_ok(rc: hegel_result_t) {
    rc_to_unit(rc).unwrap_or_else(|rc| crate::test_case::raise_for_rc(rc));
}

fn rc_to_value<T>(rc: hegel_result_t, value: T) -> Result<T, hegel_result_t> {
    if rc == hegel_result_t::HEGEL_OK {
        Ok(value)
    } else {
        Err(rc)
    }
}

fn string_value(p: hegel_c::hegel_string_t) -> String {
    if p.len == 0 {
        String::new()
    } else {
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(p.data.cast::<u8>(), p.len) })
            .into_owned()
    }
}

fn map_nondeterminism_strictness(s: NondeterminismStrictness) -> u32 {
    use hegel_c::hegel_nondeterminism_strictness_t as c;
    match s {
        NondeterminismStrictness::Quiet => c::HEGEL_NONDETERMINISM_QUIET as u32,
        NondeterminismStrictness::Warn => c::HEGEL_NONDETERMINISM_WARN as u32,
        NondeterminismStrictness::Error => c::HEGEL_NONDETERMINISM_ERROR as u32,
    }
}

fn map_verbosity(v: Verbosity) -> u32 {
    match v {
        Verbosity::Quiet => hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_QUIET as u32,
        Verbosity::Normal => hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_NORMAL as u32,
        Verbosity::Verbose => hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_VERBOSE as u32,
        Verbosity::Debug => hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_DEBUG as u32,
    }
}

fn map_backend(backend: Backend) -> u32 {
    match backend {
        Backend::Default => hegel_c::hegel_backend_t::HEGEL_BACKEND_DEFAULT as u32,
        Backend::Urandom => hegel_c::hegel_backend_t::HEGEL_BACKEND_URANDOM as u32,
    }
}

fn phases_bitmask(phases: &[Phase]) -> u32 {
    let mut mask = 0;
    for phase in phases {
        mask |= match phase {
            Phase::Explicit => hegel_c::hegel_phase_t::HEGEL_PHASE_EXPLICIT as u32,
            Phase::Reuse => hegel_c::hegel_phase_t::HEGEL_PHASE_REUSE as u32,
            Phase::Generate => hegel_c::hegel_phase_t::HEGEL_PHASE_GENERATE as u32,
            Phase::Target => hegel_c::hegel_phase_t::HEGEL_PHASE_TARGET as u32,
            Phase::Shrink => hegel_c::hegel_phase_t::HEGEL_PHASE_SHRINK as u32,
        };
    }
    mask
}

fn health_check_bitmask(checks: &[HealthCheck]) -> u32 {
    let mut mask = 0;
    for check in checks {
        mask |= match check {
            HealthCheck::FilterTooMuch => {
                hegel_c::hegel_health_check_t::HEGEL_HC_FILTER_TOO_MUCH as u32
            }
            HealthCheck::TooSlow => hegel_c::hegel_health_check_t::HEGEL_HC_TOO_SLOW as u32,
            HealthCheck::TestCasesTooLarge => {
                hegel_c::hegel_health_check_t::HEGEL_HC_TEST_CASES_TOO_LARGE as u32
            }
            HealthCheck::LargeInitialTestCase => {
                hegel_c::hegel_health_check_t::HEGEL_HC_LARGE_INITIAL_TEST_CASE as u32
            }
        };
    }
    mask
}

fn verbosity_from_c(v: hegel_c::hegel_verbosity_t) -> Verbosity {
    match v {
        hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_QUIET => Verbosity::Quiet,
        hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_NORMAL => Verbosity::Normal,
        hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_VERBOSE => Verbosity::Verbose,
        hegel_c::hegel_verbosity_t::HEGEL_VERBOSITY_DEBUG => Verbosity::Debug,
    }
}

fn backend_from_c(backend: hegel_c::hegel_backend_t) -> Backend {
    match backend {
        hegel_c::hegel_backend_t::HEGEL_BACKEND_DEFAULT => Backend::Default,
        hegel_c::hegel_backend_t::HEGEL_BACKEND_URANDOM => Backend::Urandom,
    }
}

fn nondeterminism_strictness_from_c(
    s: hegel_c::hegel_nondeterminism_strictness_t,
) -> NondeterminismStrictness {
    use hegel_c::hegel_nondeterminism_strictness_t as c;
    match s {
        c::HEGEL_NONDETERMINISM_QUIET => NondeterminismStrictness::Quiet,
        c::HEGEL_NONDETERMINISM_WARN => NondeterminismStrictness::Warn,
        c::HEGEL_NONDETERMINISM_ERROR => NondeterminismStrictness::Error,
    }
}

fn phases_from_bitmask(mask: u32) -> Vec<Phase> {
    [
        (
            hegel_c::hegel_phase_t::HEGEL_PHASE_EXPLICIT,
            Phase::Explicit,
        ),
        (hegel_c::hegel_phase_t::HEGEL_PHASE_REUSE, Phase::Reuse),
        (
            hegel_c::hegel_phase_t::HEGEL_PHASE_GENERATE,
            Phase::Generate,
        ),
        (hegel_c::hegel_phase_t::HEGEL_PHASE_TARGET, Phase::Target),
        (hegel_c::hegel_phase_t::HEGEL_PHASE_SHRINK, Phase::Shrink),
    ]
    .into_iter()
    .filter(|(bit, _)| mask & (*bit as u32) != 0)
    .map(|(_, phase)| phase)
    .collect()
}

/// Classify a run error from `hegel_run_result_error_kind`'s outputs. A
/// health-check error whose bit this crate does not know (it pins libhegel
/// exactly, so this would be a bug) is reported as a plain run error
/// rather than panicking.
fn run_error_kind(kind: hegel_c::hegel_run_error_kind_t, health_check: u32) -> RunErrorKind {
    use hegel_c::hegel_run_error_kind_t as k;
    match kind {
        k::HEGEL_RUN_ERROR_HEALTH_CHECK => health_checks_from_bitmask(health_check)
            .first()
            .map_or(RunErrorKind::Other, |check| {
                RunErrorKind::HealthCheck(*check)
            }),
        k::HEGEL_RUN_ERROR_FLAKY | k::HEGEL_RUN_ERROR_NONDETERMINISTIC => RunErrorKind::Flaky,
        k::HEGEL_RUN_ERROR_UNSATISFIABLE => RunErrorKind::Unsatisfiable,
        _ => RunErrorKind::Other,
    }
}

fn health_checks_from_bitmask(mask: u32) -> Vec<HealthCheck> {
    [
        (
            hegel_c::hegel_health_check_t::HEGEL_HC_FILTER_TOO_MUCH,
            HealthCheck::FilterTooMuch,
        ),
        (
            hegel_c::hegel_health_check_t::HEGEL_HC_TOO_SLOW,
            HealthCheck::TooSlow,
        ),
        (
            hegel_c::hegel_health_check_t::HEGEL_HC_TEST_CASES_TOO_LARGE,
            HealthCheck::TestCasesTooLarge,
        ),
        (
            hegel_c::hegel_health_check_t::HEGEL_HC_LARGE_INITIAL_TEST_CASE,
            HealthCheck::LargeInitialTestCase,
        ),
    ]
    .into_iter()
    .filter(|(bit, _)| mask & (*bit as u32) != 0)
    .map(|(_, check)| check)
    .collect()
}

#[cfg(test)]
#[path = "../tests/embedded/ffi_tests.rs"]
mod tests;

fn optional_string(p: *const hegel_c::hegel_string_t) -> Option<String> {
    unsafe { p.as_ref() }.map(|s| string_value(*s))
}
