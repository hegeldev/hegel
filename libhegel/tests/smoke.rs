mod common;
mod string_helpers;

use string_helpers::test_string;

use hegel_c::hegel_string_t;
use std::ffi::{CStr, CString, c_char, c_int};
use std::path::PathBuf;
use std::ptr;

use libloading::{Library, Symbol};

/// HEGEL_OK from hegel.h.
const HEGEL_OK: c_int = 0;
/// HEGEL_E_STOP_TEST from hegel.h.
const HEGEL_E_STOP_TEST: c_int = -1;
/// HEGEL_E_ASSUME from hegel.h.
const HEGEL_E_ASSUME: c_int = -2;
/// HEGEL_E_INVALID_HANDLE from hegel.h.
const HEGEL_E_INVALID_HANDLE: c_int = -4;
/// HEGEL_E_INVALID_ARG from hegel.h.
const HEGEL_E_INVALID_ARG: c_int = -5;
/// HEGEL_E_NOT_COMPLETE from hegel.h.
const HEGEL_E_NOT_COMPLETE: c_int = -7;
/// HEGEL_STATE_MACHINE_DONE from hegel.h.
const HEGEL_STATE_MACHINE_DONE: i64 = i64::MIN;

fn lib_path() -> PathBuf {
    let filename = if cfg!(target_os = "macos") {
        "libhegel_c.dylib"
    } else if cfg!(target_os = "windows") {
        "hegel_c.dll"
    } else {
        "libhegel_c.so"
    };
    if let Ok(dir) = std::env::var("HEGEL_C_LIB_DIR") {
        let candidate = PathBuf::from(dir).join(filename);
        assert!(
            candidate.exists(),
            "HEGEL_C_LIB_DIR is set but {} does not exist",
            candidate.display()
        );
        return candidate;
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(profile_dir) = exe.parent().and_then(|deps| deps.parent()) {
            let candidate = profile_dir.join(filename);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    let target_dir = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .join("target")
        });
    for profile in ["debug", "release"] {
        let candidate = target_dir.join(profile).join(filename);
        if candidate.exists() {
            return candidate;
        }
    }
    panic!(
        "could not find {} near {} or under {}; run `cargo build -p hegeltest-c` first",
        filename,
        std::env::current_exe()
            .ok()
            .as_deref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<unknown exe>".to_string()),
        target_dir.display()
    );
}

unsafe fn load() -> Library {
    unsafe { Library::new(lib_path()).expect("dlopen libhegel") }
}

#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(dead_code)]
enum CStatus {
    Valid = 0,
    Invalid = 1,
    Overrun = 2,
    Interesting = 3,
}

/// `hegel_run_status_t` from hegel.h.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(dead_code)]
enum CRunStatus {
    Passed = 0,
    Failed = 1,
    Error = 2,
}

/// `hegel_run_error_kind_t` from hegel.h.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(dead_code)]
enum CRunErrorKind {
    None = 0,
    HealthCheck = 1,
    Flaky = 2,
    NonDeterministic = 3,
    Unsatisfiable = 4,
    Usage = 5,
    Internal = 6,
}

/// `hegel_backend_t` from hegel.h.
#[repr(C)]
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
#[allow(dead_code)]
enum CBackend {
    Default = 1,
    Urandom = 2,
}

type FnContextNew = unsafe extern "C" fn() -> *mut u8;
type FnContextFree = unsafe extern "C" fn(*mut u8) -> c_int;
type FnContextLastError = unsafe extern "C" fn(*const u8) -> hegel_string_t;
type FnSettingsNew = unsafe extern "C" fn(*mut u8, *mut *mut u8) -> c_int;
type FnSettingsFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnSettingsTestCases = unsafe extern "C" fn(*mut u8, *mut u8, u64) -> c_int;
type FnSettingsDatabase = unsafe extern "C" fn(*mut u8, *mut u8, *const hegel_string_t) -> c_int;
type FnSettingsDatabaseKey = unsafe extern "C" fn(*mut u8, *mut u8, *const hegel_string_t) -> c_int;
type FnSettingsSeed = unsafe extern "C" fn(*mut u8, *mut u8, u64, bool) -> c_int;
type FnSettingsDerandomize = unsafe extern "C" fn(*mut u8, *mut u8, bool) -> c_int;
type FnSettingsBackend = unsafe extern "C" fn(*mut u8, *mut u8, CBackend) -> c_int;
type FnRunStart =
    unsafe extern "C" fn(*mut u8, *const u8, *const u8, *mut u8, *mut *mut u8) -> c_int;
type FnNextTestCase = unsafe extern "C" fn(*mut u8, *mut u8, *mut *mut u8) -> c_int;
type FnRunResult = unsafe extern "C" fn(*mut u8, *mut u8, *mut *mut u8) -> c_int;
type FnRunResultFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnFailureFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnRunFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnGenerateInteger = unsafe extern "C" fn(*mut u8, *mut u8, i64, i64, *mut i64) -> c_int;
type FnMarkComplete = unsafe extern "C" fn(
    *mut u8,
    *mut u8,
    CStatus,
    *const hegel_string_t,
    *const hegel_string_t,
    *const hegel_string_t,
) -> c_int;
type FnNewPool = unsafe extern "C" fn(*mut u8, *mut u8, *mut *mut u8) -> c_int;
type FnPoolAdd = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, *mut i64) -> c_int;
type FnPoolGenerate = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, bool, *mut i64) -> c_int;
type FnPoolRestore = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, i64) -> c_int;
type FnPoolFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnNewStateMachine =
    unsafe extern "C" fn(*mut u8, *mut u8, i64, i64, i64, *mut *mut u8) -> c_int;
type FnStateMachineAddRule = unsafe extern "C" fn(
    *mut u8,
    *mut u8,
    *mut u8,
    hegel_string_t,
    f64,
    *const i64,
    usize,
) -> c_int;
type FnStateMachineAddInvariant =
    unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, hegel_string_t, bool) -> c_int;
type FnStateMachineStart = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, *mut i64) -> c_int;
type FnStateMachineNextGroup =
    unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, *mut i64, *mut i64) -> c_int;
type FnStateMachineNextRule =
    unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, i64, *mut i64) -> c_int;
type FnStateMachineRuleRejected = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, i64) -> c_int;
type FnStateMachineFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnPauseFaults = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnPrimitiveBoolean =
    unsafe extern "C" fn(*mut u8, *mut u8, f64, bool, bool, *mut bool) -> c_int;
type FnStringGeneratorText = unsafe extern "C" fn(
    *mut u8,
    u64,
    u64,
    *const hegel_string_t,
    u32,
    u32,
    *const hegel_string_t,
    usize,
    *const hegel_string_t,
    usize,
    hegel_string_t,
    hegel_string_t,
    *mut *mut u8,
) -> c_int;
type FnTarget = unsafe extern "C" fn(*mut u8, *mut u8, f64, hegel_string_t) -> c_int;
type FnNewCollection = unsafe extern "C" fn(*mut u8, *mut u8, u64, u64, *mut *mut u8) -> c_int;
type FnCollectionMore = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, *mut bool) -> c_int;
type FnCollectionFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnNewRepeat = unsafe extern "C" fn(*mut u8, *mut u8, *mut *mut u8) -> c_int;
type FnRepeatMore = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, *mut bool) -> c_int;
type FnRepeatFailed = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8) -> c_int;
type FnRepeatFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
type FnRunResultStatus = unsafe extern "C" fn(*mut u8, *const u8, *mut CRunStatus) -> c_int;
type FnRunResultError =
    unsafe extern "C" fn(*mut u8, *const u8, *mut *const hegel_string_t) -> c_int;
type FnRunResultErrorKind =
    unsafe extern "C" fn(*mut u8, *const u8, *mut CRunErrorKind, *mut u32) -> c_int;
type FnRunResultFailureCount = unsafe extern "C" fn(*mut u8, *const u8, *mut usize) -> c_int;
type FnRunResultFailure = unsafe extern "C" fn(*mut u8, *const u8, usize, *mut *mut u8) -> c_int;
type FnFailureOrigin = unsafe extern "C" fn(*mut u8, *const u8, *mut hegel_string_t) -> c_int;
type FnFailureReproduceBlob =
    unsafe extern "C" fn(*mut u8, *const u8, *mut *const hegel_string_t) -> c_int;
type FnTestCaseFromBlob = unsafe extern "C" fn(
    *mut u8,
    *const u8,
    hegel_string_t,
    *const u8,
    *mut u8,
    *mut *mut u8,
) -> c_int;
type FnTestCaseFree = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;

struct Api<'a> {
    context_new: Symbol<'a, FnContextNew>,
    context_free: Symbol<'a, FnContextFree>,
    context_last_error: Symbol<'a, FnContextLastError>,
    settings_new: Symbol<'a, FnSettingsNew>,
    settings_free: Symbol<'a, FnSettingsFree>,
    settings_test_cases: Symbol<'a, FnSettingsTestCases>,
    settings_database: Symbol<'a, FnSettingsDatabase>,
    settings_database_key: Symbol<'a, FnSettingsDatabaseKey>,
    settings_seed: Symbol<'a, FnSettingsSeed>,
    settings_derandomize: Symbol<'a, FnSettingsDerandomize>,
    settings_backend: Symbol<'a, FnSettingsBackend>,
    run_start: Symbol<'a, FnRunStart>,
    next_test_case: Symbol<'a, FnNextTestCase>,
    run_result: Symbol<'a, FnRunResult>,
    run_free: Symbol<'a, FnRunFree>,
    generate_integer: Symbol<'a, FnGenerateInteger>,
    mark_complete: Symbol<'a, FnMarkComplete>,
    new_pool: Symbol<'a, FnNewPool>,
    pool_add: Symbol<'a, FnPoolAdd>,
    pool_generate: Symbol<'a, FnPoolGenerate>,
    pool_restore: Symbol<'a, FnPoolRestore>,
    pool_free: Symbol<'a, FnPoolFree>,
    new_state_machine: Symbol<'a, FnNewStateMachine>,
    state_machine_add_rule: Symbol<'a, FnStateMachineAddRule>,
    state_machine_add_invariant: Symbol<'a, FnStateMachineAddInvariant>,
    state_machine_start: Symbol<'a, FnStateMachineStart>,
    state_machine_next_group: Symbol<'a, FnStateMachineNextGroup>,
    state_machine_next_rule: Symbol<'a, FnStateMachineNextRule>,
    state_machine_rule_rejected: Symbol<'a, FnStateMachineRuleRejected>,
    state_machine_free: Symbol<'a, FnStateMachineFree>,
    pause_faults: Symbol<'a, FnPauseFaults>,
    unpause_faults: Symbol<'a, FnPauseFaults>,
    primitive_boolean: Symbol<'a, FnPrimitiveBoolean>,
    string_generator_text: Symbol<'a, FnStringGeneratorText>,
    target: Symbol<'a, FnTarget>,
    new_collection: Symbol<'a, FnNewCollection>,
    collection_more: Symbol<'a, FnCollectionMore>,
    collection_free: Symbol<'a, FnCollectionFree>,
    new_repeat: Symbol<'a, FnNewRepeat>,
    repeat_more: Symbol<'a, FnRepeatMore>,
    repeat_failed: Symbol<'a, FnRepeatFailed>,
    repeat_free: Symbol<'a, FnRepeatFree>,
    run_result_status: Symbol<'a, FnRunResultStatus>,
    run_result_error: Symbol<'a, FnRunResultError>,
    run_result_error_kind: Symbol<'a, FnRunResultErrorKind>,
    run_result_failure_count: Symbol<'a, FnRunResultFailureCount>,
    run_result_failure: Symbol<'a, FnRunResultFailure>,
    run_result_free: Symbol<'a, FnRunResultFree>,
    failure_origin: Symbol<'a, FnFailureOrigin>,
    failure_reproduce_blob: Symbol<'a, FnFailureReproduceBlob>,
    failure_free: Symbol<'a, FnFailureFree>,
    test_case_from_blob: Symbol<'a, FnTestCaseFromBlob>,
    test_case_free: Symbol<'a, FnTestCaseFree>,
}

unsafe fn bind(lib: &Library) -> Api<'_> {
    unsafe {
        Api {
            context_new: lib.get(b"hegel_context_new\0").unwrap(),
            context_free: lib.get(b"hegel_context_free\0").unwrap(),
            context_last_error: lib.get(b"hegel_context_last_error\0").unwrap(),
            settings_new: lib.get(b"hegel_settings_new\0").unwrap(),
            settings_free: lib.get(b"hegel_settings_free\0").unwrap(),
            settings_test_cases: lib.get(b"hegel_settings_set_test_cases\0").unwrap(),
            settings_database: lib.get(b"hegel_settings_set_database\0").unwrap(),
            settings_database_key: lib.get(b"hegel_settings_set_database_key\0").unwrap(),
            settings_seed: lib.get(b"hegel_settings_set_seed\0").unwrap(),
            settings_derandomize: lib.get(b"hegel_settings_set_derandomize\0").unwrap(),
            settings_backend: lib.get(b"hegel_settings_set_backend\0").unwrap(),
            run_start: lib.get(b"hegel_run_start\0").unwrap(),
            next_test_case: lib.get(b"hegel_next_test_case\0").unwrap(),
            run_result: lib.get(b"hegel_run_result\0").unwrap(),
            run_free: lib.get(b"hegel_run_free\0").unwrap(),
            generate_integer: lib.get(b"hegel_generate_integer\0").unwrap(),
            mark_complete: lib.get(b"hegel_mark_complete\0").unwrap(),
            new_pool: lib.get(b"hegel_new_pool\0").unwrap(),
            pool_add: lib.get(b"hegel_pool_add\0").unwrap(),
            pool_generate: lib.get(b"hegel_pool_generate\0").unwrap(),
            pool_restore: lib.get(b"hegel_pool_restore\0").unwrap(),
            pool_free: lib.get(b"hegel_pool_free\0").unwrap(),
            new_state_machine: lib.get(b"hegel_new_state_machine\0").unwrap(),
            state_machine_add_rule: lib.get(b"hegel_state_machine_add_rule\0").unwrap(),
            state_machine_add_invariant: lib.get(b"hegel_state_machine_add_invariant\0").unwrap(),
            state_machine_start: lib.get(b"hegel_state_machine_start\0").unwrap(),
            state_machine_next_group: lib.get(b"hegel_state_machine_next_group\0").unwrap(),
            state_machine_next_rule: lib.get(b"hegel_state_machine_next_rule\0").unwrap(),
            state_machine_rule_rejected: lib.get(b"hegel_state_machine_rule_rejected\0").unwrap(),
            state_machine_free: lib.get(b"hegel_state_machine_free\0").unwrap(),
            pause_faults: lib.get(b"hegel_pause_faults\0").unwrap(),
            unpause_faults: lib.get(b"hegel_unpause_faults\0").unwrap(),
            primitive_boolean: lib.get(b"hegel_generate_boolean\0").unwrap(),
            string_generator_text: lib.get(b"hegel_string_generator_text\0").unwrap(),
            target: lib.get(b"hegel_target\0").unwrap(),
            new_collection: lib.get(b"hegel_new_collection\0").unwrap(),
            collection_more: lib.get(b"hegel_collection_more\0").unwrap(),
            collection_free: lib.get(b"hegel_collection_free\0").unwrap(),
            new_repeat: lib.get(b"hegel_new_repeat\0").unwrap(),
            repeat_more: lib.get(b"hegel_repeat_more\0").unwrap(),
            repeat_failed: lib.get(b"hegel_repeat_failed\0").unwrap(),
            repeat_free: lib.get(b"hegel_repeat_free\0").unwrap(),
            run_result_status: lib.get(b"hegel_run_result_status\0").unwrap(),
            run_result_error: lib.get(b"hegel_run_result_error\0").unwrap(),
            run_result_error_kind: lib.get(b"hegel_run_result_error_kind\0").unwrap(),
            run_result_failure_count: lib.get(b"hegel_run_result_failure_count\0").unwrap(),
            run_result_failure: lib.get(b"hegel_run_result_failure\0").unwrap(),
            run_result_free: lib.get(b"hegel_run_result_free\0").unwrap(),
            failure_origin: lib.get(b"hegel_failure_origin\0").unwrap(),
            failure_reproduce_blob: lib.get(b"hegel_failure_reproduction_blob\0").unwrap(),
            failure_free: lib.get(b"hegel_failure_free\0").unwrap(),
            test_case_from_blob: lib.get(b"hegel_test_case_from_blob\0").unwrap(),
            test_case_free: lib.get(b"hegel_test_case_free\0").unwrap(),
        }
    }
}

impl Api<'_> {
    /// Panic with the context's diagnostic if `rc` is not `HEGEL_OK`.
    unsafe fn expect_ok(&self, ctx: *const u8, rc: c_int, what: &str) {
        if rc != HEGEL_OK {
            let p = unsafe { self.context_last_error(ctx) };
            let msg = if p.data.is_null() {
                String::new()
            } else {
                unsafe { read_string(p) }.to_string_lossy().into_owned()
            };
            panic!("{what} failed: rc={rc} {msg}");
        }
    }
    unsafe fn settings_new(&self, ctx: *mut u8) -> *mut u8 {
        let mut s: *mut u8 = ptr::null_mut();
        let rc = unsafe { (self.settings_new)(ctx, &mut s) };
        unsafe { self.expect_ok(ctx, rc, "hegel_settings_new") };
        s
    }
    unsafe fn settings_free(&self, ctx: *mut u8, s: *mut u8) {
        let rc = unsafe { (self.settings_free)(ctx, s) };
        unsafe { self.expect_ok(ctx, rc, "hegel_settings_free") };
    }
    unsafe fn settings_test_cases(&self, ctx: *mut u8, s: *mut u8, n: u64) {
        let rc = unsafe { (self.settings_test_cases)(ctx, s, n) };
        unsafe { self.expect_ok(ctx, rc, "hegel_settings_set_test_cases") };
    }
    unsafe fn settings_seed(&self, ctx: *mut u8, s: *mut u8, seed: u64, has_seed: bool) {
        let rc = unsafe { (self.settings_seed)(ctx, s, seed, has_seed) };
        unsafe { self.expect_ok(ctx, rc, "hegel_settings_set_seed") };
    }
    unsafe fn settings_derandomize(&self, ctx: *mut u8, s: *mut u8, derandomize: bool) {
        let rc = unsafe { (self.settings_derandomize)(ctx, s, derandomize) };
        unsafe { self.expect_ok(ctx, rc, "hegel_settings_set_derandomize") };
    }
    unsafe fn settings_backend(&self, ctx: *mut u8, s: *mut u8, backend: CBackend) {
        let rc = unsafe { (self.settings_backend)(ctx, s, backend) };
        unsafe { self.expect_ok(ctx, rc, "hegel_settings_set_backend") };
    }
    unsafe fn run_start(&self, ctx: *mut u8, s: *const u8) -> *mut u8 {
        let mut run: *mut u8 = ptr::null_mut();
        let rc = unsafe { (self.run_start)(ctx, s, ptr::null(), ptr::null_mut(), &mut run) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_start") };
        run
    }
    /// Null at clean completion (`HEGEL_OK` with no case); any error code is a
    /// misuse and panics. The deliberate-misuse test calls the raw symbol.
    unsafe fn next_test_case(&self, ctx: *mut u8, run: *mut u8) -> *mut u8 {
        let mut tc: *mut u8 = ptr::null_mut();
        let rc = unsafe { (self.next_test_case)(ctx, run, &mut tc) };
        unsafe { self.expect_ok(ctx, rc, "hegel_next_test_case") };
        tc
    }
    unsafe fn run_result(&self, ctx: *mut u8, run: *mut u8) -> *mut u8 {
        let mut r: *mut u8 = ptr::null_mut();
        let rc = unsafe { (self.run_result)(ctx, run, &mut r) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_result") };
        r
    }
    unsafe fn run_result_free(&self, ctx: *mut u8, r: *mut u8) {
        let rc = unsafe { (self.run_result_free)(ctx, r) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_result_free") };
    }
    unsafe fn failure_free(&self, ctx: *mut u8, f: *mut u8) {
        let rc = unsafe { (self.failure_free)(ctx, f) };
        unsafe { self.expect_ok(ctx, rc, "hegel_failure_free") };
    }
    unsafe fn run_free(&self, ctx: *mut u8, run: *mut u8) {
        let rc = unsafe { (self.run_free)(ctx, run) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_free") };
    }
    unsafe fn mark_complete(
        &self,
        ctx: *mut u8,
        tc: *mut u8,
        status: CStatus,
        origin: *const c_char,
    ) {
        let origin = unsafe { c_string_from_ptr(origin) };
        let origin = test_optional(&origin);
        let failed = hegel_string_t {
            data: c"failed".as_ptr(),
            len: 6,
        };
        let failed: *const hegel_string_t = if origin.is_null() {
            ptr::null()
        } else {
            &failed
        };
        let rc = unsafe { (self.mark_complete)(ctx, tc, status, origin, failed, failed) };
        unsafe { self.expect_ok(ctx, rc, "hegel_mark_complete") };
    }
    unsafe fn test_case_free(&self, ctx: *mut u8, tc: *mut u8) {
        let rc = unsafe { (self.test_case_free)(ctx, tc) };
        unsafe { self.expect_ok(ctx, rc, "hegel_test_case_free") };
    }
    /// Complete a case and then release the caller's handle, which every handle
    /// (run-owned included) now requires. Used wherever a case is concluded and
    /// not touched again.
    unsafe fn complete_and_free(
        &self,
        ctx: *mut u8,
        tc: *mut u8,
        status: CStatus,
        origin: *const c_char,
    ) {
        unsafe { self.mark_complete(ctx, tc, status, origin) };
        unsafe { self.test_case_free(ctx, tc) };
    }
    /// The error-reporting reader: returns the message pointer directly (NULL
    /// for a NULL context), so it forwards the raw symbol unchanged.
    unsafe fn context_last_error(&self, ctx: *const u8) -> hegel_string_t {
        unsafe { (self.context_last_error)(ctx) }
    }
    unsafe fn run_result_status(&self, ctx: *mut u8, r: *const u8) -> CRunStatus {
        let mut st = CRunStatus::Passed;
        let rc = unsafe { (self.run_result_status)(ctx, r, &mut st) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_result_status") };
        st
    }
    unsafe fn run_result_error(&self, ctx: *mut u8, r: *const u8) -> *const hegel_string_t {
        let mut p = ptr::null();
        let rc = unsafe { (self.run_result_error)(ctx, r, &mut p) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_result_error") };
        p
    }
    unsafe fn run_result_error_kind(&self, ctx: *mut u8, r: *const u8) -> (CRunErrorKind, u32) {
        let mut kind = CRunErrorKind::None;
        let mut health_check = 0u32;
        let rc = unsafe { (self.run_result_error_kind)(ctx, r, &mut kind, &mut health_check) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_result_error_kind") };
        (kind, health_check)
    }
    unsafe fn run_result_failure_count(&self, ctx: *mut u8, r: *const u8) -> usize {
        let mut n = 0usize;
        let rc = unsafe { (self.run_result_failure_count)(ctx, r, &mut n) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_result_failure_count") };
        n
    }
    unsafe fn run_result_failure(&self, ctx: *mut u8, r: *const u8, index: usize) -> *mut u8 {
        let mut f: *mut u8 = ptr::null_mut();
        let rc = unsafe { (self.run_result_failure)(ctx, r, index, &mut f) };
        unsafe { self.expect_ok(ctx, rc, "hegel_run_result_failure") };
        f
    }
    unsafe fn failure_origin(&self, ctx: *mut u8, f: *const u8) -> hegel_string_t {
        let mut p = hegel_string_t::default();
        let rc = unsafe { (self.failure_origin)(ctx, f, &mut p) };
        unsafe { self.expect_ok(ctx, rc, "hegel_failure_origin") };
        p
    }
    unsafe fn failure_reproduce_blob(&self, ctx: *mut u8, f: *const u8) -> *const hegel_string_t {
        let mut p = ptr::null();
        let rc = unsafe { (self.failure_reproduce_blob)(ctx, f, &mut p) };
        unsafe { self.expect_ok(ctx, rc, "hegel_failure_reproduction_blob") };
        p
    }
    /// Null on failure (bad / undecodable blob); the diagnostic is on the
    /// context. The bad-input test relies on the null, so this does not check.
    unsafe fn test_case_from_blob(
        &self,
        ctx: *mut u8,
        s: *const u8,
        blob: *const c_char,
    ) -> *mut u8 {
        let mut tc: *mut u8 = ptr::null_mut();
        unsafe {
            (self.test_case_from_blob)(
                ctx,
                s,
                c_string_from_ptr(blob),
                ptr::null(),
                ptr::null_mut(),
                &mut tc,
            )
        };
        tc
    }
}

#[test]
fn observations_share_the_timestamp_of_the_loaded_library() {
    let lib = unsafe { load() };
    let loaded_by = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let a = unsafe { bind(&lib) };
    type SetCallback = unsafe extern "C" fn(
        *mut u8,
        *mut u8,
        hegel_c::hegel_output_callback_t,
        *mut std::ffi::c_void,
    ) -> c_int;
    let observe: Symbol<SetCallback> =
        unsafe { lib.get(b"hegel_run_set_observability_callback\0") }.unwrap();
    let mut timestamps = Vec::new();
    unsafe {
        let ctx = (a.context_new)();
        let settings = a.settings_new(ctx);
        for _ in 0..2 {
            let run = a.run_start(ctx, settings);
            let printed = common::Printed::default();
            let (callback, data) = printed.sink();
            assert_eq!(observe(ctx, run, callback, data), HEGEL_OK);
            let tc = a.next_test_case(ctx, run);
            a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
            a.run_free(ctx, run);
            let row: serde_json::Value = serde_json::from_str(&printed.take()).unwrap();
            timestamps.push(row["metadata"]["imported_at"].as_f64().unwrap());
        }
        a.settings_free(ctx, settings);
        (a.context_free)(ctx);
    }
    assert_eq!(timestamps[0], timestamps[1]);
    assert!(timestamps[0] > 0.0 && timestamps[0] <= loaded_by);
}

#[test]
fn libhegel_runs_passing_property() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        assert!(!s.is_null());
        a.settings_test_cases(ctx, s, 25);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 1, true);

        let run = a.run_start(ctx, s);
        assert!(!run.is_null());

        let mut cases = 0usize;
        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                let err = read_string(a.context_last_error(ctx)).to_string_lossy();
                assert_eq!(err, "", "next_test_case returned NULL with error: {}", err);
                break;
            }
            cases += 1;

            let mut n: i64 = 0;
            let rc = (a.generate_integer)(ctx, tc, 0, 100, &mut n);
            assert_eq!(rc, HEGEL_OK, "generate failed: rc={}", rc);
            assert!((0..=100).contains(&n), "got out-of-range value {}", n);

            a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
        }
        assert!(cases >= 1, "expected at least one test case to run");

        let result = a.run_result(ctx, run);
        assert!(!result.is_null(), "run_result null after drained loop");
        assert_eq!(
            a.run_result_status(ctx, result),
            CRunStatus::Passed,
            "expected passing run"
        );
        assert_eq!(a.run_result_failure_count(ctx, result), 0);
        assert!(
            a.run_result_error(ctx, result).is_null(),
            "a normal run carries no run-level error"
        );
        a.run_result_free(ctx, result);

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

/// Pinning the urandom backend via `hegel_settings_set_backend` drives a run to
/// completion through the urandom RNG path (rather than the default PRNG).
/// A trivial always-valid property still passes; this just exercises the
/// new setter end-to-end and confirms it wires through to a working run.
#[test]
fn libhegel_runs_with_urandom_backend() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        assert!(!s.is_null());
        a.settings_test_cases(ctx, s, 10);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_backend(ctx, s, CBackend::Urandom);

        let run = a.run_start(ctx, s);
        assert!(!run.is_null());

        let mut cases = 0usize;
        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                let err = read_string(a.context_last_error(ctx)).to_string_lossy();
                assert_eq!(err, "", "next_test_case returned NULL with error: {}", err);
                break;
            }
            cases += 1;

            let mut n: i64 = 0;
            let rc = (a.generate_integer)(ctx, tc, 0, 100, &mut n);
            assert_eq!(rc, 0, "generate failed: rc={}", rc);
            assert!((0..=100).contains(&n), "got out-of-range value {}", n);

            a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
        }
        assert!(cases >= 1, "expected at least one test case to run");

        let result = a.run_result(ctx, run);
        assert!(!result.is_null());
        assert_eq!(a.run_result_status(ctx, result), CRunStatus::Passed);
        assert_eq!(a.run_result_failure_count(ctx, result), 0);
        a.run_result_free(ctx, result);

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn invalid_arguments_return_error_not_abort() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 1);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 1, true);

        let run = a.run_start(ctx, s);
        assert!(!run.is_null());

        let tc = a.next_test_case(ctx, run);
        assert!(!tc.is_null(), "expected a test case");

        let mut n: i64 = 0;
        let rc = (a.generate_integer)(ctx, tc, 10, -5, &mut n);
        assert_eq!(
            rc, HEGEL_E_INVALID_ARG,
            "min > max should return HEGEL_E_INVALID_ARG, got rc={rc}"
        );
        let err = read_string(a.context_last_error(ctx)).to_string_lossy();
        assert!(
            !err.is_empty(),
            "expected a diagnostic message for the inverted bounds"
        );

        let bad_codec = CString::new("ebcdic").unwrap();
        let mut g: *mut u8 = ptr::null_mut();
        let rc = (a.string_generator_text)(
            ctx,
            0,
            10,
            &test_string(&bad_codec),
            0,
            u32::MAX,
            ptr::null(),
            0,
            ptr::null(),
            0,
            "".into(),
            "".into(),
            &mut g,
        );
        assert_eq!(
            rc, HEGEL_E_INVALID_ARG,
            "unknown codec should return HEGEL_E_INVALID_ARG, got rc={rc}"
        );
        assert!(g.is_null());
        let err = read_string(a.context_last_error(ctx)).to_string_lossy();
        assert!(
            !err.is_empty(),
            "expected a diagnostic message for the unknown codec"
        );

        a.complete_and_free(ctx, tc, CStatus::Invalid, ptr::null());
        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn caller_usage_errors_return_error_not_abort() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 1);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 1, true);

        let run = a.run_start(ctx, s);
        assert!(!run.is_null());
        let tc = a.next_test_case(ctx, run);
        assert!(!tc.is_null(), "expected a test case");

        let label = CString::new("x").unwrap();
        let dup = CString::new("dup").unwrap();

        assert_eq!(
            (a.target)(ctx, tc, f64::NAN, test_string(&label)),
            HEGEL_E_INVALID_ARG
        );
        assert!(!read_string(a.context_last_error(ctx)).to_bytes().is_empty());
        assert_eq!((a.target)(ctx, tc, 1.0, test_string(&dup)), HEGEL_OK);
        assert_eq!(
            (a.target)(ctx, tc, 2.0, test_string(&dup)),
            HEGEL_E_INVALID_ARG
        );

        let mut more = false;
        assert_eq!(
            (a.collection_more)(ctx, tc, ptr::null_mut(), &mut more),
            HEGEL_E_INVALID_HANDLE
        );
        let mut var_id = 0i64;
        assert_eq!(
            (a.pool_add)(ctx, tc, ptr::null_mut(), &mut var_id),
            HEGEL_E_INVALID_HANDLE
        );
        let mut rule_idx = 0i64;
        assert_eq!(
            (a.state_machine_next_rule)(ctx, tc, ptr::null_mut(), 0, &mut rule_idx),
            HEGEL_E_INVALID_HANDLE
        );
        let mut group: i64 = 0;
        assert_eq!(
            (a.state_machine_next_group)(ctx, tc, ptr::null_mut(), &mut group, &mut 0i64),
            HEGEL_E_INVALID_HANDLE
        );
        assert_eq!(
            (a.state_machine_rule_rejected)(ctx, tc, ptr::null_mut(), 0),
            HEGEL_E_INVALID_HANDLE
        );
        assert_eq!((a.collection_free)(ctx, ptr::null_mut()), HEGEL_OK);
        assert_eq!((a.pool_free)(ctx, ptr::null_mut()), HEGEL_OK);
        assert_eq!((a.state_machine_free)(ctx, ptr::null_mut()), HEGEL_OK);

        let mut collection: *mut u8 = ptr::null_mut();
        assert_eq!(
            (a.new_collection)(ctx, tc, 5, 3, &mut collection),
            HEGEL_E_INVALID_ARG
        );
        assert!(collection.is_null());
        assert_eq!((a.new_collection)(ctx, tc, 0, 3, &mut collection), HEGEL_OK);
        assert!(!collection.is_null());
        while (a.collection_more)(ctx, tc, collection, &mut more) == HEGEL_OK && more {
            let mut b = false;
            if (a.primitive_boolean)(ctx, tc, 0.5, false, false, &mut b) != HEGEL_OK {
                break;
            }
        }
        assert_eq!((a.collection_free)(ctx, collection), HEGEL_OK);

        assert_eq!(
            (a.repeat_more)(ctx, tc, ptr::null_mut(), &mut more),
            HEGEL_E_INVALID_HANDLE
        );
        assert_eq!((a.repeat_free)(ctx, ptr::null_mut()), HEGEL_OK);
        let mut repeat: *mut u8 = ptr::null_mut();
        assert_eq!((a.new_repeat)(ctx, tc, &mut repeat), HEGEL_OK);
        assert!(!repeat.is_null());
        if (a.repeat_more)(ctx, tc, repeat, &mut more) == HEGEL_OK && more {
            assert_eq!((a.repeat_failed)(ctx, tc, repeat), HEGEL_OK);
        }
        assert_eq!((a.repeat_free)(ctx, repeat), HEGEL_OK);

        a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn libhegel_reports_shrunk_failure() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 200);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 0xc0ffee, true);

        let run = a.run_start(ctx, s);
        let origin = CString::new("n >= 5 failed").unwrap();

        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                let err = read_string(a.context_last_error(ctx)).to_string_lossy();
                assert_eq!(err, "", "got error mid-loop: {}", err);
                break;
            }

            let mut n: i64 = 0;
            let rc = (a.generate_integer)(ctx, tc, 0, 100, &mut n);
            if rc == HEGEL_E_STOP_TEST {
                a.complete_and_free(ctx, tc, CStatus::Overrun, ptr::null());
                continue;
            }
            assert_eq!(rc, HEGEL_OK, "unexpected generate rc={}", rc);

            let status = if n < 5 {
                CStatus::Valid
            } else {
                CStatus::Interesting
            };
            let origin_ptr = if matches!(status, CStatus::Interesting) {
                origin.as_ptr()
            } else {
                ptr::null()
            };
            a.complete_and_free(ctx, tc, status, origin_ptr);
        }

        let result = a.run_result(ctx, run);
        assert!(!result.is_null());
        assert_eq!(
            a.run_result_status(ctx, result),
            CRunStatus::Failed,
            "expected failing run (predicate n < 5 is false for many n in [0,100])"
        );
        let n_failures = a.run_result_failure_count(ctx, result);
        assert!(n_failures >= 1, "expected at least one failure");

        let f = a.run_result_failure(ctx, result, 0);
        assert!(!f.is_null());
        let origin_back = read_string(a.failure_origin(ctx, f)).to_string_lossy();
        assert!(
            origin_back.contains("n >= 5 failed"),
            "expected failure origin to contain 'n >= 5 failed', got: {}",
            origin_back
        );
        a.failure_free(ctx, f);
        a.run_result_free(ctx, result);

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

/// Drive the `n < 5` failing property to completion. Shared by the
/// blob tests below, which read the reproduce blob off the run result.
unsafe fn drive_failing_property(a: &Api, ctx: *mut u8, run: *mut u8) {
    let origin = CString::new("n >= 5 failed").unwrap();
    loop {
        let tc = unsafe { a.next_test_case(ctx, run) };
        if tc.is_null() {
            break;
        }
        let mut n: i64 = 0;
        let rc = unsafe { (a.generate_integer)(ctx, tc, 0, 100, &mut n) };
        if rc == HEGEL_E_STOP_TEST {
            unsafe { a.complete_and_free(ctx, tc, CStatus::Overrun, ptr::null()) };
            continue;
        }
        assert_eq!(rc, HEGEL_OK, "unexpected generate rc={}", rc);
        if n < 5 {
            unsafe { a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null()) };
        } else {
            unsafe { a.complete_and_free(ctx, tc, CStatus::Interesting, origin.as_ptr()) };
        }
    }
}

/// Run the `n < 5` failing property once and return the reproduce blob of
/// its first failure. Shared by the blob-replay tests below.
unsafe fn discover_failure_blob(a: &Api, ctx: *mut u8) -> CString {
    unsafe {
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 200);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 0xc0ffee, true);

        let run = a.run_start(ctx, s);
        drive_failing_property(a, ctx, run);

        let result = a.run_result(ctx, run);
        assert_eq!(
            a.run_result_status(ctx, result),
            CRunStatus::Failed,
            "expected a failing run"
        );
        let f = a.run_result_failure(ctx, result, 0);
        assert!(!f.is_null());
        let blob_ptr = a.failure_reproduce_blob(ctx, f);
        assert!(
            !blob_ptr.is_null(),
            "expected a reproduce blob on the failure"
        );
        let blob = read_string(*blob_ptr).to_owned();
        a.failure_free(ctx, f);
        a.run_result_free(ctx, result);
        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        blob
    }
}

/// Replay `blob` as one standalone test case and return the single drawn
/// integer of the `n < 5` property, marking the case Interesting/Valid as
/// the property dictates and freeing the handle.
unsafe fn replay_blob_once(a: &Api, ctx: *mut u8, s: *const u8, blob: &CStr) -> i64 {
    unsafe {
        let tc = a.test_case_from_blob(ctx, s, blob.as_ptr());
        assert!(
            !tc.is_null(),
            "hegel_test_case_from_blob failed: {}",
            read_string(a.context_last_error(ctx)).to_string_lossy()
        );

        let mut n: i64 = 0;
        let rc = (a.generate_integer)(ctx, tc, 0, 100, &mut n);
        assert_eq!(rc, HEGEL_OK, "unexpected generate rc={}", rc);
        if n < 5 {
            a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
        } else {
            let origin = CString::new("n >= 5 failed").unwrap();
            a.complete_and_free(ctx, tc, CStatus::Interesting, origin.as_ptr());
        }
        n
    }
}

#[test]
fn libhegel_blob_test_case_replays_the_counterexample() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let blob = discover_failure_blob(&a, ctx);

        let s = a.settings_new(ctx);
        let first = replay_blob_once(&a, ctx, s, &blob);
        assert!(
            first >= 5,
            "replayed value {first} should still violate the n < 5 property"
        );
        let second = replay_blob_once(&a, ctx, s, &blob);
        assert_eq!(first, second, "blob replay must be deterministic");
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn libhegel_frees_run_owned_test_cases() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        a.test_case_free(ctx, ptr::null_mut());

        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 1);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        let run = a.run_start(ctx, s);

        let tc = a.next_test_case(ctx, run);
        assert!(!tc.is_null());
        // A run-owned handle is owned by the caller and released with
        // `hegel_test_case_free` like any other; the run keeps its own
        // reference, so freeing the handle here (without completing the case)
        // does not disturb the run, which winds it down on `run_free`.
        a.test_case_free(ctx, tc);
        let err = read_string(a.context_last_error(ctx)).to_string_lossy();
        assert!(
            err.is_empty(),
            "freeing a run-owned handle should succeed: {err}"
        );

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn libhegel_pool_primitives_draw_added_variables() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 25);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 3, true);

        let run = a.run_start(ctx, s);
        assert!(!run.is_null());

        let mut saw_pool_draw = false;
        let mut saw_empty_reject = false;
        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                let err = read_string(a.context_last_error(ctx)).to_string_lossy();
                assert_eq!(err, "", "next_test_case returned NULL with error: {}", err);
                break;
            }

            let mut pool: *mut u8 = ptr::null_mut();
            let rc = (a.new_pool)(ctx, tc, &mut pool);
            assert_eq!(rc, HEGEL_OK, "new_pool failed: rc={}", rc);
            assert!(!pool.is_null());

            let mut added = Vec::new();
            for _ in 0..3 {
                let mut var_id: i64 = -1;
                let rc = (a.pool_add)(ctx, tc, pool, &mut var_id);
                assert_eq!(rc, HEGEL_OK, "pool_add failed: rc={}", rc);
                added.push(var_id);
            }
            let mut distinct = added.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!(distinct.len(), 3, "pool ids must be distinct: {added:?}");
            assert!(added.iter().all(|id| *id >= 0), "pool ids: {added:?}");

            let mut drawn: i64 = -1;
            let rc = (a.pool_generate)(ctx, tc, pool, false, &mut drawn);
            if rc == HEGEL_E_STOP_TEST {
                assert_eq!((a.pool_free)(ctx, pool), HEGEL_OK);
                a.complete_and_free(ctx, tc, CStatus::Overrun, ptr::null());
                continue;
            }
            assert_eq!(rc, HEGEL_OK, "pool_generate failed: rc={}", rc);
            assert!(added.contains(&drawn), "drew unknown variable {}", drawn);
            saw_pool_draw = true;

            let mut consumed = Vec::new();
            for _ in 0..3 {
                let mut v: i64 = -1;
                let rc = (a.pool_generate)(ctx, tc, pool, true, &mut v);
                if rc == HEGEL_E_STOP_TEST {
                    break;
                }
                assert_eq!(rc, HEGEL_OK, "consuming pool_generate failed: rc={}", rc);
                assert!(added.contains(&v), "consumed unknown variable {}", v);
                consumed.push(v);
            }
            if consumed.len() == 3 {
                let mut v: i64 = -1;
                let rc = (a.pool_generate)(ctx, tc, pool, true, &mut v);
                assert_eq!(
                    rc, HEGEL_E_ASSUME,
                    "expected HEGEL_E_ASSUME on empty pool, got rc={}",
                    rc
                );
                let restored = consumed.pop().unwrap();
                let rc = (a.pool_restore)(ctx, tc, pool, restored);
                assert_eq!(rc, HEGEL_OK, "pool_restore failed: rc={}", rc);
                let rc = (a.pool_generate)(ctx, tc, pool, true, &mut v);
                assert_eq!(
                    rc, HEGEL_OK,
                    "redrawing a restored variable failed: rc={}",
                    rc
                );
                assert_eq!(v, restored, "the restored variable is the only one left");
                saw_empty_reject = true;
            }

            assert_eq!((a.pool_free)(ctx, pool), HEGEL_OK);
            a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
        }

        assert!(saw_pool_draw, "expected at least one successful pool draw");
        assert!(
            saw_empty_reject,
            "expected to drain a pool to empty at least once"
        );

        let result = a.run_result(ctx, run);
        assert!(!result.is_null());
        assert_eq!(
            a.run_result_status(ctx, result),
            CRunStatus::Passed,
            "expected passing run"
        );
        a.run_result_free(ctx, result);

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn libhegel_state_machine_selects_registered_rules_with_swarm() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 50);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 3, true);

        let run = a.run_start(ctx, s);
        assert!(!run.is_null());

        let rule_ptrs: Vec<hegel_string_t> = ["push", "pop", "clear"].map(Into::into).to_vec();
        let invariant_ptrs = ["sorted".into()];

        let mut saw_rule_draw = false;
        let mut longest_single_rule_run = 0usize;
        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                let err = read_string(a.context_last_error(ctx)).to_string_lossy();
                assert_eq!(err, "", "next_test_case returned NULL with error: {}", err);
                break;
            }

            let rule_groups: [i64; 1] = [0];

            let mut machine: *mut u8 = ptr::null_mut();
            let mut concurrency: i64 = 0;
            let rc = (a.new_state_machine)(ctx, tc, 1, 1, 50, &mut machine);
            assert_eq!(rc, HEGEL_OK, "new_state_machine failed: rc={}", rc);
            assert!(!machine.is_null());
            let rc = (a.state_machine_start)(ctx, tc, machine, &mut concurrency);
            assert_eq!(
                rc, HEGEL_E_INVALID_ARG,
                "starting without rules: expected HEGEL_E_INVALID_ARG, got rc={}",
                rc
            );
            for rule in &rule_ptrs {
                let rc = (a.state_machine_add_rule)(
                    ctx,
                    tc,
                    machine,
                    *rule,
                    1.0,
                    rule_groups.as_ptr(),
                    1,
                );
                assert_eq!(rc, HEGEL_OK, "state_machine_add_rule failed: rc={}", rc);
            }
            for invariant in &invariant_ptrs {
                let rc = (a.state_machine_add_invariant)(ctx, tc, machine, *invariant, false);
                assert_eq!(
                    rc, HEGEL_OK,
                    "state_machine_add_invariant failed: rc={}",
                    rc
                );
            }
            let rc = (a.state_machine_start)(ctx, tc, machine, &mut concurrency);
            assert_eq!(rc, HEGEL_OK, "state_machine_start failed: rc={}", rc);
            assert_eq!(concurrency, 1);

            let mut overran = false;
            let mut current_run = 0usize;
            let mut previous: Option<i64> = None;
            'case: for _ in 0..60 {
                let mut group: i64 = i64::MAX;
                let mut level: i64 = 0;
                let rc = (a.state_machine_next_group)(ctx, tc, machine, &mut group, &mut level);
                if rc == HEGEL_E_STOP_TEST {
                    overran = true;
                    break;
                }
                assert_eq!(rc, HEGEL_OK, "state_machine_next_group failed: rc={}", rc);
                if group == HEGEL_STATE_MACHINE_DONE {
                    break;
                }
                assert_eq!(group, 0, "a single-group machine is always in group 0");
                assert_eq!(level, 1);
                loop {
                    let mut index: i64 = i64::MAX;
                    let rc = (a.state_machine_next_rule)(ctx, tc, machine, 0, &mut index);
                    if rc == HEGEL_E_STOP_TEST {
                        overran = true;
                        break 'case;
                    }
                    assert_eq!(rc, HEGEL_OK, "state_machine_next_rule failed: rc={}", rc);
                    if index == HEGEL_STATE_MACHINE_DONE {
                        break;
                    }
                    assert!((0..3).contains(&index), "rule index {} out of range", index);
                    saw_rule_draw = true;
                    current_run = if previous == Some(index) {
                        current_run + 1
                    } else {
                        1
                    };
                    previous = Some(index);
                    longest_single_rule_run = longest_single_rule_run.max(current_run);
                }
            }

            assert_eq!((a.pause_faults)(ctx, tc), HEGEL_OK);
            assert_eq!((a.unpause_faults)(ctx, tc), HEGEL_OK);
            assert_eq!((a.state_machine_free)(ctx, machine), HEGEL_OK);
            if overran {
                a.complete_and_free(ctx, tc, CStatus::Overrun, ptr::null());
            } else {
                a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
            }
        }

        assert!(saw_rule_draw, "expected at least one rule selection");
        assert!(
            longest_single_rule_run >= 15,
            "expected a long single-rule run under swarm selection, longest was {}",
            longest_single_rule_run
        );

        let result = a.run_result(ctx, run);
        assert!(!result.is_null());
        assert_eq!(
            a.run_result_status(ctx, result),
            CRunStatus::Passed,
            "expected to pass"
        );
        a.run_result_free(ctx, result);

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn libhegel_generate_boolean_draws_and_forces() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 50);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 11, true);

        let run = a.run_start(ctx, s);
        assert!(!run.is_null());

        let mut saw_true = false;
        let mut saw_false = false;
        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                let err = read_string(a.context_last_error(ctx)).to_string_lossy();
                assert_eq!(err, "", "next_test_case returned NULL with error: {}", err);
                break;
            }

            let mut v = false;
            let rc = (a.primitive_boolean)(ctx, tc, 0.5, true, true, &mut v);
            assert_eq!(rc, HEGEL_OK, "forced-true draw failed: rc={}", rc);
            assert!(v);
            let rc = (a.primitive_boolean)(ctx, tc, 0.5, false, true, &mut v);
            assert_eq!(rc, HEGEL_OK, "forced-false draw failed: rc={}", rc);
            assert!(!v);

            let rc = (a.primitive_boolean)(ctx, tc, 0.0, false, false, &mut v);
            assert_eq!(rc, HEGEL_OK, "p=0 draw failed: rc={}", rc);
            assert!(!v);
            let rc = (a.primitive_boolean)(ctx, tc, 1.0, false, false, &mut v);
            assert_eq!(rc, HEGEL_OK, "p=1 draw failed: rc={}", rc);
            assert!(v);

            let rc = (a.primitive_boolean)(ctx, tc, 0.5, false, false, &mut v);
            if rc == HEGEL_E_STOP_TEST {
                a.complete_and_free(ctx, tc, CStatus::Overrun, ptr::null());
                continue;
            }
            assert_eq!(rc, HEGEL_OK, "unforced draw failed: rc={}", rc);
            if v {
                saw_true = true;
            } else {
                saw_false = true;
            }

            a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
        }

        assert!(saw_true, "expected an unforced draw to come up true");
        assert!(saw_false, "expected an unforced draw to come up false");

        let result = a.run_result(ctx, run);
        assert!(!result.is_null());
        assert_eq!(
            a.run_result_status(ctx, result),
            CRunStatus::Passed,
            "expected a passed run"
        );
        a.run_result_free(ctx, result);

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn libhegel_generate_boolean_rejects_invalid_arguments() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 1);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));

        let run = a.run_start(ctx, s);
        assert!(!run.is_null());

        let mut saw_test_case = false;
        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                break;
            }
            saw_test_case = true;

            let mut v = false;
            let rc = (a.primitive_boolean)(ctx, ptr::null_mut(), 0.5, false, false, &mut v);
            assert_eq!(
                rc, HEGEL_E_INVALID_HANDLE,
                "expected HEGEL_E_INVALID_HANDLE, got rc={}",
                rc
            );

            let invalid: [(f64, bool, bool); 5] = [
                (f64::NAN, false, false),
                (-0.5, false, false),
                (1.5, false, false),
                (0.0, true, true),
                (1.0, false, true),
            ];
            for (p, forced, has_forced) in invalid {
                let rc = (a.primitive_boolean)(ctx, tc, p, forced, has_forced, &mut v);
                assert_eq!(
                    rc, HEGEL_E_INVALID_ARG,
                    "expected HEGEL_E_INVALID_ARG for p={}, forced={}, has_forced={}",
                    p, forced, has_forced
                );
                let err = read_string(a.context_last_error(ctx)).to_string_lossy();
                assert!(!err.is_empty(), "expected a diagnostic message");
            }

            let rc = (a.primitive_boolean)(ctx, tc, 0.5, false, false, ptr::null_mut());
            assert_eq!(
                rc, HEGEL_E_INVALID_ARG,
                "expected HEGEL_E_INVALID_ARG for null out"
            );

            let rc = (a.primitive_boolean)(ctx, tc, 0.5, false, false, &mut v);
            assert_eq!(
                rc, HEGEL_OK,
                "valid draw after rejections failed: rc={}",
                rc
            );

            a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
        }
        assert!(saw_test_case, "expected the run to produce a test case");

        let result = a.run_result(ctx, run);
        assert!(!result.is_null());
        assert_eq!(
            a.run_result_status(ctx, result),
            CRunStatus::Passed,
            "expected a passed run"
        );
        a.run_result_free(ctx, result);

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn next_test_case_without_mark_complete_errors() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 5);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 7, true);

        let run = a.run_start(ctx, s);
        let tc1 = a.next_test_case(ctx, run);
        assert!(!tc1.is_null());
        let mut tc2: *mut u8 = ptr::null_mut();
        let rc = (a.next_test_case)(ctx, run, &mut tc2);
        assert_eq!(rc, HEGEL_E_NOT_COMPLETE, "expected NOT_COMPLETE");
        assert!(tc2.is_null(), "expected NULL on second next_test_case");
        let err = read_string(a.context_last_error(ctx))
            .to_string_lossy()
            .into_owned();
        assert!(err.contains("not marked complete"), "got: {}", err);

        a.complete_and_free(ctx, tc1, CStatus::Valid, ptr::null());
        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                break;
            }
            a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
        }

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

#[test]
fn run_free_after_early_exit_does_not_hang() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 100);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 99, true);

        let run = a.run_start(ctx, s);
        let tc = a.next_test_case(ctx, run);
        a.run_free(ctx, run);
        // The caller still owns its handle after an early exit; free it now (as
        // a GC finaliser would), which drops the family's last reference.
        a.test_case_free(ctx, tc);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

/// One 200-case run of the `n >= 1_000_000` predicate suite against the
/// database at `db_path` under `key`. Returns the first value generated
/// and the last failing value observed.
unsafe fn run_replay_predicate_suite(
    a: &Api<'_>,
    db_path: &CString,
    key: &CString,
) -> (Option<i64>, Option<i64>) {
    let predicate = |n: i64| n >= 1_000_000;
    let mut first_seen: Option<i64> = None;
    let mut last_failure: Option<i64> = None;
    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 200);
        (a.settings_database)(ctx, s, &test_string(&db_path));
        (a.settings_database_key)(ctx, s, &test_string(&key));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 1, true);

        let run = a.run_start(ctx, s);
        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                break;
            }
            let mut n: i64 = 0;
            let rc = (a.generate_integer)(ctx, tc, 0, 2_000_000, &mut n);
            if rc == HEGEL_E_STOP_TEST {
                a.complete_and_free(ctx, tc, CStatus::Overrun, ptr::null());
                continue;
            }
            assert_eq!(rc, HEGEL_OK);
            if first_seen.is_none() {
                first_seen = Some(n);
            }
            if predicate(n) {
                last_failure = Some(n);
                let origin = CString::new("n >= 1_000_000").unwrap();
                a.complete_and_free(ctx, tc, CStatus::Interesting, origin.as_ptr());
            } else {
                a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());
            }
        }
        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
    (first_seen, last_failure)
}

/// Reproduces hegel-go report #2 via the C API: persist a failing example
/// on run 1, then run 2 with the same database + key and confirm the
/// first test case is a replay of the persisted (shrunk) failing value.
/// One library instance serves both runs; it is unloaded at the end of the
/// test, so the dlclose-then-thread-exit teardown that used to SIGSEGV on
/// TLS destructors is exercised on the way out.
///
/// If this test passes but hegel-go still sees the bug, the issue is in
/// hegel-go's database / key plumbing rather than in libhegel.
#[test]
fn libhegel_replays_persisted_failure_with_same_database_key() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    let tempdir = tempfile::TempDir::new().expect("tempdir");
    let db_path = CString::new(tempdir.path().to_string_lossy().as_bytes()).unwrap();
    let key = CString::new("replay-smoke").unwrap();

    let (_, last_failure) = unsafe { run_replay_predicate_suite(&a, &db_path, &key) };
    assert!(last_failure.is_some(), "run 1 never observed the failure");

    let (first_seen, _) = unsafe { run_replay_predicate_suite(&a, &db_path, &key) };
    let first = first_seen.expect("run 2 never received a test case");
    assert!(
        first >= 1_000_000,
        "expected replay of n>=1_000_000 as first test case, got n={}",
        first
    );
}

/// The same persist-then-replay flow, but the library is unloaded with
/// dlclose after run 1 and loaded afresh for run 2, as an embedder
/// restarting its engine does: nothing run 1 planted in the process may
/// crash the unload or the second instance, and the persisted failure must
/// replay through the fresh instance.
#[test]
fn libhegel_replays_across_a_dlclose_and_reload() {
    let tempdir = tempfile::TempDir::new().expect("tempdir");
    let db_path = CString::new(tempdir.path().to_string_lossy().as_bytes()).unwrap();
    let key = CString::new("replay-reload-smoke").unwrap();

    let last_failure = {
        let lib = unsafe { load() };
        let a = unsafe { bind(&lib) };
        unsafe { run_replay_predicate_suite(&a, &db_path, &key) }.1
    };
    assert!(last_failure.is_some(), "run 1 never observed the failure");

    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };
    let (first_seen, _) = unsafe { run_replay_predicate_suite(&a, &db_path, &key) };
    let first = first_seen.expect("run 2 never received a test case");
    assert!(
        first >= 1_000_000,
        "expected replay of n>=1_000_000 as first test case after reload, got n={}",
        first
    );
}

#[test]
fn health_check_surfaces_as_run_error() {
    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };

    unsafe {
        let ctx = (a.context_new)();
        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 200);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        a.settings_seed(ctx, s, 1, true);

        let run = a.run_start(ctx, s);

        loop {
            let tc = a.next_test_case(ctx, run);
            if tc.is_null() {
                break;
            }
            let mut n: i64 = 0;
            let rc = (a.generate_integer)(ctx, tc, 0, 1_000_000, &mut n);
            if rc == HEGEL_E_STOP_TEST {
                a.complete_and_free(ctx, tc, CStatus::Overrun, ptr::null());
            } else {
                a.complete_and_free(ctx, tc, CStatus::Invalid, ptr::null());
            }
        }

        let last_err = read_string(a.context_last_error(ctx))
            .to_string_lossy()
            .into_owned();
        assert_eq!(
            last_err, "",
            "next_test_case loop ended with error instead of normal completion: {}",
            last_err
        );

        let result = a.run_result(ctx, run);
        assert!(
            !result.is_null(),
            "hegel_run_result returned NULL after the health check fired; \
             last_error = {}",
            read_string(a.context_last_error(ctx)).to_string_lossy()
        );

        assert_eq!(
            a.run_result_status(ctx, result),
            CRunStatus::Error,
            "expected an errored run after the health check fired"
        );
        assert_eq!(
            a.run_result_failure_count(ctx, result),
            0,
            "a run-level error is not a failure of any test case"
        );
        let err_ptr = a.run_result_error(ctx, result);
        assert!(
            !err_ptr.is_null(),
            "expected hegel_run_result_error to carry the health-check message"
        );
        let msg = read_string(*err_ptr).to_string_lossy();
        assert!(
            msg.contains("FilterTooMuch"),
            "expected the run error to reference FilterTooMuch, got: {}",
            msg
        );
        assert_eq!(
            a.run_result_error_kind(ctx, result),
            (CRunErrorKind::HealthCheck, 1 << 0),
            "the kind names the failed check as its hegel_health_check_t bit"
        );
        a.run_result_free(ctx, result);

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        (a.context_free)(ctx);
    }
}

/// The temporal functions and handle types are exported by the built
/// library and callable through it: a zone source, a time zone spec over
/// it, the spec validators, a zoned draw in a named zone and the
/// formatters, with their structs passed by value and by pointer.
#[test]
fn libhegel_exports_the_temporal_functions() {
    use hegel_c::{
        hegel_date_t, hegel_datetime_t, hegel_owned_string_t, hegel_time_t, hegel_timestamp_t,
        hegel_timezone_kind_t, hegel_zoned_datetime_t,
    };
    type FnNew = unsafe extern "C" fn(*mut u8, *mut *mut u8) -> c_int;
    type FnHandle = unsafe extern "C" fn(*mut u8, *mut u8) -> c_int;
    type FnAddTzif =
        unsafe extern "C" fn(*mut u8, *mut u8, hegel_string_t, *const u8, usize) -> c_int;
    type FnForZone = unsafe extern "C" fn(
        *mut u8,
        *mut u8,
        *const u8,
        hegel_string_t,
        *const u8,
        *mut hegel_zoned_datetime_t,
    ) -> c_int;
    type FnFormatTimestamp =
        unsafe extern "C" fn(*mut u8, hegel_timestamp_t, *mut hegel_owned_string_t) -> c_int;
    type FnFormatZoned = unsafe extern "C" fn(
        *mut u8,
        *const hegel_zoned_datetime_t,
        hegel_string_t,
        *mut hegel_owned_string_t,
    ) -> c_int;
    type FnOwnedStringFree = unsafe extern "C" fn(*mut u8, *mut hegel_owned_string_t) -> c_int;
    type FnValidateTimestamp =
        unsafe extern "C" fn(*mut u8, hegel_timestamp_t, hegel_timestamp_t, u32) -> c_int;

    let lib = unsafe { load() };
    let a = unsafe { bind(&lib) };
    unsafe {
        let validate_timestamp: Symbol<FnValidateTimestamp> =
            lib.get(b"hegel_validate_timestamp\0").unwrap();
        let source_new: Symbol<FnNew> = lib.get(b"hegel_zone_source_new\0").unwrap();
        let source_free: Symbol<FnHandle> = lib.get(b"hegel_zone_source_free\0").unwrap();
        let add_tzif: Symbol<FnAddTzif> = lib.get(b"hegel_zone_source_add_tzif\0").unwrap();
        let tz_new: Symbol<FnNew> = lib.get(b"hegel_timezone_spec_new\0").unwrap();
        let tz_set_source: Symbol<unsafe extern "C" fn(*mut u8, *mut u8, *const u8) -> c_int> =
            lib.get(b"hegel_timezone_spec_set_source\0").unwrap();
        let tz_validate: Symbol<FnHandle> = lib.get(b"hegel_timezone_spec_validate\0").unwrap();
        let tz_free: Symbol<FnHandle> = lib.get(b"hegel_timezone_spec_free\0").unwrap();
        let zoned_new: Symbol<FnNew> = lib.get(b"hegel_zoned_spec_new\0").unwrap();
        let zoned_validate: Symbol<FnHandle> = lib.get(b"hegel_zoned_spec_validate\0").unwrap();
        let zoned_free: Symbol<FnHandle> = lib.get(b"hegel_zoned_spec_free\0").unwrap();
        let span_new: Symbol<FnNew> = lib.get(b"hegel_span_spec_new\0").unwrap();
        let span_validate: Symbol<FnHandle> = lib.get(b"hegel_span_spec_validate\0").unwrap();
        let span_free: Symbol<FnHandle> = lib.get(b"hegel_span_spec_free\0").unwrap();
        let for_zone: Symbol<FnForZone> = lib
            .get(b"hegel_generate_zoned_datetime_for_zone\0")
            .unwrap();
        let format_timestamp: Symbol<FnFormatTimestamp> =
            lib.get(b"hegel_format_timestamp\0").unwrap();
        let format_zoned: Symbol<FnFormatZoned> =
            lib.get(b"hegel_format_zoned_datetime\0").unwrap();
        let owned_string_free: Symbol<FnOwnedStringFree> =
            lib.get(b"hegel_owned_string_free\0").unwrap();
        for name in [
            &b"hegel_format_date\0"[..],
            b"hegel_format_time\0",
            b"hegel_format_datetime\0",
            b"hegel_format_offset\0",
            b"hegel_format_duration\0",
            b"hegel_format_span\0",
            b"hegel_zone_source_set_loader\0",
            b"hegel_validate_date\0",
            b"hegel_validate_time\0",
            b"hegel_validate_datetime\0",
            b"hegel_validate_offset\0",
            b"hegel_validate_duration\0",
        ] {
            lib.get::<unsafe extern "C" fn()>(name).unwrap();
        }

        let ctx = (a.context_new)();
        let read = |text: &mut hegel_owned_string_t| {
            let s = String::from_utf8(
                std::slice::from_raw_parts(text.data.cast::<u8>(), text.len).to_vec(),
            )
            .unwrap();
            assert_eq!(owned_string_free(ctx, text), HEGEL_OK);
            s
        };
        let mut text = hegel_owned_string_t {
            data: ptr::null(),
            len: 0,
        };
        let before_the_epoch = hegel_timestamp_t {
            second: -2,
            nanosecond: 500_000_000,
        };
        assert_eq!(format_timestamp(ctx, before_the_epoch, &mut text), HEGEL_OK);
        assert_eq!(read(&mut text), "1969-12-31T23:59:58.5Z");
        let epoch = hegel_timestamp_t {
            second: 0,
            nanosecond: 0,
        };
        let seconds = hegel_c::hegel_precision_t::HEGEL_PRECISION_SECONDS as u32;
        assert_eq!(
            validate_timestamp(ctx, before_the_epoch, epoch, seconds),
            HEGEL_OK
        );
        assert_eq!(
            validate_timestamp(ctx, epoch, before_the_epoch, seconds),
            HEGEL_E_INVALID_ARG
        );
        let err = read_string(a.context_last_error(ctx)).to_string_lossy();
        assert!(err.contains("min_value <= max_value"), "{err}");

        let mut source: *mut u8 = ptr::null_mut();
        assert_eq!(source_new(ctx, &mut source), HEGEL_OK);
        let name = hegel_string_t {
            data: c"Europe/Atlantis".as_ptr(),
            len: 15,
        };
        let bytes = jiff_tzdb::get("Europe/London").unwrap().1;
        assert_eq!(
            add_tzif(ctx, source, name, bytes.as_ptr(), bytes.len()),
            HEGEL_OK
        );
        let mut tz: *mut u8 = ptr::null_mut();
        assert_eq!(tz_new(ctx, &mut tz), HEGEL_OK);
        assert_eq!(tz_set_source(ctx, tz, source), HEGEL_OK);
        assert_eq!(tz_validate(ctx, tz), HEGEL_OK);
        let mut zoned: *mut u8 = ptr::null_mut();
        assert_eq!(zoned_new(ctx, &mut zoned), HEGEL_OK);
        assert_eq!(zoned_validate(ctx, zoned), HEGEL_OK);
        let mut span: *mut u8 = ptr::null_mut();
        assert_eq!(span_new(ctx, &mut span), HEGEL_OK);
        assert_eq!(span_validate(ctx, span), HEGEL_E_INVALID_ARG);
        let err = read_string(a.context_last_error(ctx)).to_string_lossy();
        assert!(err.starts_with("hegel_span_spec_validate: "), "{err}");

        let s = a.settings_new(ctx);
        a.settings_test_cases(ctx, s, 1);
        let empty = CString::new("").unwrap();
        (a.settings_database)(ctx, s, &test_string(&empty));
        a.settings_derandomize(ctx, s, true);
        let run = a.run_start(ctx, s);
        let tc = a.next_test_case(ctx, run);
        let mut value = hegel_zoned_datetime_t {
            civil: hegel_datetime_t {
                date: hegel_date_t {
                    year: 0,
                    month: 0,
                    day: 0,
                },
                time: hegel_time_t {
                    hour: 0,
                    minute: 0,
                    second: 0,
                    nanosecond: 0,
                },
            },
            offset_seconds: 0,
            offset_known: false,
            fold: false,
            kind: hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_UNIQUE,
            offset_before: 0,
            offset_after: 0,
            timestamp: before_the_epoch,
        };
        assert_eq!(for_zone(ctx, tc, source, name, zoned, &mut value), HEGEL_OK);
        assert!(value.offset_known);
        assert!((1..=12).contains(&value.civil.date.month));
        assert_eq!(format_zoned(ctx, &value, name, &mut text), HEGEL_OK);
        let shown = read(&mut text);
        assert!(shown.contains("[Europe/Atlantis]"), "{shown}");
        a.complete_and_free(ctx, tc, CStatus::Valid, ptr::null());

        a.run_free(ctx, run);
        a.settings_free(ctx, s);
        assert_eq!(span_free(ctx, span), HEGEL_OK);
        assert_eq!(zoned_free(ctx, zoned), HEGEL_OK);
        assert_eq!(source_free(ctx, source), HEGEL_OK);
        assert_eq!(tz_free(ctx, tz), HEGEL_OK);
        (a.context_free)(ctx);
    }
}

unsafe fn c_string_from_ptr(data: *const std::ffi::c_char) -> hegel_c::hegel_string_t {
    hegel_c::hegel_string_t {
        data,
        len: if data.is_null() {
            0
        } else {
            unsafe { std::ffi::CStr::from_ptr(data) }.to_bytes().len()
        },
    }
}

#[derive(Clone, Copy)]
struct TestString<'a>(&'a [u8]);
impl<'a> TestString<'a> {
    fn to_bytes(self) -> &'a [u8] {
        self.0
    }
    fn to_string_lossy(self) -> std::borrow::Cow<'a, str> {
        String::from_utf8_lossy(self.0)
    }
    fn to_owned(self) -> CString {
        CString::new(self.0).unwrap()
    }
}
unsafe fn read_string(value: hegel_string_t) -> TestString<'static> {
    TestString(if value.len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(value.data.cast(), value.len) }
    })
}

fn test_optional(value: &hegel_string_t) -> *const hegel_string_t {
    if value.data.is_null() && value.len == 0 {
        ptr::null()
    } else {
        value
    }
}
