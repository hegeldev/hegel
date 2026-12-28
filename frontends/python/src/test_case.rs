use crate::printer::{Printer, with_options};
use crate::time::{
    DateOptions, PyDate, PyDateTime, PyDuration, PySpan, PyTime, PyTimestamp, SpanSpec,
    TimeZoneSpec, ZonedSpec, date_from_c, date_to_c, datetime_from_c, datetime_to_c,
    duration_from_c, duration_to_c, time_from_c, time_to_c, timestamp_from_c, timestamp_to_c,
};
use crate::{
    InternalError, OutputSink, SendPtr, Settings, StringGenerator, ZoneSource, big_from_le,
    big_to_le, check, hstr, hstr_bytes, last_error, max_size_arg, opt_string_from, output_callback,
    string_from, with_ctx,
};
use hegel_c as c;
use hegel_c::hegel_result_t as Rc;
use num_bigint::BigInt;
use pyo3::prelude::*;
use pyo3::types::PyBytes;
use std::ptr;
use std::sync::Arc;

/// One property-test run: the engine's generate/shrink loop, driven through
/// `next_test_case`. Its output lines go to the `sink` it was started
/// with, as the engine prints them.
#[pyclass(frozen, name = "Run", module = "hegel._native")]
pub(crate) struct Run {
    raw: SendPtr<c::HegelRun>,
    _output: Option<Arc<OutputSink>>,
}

impl Drop for Run {
    fn drop(&mut self) {
        with_ctx(|ctx| unsafe {
            let _ = c::hegel_run_free(ctx, self.raw.0);
        });
    }
}

#[pymethods]
impl Run {
    #[staticmethod]
    #[pyo3(signature = (settings, sink))]
    fn start(py: Python<'_>, settings: &Settings, sink: Option<Py<PyAny>>) -> PyResult<Self> {
        let output = sink.map(OutputSink::new);
        let (callback, user_data) = output_callback(output.as_ref());
        let settings_ptr = SendPtr(settings.raw() as *mut c::HegelSettings);
        let mut raw: *mut c::HegelRun = ptr::null_mut();
        let raw_out = SendPtr(&mut raw as *mut *mut c::HegelRun);
        let rc = py.detach(move || {
            with_ctx(|ctx| unsafe {
                c::hegel_run_start(
                    ctx,
                    settings_ptr.get(),
                    callback,
                    user_data.get(),
                    raw_out.get(),
                )
            })
        });
        let run = Run {
            raw: SendPtr(raw),
            _output: output,
        };
        check(rc)?;
        Ok(run)
    }

    /// Like `start`, but the run replays `blob` until a replay fails
    /// instead of exploring. A run with no failures means the blob is
    /// stale.
    #[staticmethod]
    #[pyo3(signature = (settings, blob, sink))]
    fn start_blob(
        py: Python<'_>,
        settings: &Settings,
        blob: &str,
        sink: Option<Py<PyAny>>,
    ) -> PyResult<Self> {
        let output = sink.map(OutputSink::new);
        let (callback, user_data) = output_callback(output.as_ref());
        let settings_ptr = SendPtr(settings.raw() as *mut c::HegelSettings);
        let blob_ptr = SendPtr(blob.as_ptr() as *mut u8);
        let blob_len = blob.len();
        let mut raw: *mut c::HegelRun = ptr::null_mut();
        let raw_out = SendPtr(&mut raw as *mut *mut c::HegelRun);
        let rc = py.detach(move || {
            // SAFETY: `blob` outlives this call; the view is rebuilt here so
            // the closure captures only Send wrappers.
            let blob = hstr_bytes(unsafe { std::slice::from_raw_parts(blob_ptr.get(), blob_len) });
            with_ctx(|ctx| unsafe {
                c::hegel_run_start_blob(
                    ctx,
                    settings_ptr.get(),
                    blob,
                    callback,
                    user_data.get(),
                    raw_out.get(),
                )
            })
        });
        let run = Run {
            raw: SendPtr(raw),
            _output: output,
        };
        check(rc)?;
        Ok(run)
    }

    /// The next test case to drive, or `None` once the run is finished.
    fn next_test_case(&self, py: Python<'_>) -> PyResult<Option<TestCase>> {
        let run = self.raw;
        let mut raw: *mut c::HegelTestCase = ptr::null_mut();
        let raw_out = SendPtr(&mut raw as *mut *mut c::HegelTestCase);
        let rc = py.detach(move || {
            with_ctx(|ctx| unsafe { c::hegel_next_test_case(ctx, run.get(), raw_out.get()) })
        });
        check(rc)?;
        Ok((!raw.is_null()).then(|| TestCase { raw: SendPtr(raw) }))
    }

    fn result(&self, py: Python<'_>) -> PyResult<RunResult> {
        let run = self.raw;
        let mut raw: *mut c::HegelRunResult = ptr::null_mut();
        let raw_out = SendPtr(&mut raw as *mut *mut c::HegelRunResult);
        let rc = py.detach(move || {
            with_ctx(|ctx| unsafe { c::hegel_run_result(ctx, run.get(), raw_out.get()) })
        });
        check(rc)?;
        Ok(RunResult { raw: SendPtr(raw) })
    }
}

/// The outcome of a finished run.
#[pyclass(frozen, name = "RunResult", module = "hegel._native")]
pub(crate) struct RunResult {
    raw: SendPtr<c::HegelRunResult>,
}

impl Drop for RunResult {
    fn drop(&mut self) {
        with_ctx(|ctx| unsafe {
            let _ = c::hegel_run_result_free(ctx, self.raw.0);
        });
    }
}

#[pymethods]
impl RunResult {
    fn status(&self) -> PyResult<u32> {
        let mut status = c::hegel_run_status_t::HEGEL_RUN_STATUS_ERROR;
        with_ctx(|ctx| check(unsafe { c::hegel_run_result_status(ctx, self.raw.0, &mut status) }))?;
        Ok(status as u32)
    }

    fn error(&self) -> PyResult<Option<String>> {
        let mut p: *const c::hegel_string_t = ptr::null();
        with_ctx(|ctx| check(unsafe { c::hegel_run_result_error(ctx, self.raw.0, &mut p) }))?;
        Ok(opt_string_from(p))
    }

    /// Why the run errored, as `(RUN_ERROR_* kind, HC_* check)`; the check
    /// is meaningful only for a failed health check.
    fn error_kind(&self) -> PyResult<(u32, u32)> {
        let mut kind = c::hegel_run_error_kind_t::HEGEL_RUN_ERROR_NONE;
        let mut check_ = 0u32;
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_run_result_error_kind(ctx, self.raw.0, &mut kind, &mut check_)
            })
        })?;
        Ok((kind as u32, check_))
    }

    fn failure_count(&self) -> PyResult<usize> {
        let mut count = 0usize;
        with_ctx(|ctx| {
            check(unsafe { c::hegel_run_result_failure_count(ctx, self.raw.0, &mut count) })
        })?;
        Ok(count)
    }

    /// The `index`-th distinct failure as `(origin, reproduction_blob,
    /// caveat, output)`. The blob is absent for a failure the engine could
    /// not confirm, the caveat for a deterministic one, and the output (the
    /// failing test case's printed lines, without its diagnostic) when no
    /// execution stamped for capture failed there.
    #[allow(clippy::type_complexity)]
    fn failure(
        &self,
        index: usize,
    ) -> PyResult<(String, Option<String>, Option<String>, Option<String>)> {
        let mut f: *mut c::HegelFailure = ptr::null_mut();
        with_ctx(|ctx| {
            check(unsafe { c::hegel_run_result_failure(ctx, self.raw.0, index, &mut f) })?;
            let mut origin = c::hegel_string_t::default();
            let mut blob: *const c::hegel_string_t = ptr::null();
            let mut caveat: *const c::hegel_string_t = ptr::null();
            let mut output: *const c::hegel_string_t = ptr::null();
            let result = check(unsafe { c::hegel_failure_origin(ctx, f, &mut origin) })
                .and_then(|()| {
                    check(unsafe { c::hegel_failure_reproduction_blob(ctx, f, &mut blob) })
                })
                .and_then(|()| check(unsafe { c::hegel_failure_caveat(ctx, f, &mut caveat) }))
                .and_then(|()| check(unsafe { c::hegel_failure_output(ctx, f, &mut output) }))
                .map(|()| {
                    (
                        string_from(origin),
                        opt_string_from(blob),
                        opt_string_from(caveat),
                        opt_string_from(output),
                    )
                });
            let _ = unsafe { c::hegel_failure_free(ctx, f) };
            result
        })
    }
}

/// A handle onto one test case. Clones share the test case but own
/// independent choice streams; block handles share the stream and nest
/// their printed output.
#[pyclass(frozen, name = "TestCase", module = "hegel._native")]
pub(crate) struct TestCase {
    raw: SendPtr<c::HegelTestCase>,
}

impl Drop for TestCase {
    fn drop(&mut self) {
        with_ctx(|ctx| unsafe {
            let _ = c::hegel_test_case_free(ctx, self.raw.0);
        });
    }
}

impl TestCase {
    pub(crate) fn tc(&self) -> *mut c::HegelTestCase {
        self.raw.0
    }
}

/// A zoned datetime for a draw to write its result over.
fn empty_zoned_datetime() -> c::hegel_zoned_datetime_t {
    c::hegel_zoned_datetime_t {
        civil: datetime_to_c((2000, 1, 1, 0, 0, 0, 0)),
        offset_seconds: 0,
        offset_known: false,
        fold: false,
        kind: c::hegel_timezone_kind_t::HEGEL_TIMEZONE_KIND_UNIQUE,
        offset_before: 0,
        offset_after: 0,
        timestamp: c::hegel_timestamp_t {
            second: 0,
            nanosecond: 0,
        },
    }
}

#[pymethods]
impl TestCase {
    /// A handle with an independent choice stream, for another thread.
    fn clone(&self) -> PyResult<TestCase> {
        let mut raw: *mut c::HegelTestCase = ptr::null_mut();
        with_ctx(|ctx| check(unsafe { c::hegel_test_case_clone(ctx, self.tc(), &mut raw) }))?;
        Ok(TestCase { raw: SendPtr(raw) })
    }

    /// A handle sharing this one's choice stream whose printed output is a
    /// nested block indented `indent` further.
    fn block(&self, indent: u64) -> PyResult<TestCase> {
        let mut raw: *mut c::HegelTestCase = ptr::null_mut();
        with_ctx(|ctx| {
            check(unsafe { c::hegel_test_case_block(ctx, self.tc(), indent, &mut raw) })
        })?;
        Ok(TestCase { raw: SendPtr(raw) })
    }

    fn set_worker(&self, worker_index: i64) -> PyResult<()> {
        with_ctx(|ctx| {
            check(unsafe { c::hegel_test_case_set_worker(ctx, self.tc(), worker_index) })
        })
    }

    /// Whether the engine will use what this test case prints (its draws,
    /// notes and failure diagnostic): streamed by a verbose run, or kept
    /// for the failure report of a case stamped for capture.
    fn wants_output(&self) -> PyResult<bool> {
        let mut out = false;
        with_ctx(|ctx| {
            check(unsafe { c::hegel_test_case_wants_output(ctx, self.tc(), &mut out) })
        })?;
        Ok(out)
    }

    /// Whether the engine will use a failure's full diagnostic (its
    /// traceback): at debug verbosity, or for a case stamped for capture.
    /// Implies `wants_output`.
    fn wants_detail(&self) -> PyResult<bool> {
        let mut out = false;
        with_ctx(|ctx| {
            check(unsafe { c::hegel_test_case_wants_detail(ctx, self.tc(), &mut out) })
        })?;
        Ok(out)
    }

    fn wants_observation(&self) -> PyResult<bool> {
        let mut out = false;
        with_ctx(|ctx| {
            check(unsafe { c::hegel_test_case_wants_observation(ctx, self.tc(), &mut out) })
        })?;
        Ok(out)
    }

    fn set_observation_data(&self, arguments: &str, metadata: &str) -> PyResult<()> {
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_test_case_set_observation_data(ctx, self.tc(), hstr(arguments))
            })?;
            check(unsafe {
                c::hegel_test_case_set_observation_metadata(ctx, self.tc(), hstr(metadata))
            })
        })
    }

    /// Complete the test case. A failure (`STATUS_INTERESTING`) passes its
    /// `origin`, its one-line `summary` when output is wanted and its full
    /// `detail` when detail is wanted; every other status passes none.
    #[pyo3(signature = (status, origin=None, summary=None, detail=None))]
    fn mark_complete(
        &self,
        py: Python<'_>,
        status: u32,
        origin: Option<&str>,
        summary: Option<&str>,
        detail: Option<&str>,
    ) -> PyResult<()> {
        let views =
            [origin, summary, detail].map(|s| s.map(|s| (SendPtr(s.as_ptr() as *mut u8), s.len())));
        let tc = self.raw;
        let rc = py.detach(move || {
            // SAFETY: the strings outlive this call; the views are rebuilt
            // here so the closure captures only Send wrappers.
            let [origin, summary, detail] = views.map(|view| {
                view.map(|(p, len)| hstr_bytes(unsafe { std::slice::from_raw_parts(p.get(), len) }))
            });
            let arg =
                |s: &Option<c::hegel_string_t>| s.as_ref().map_or(ptr::null(), |s| s as *const _);
            with_ctx(|ctx| unsafe {
                c::hegel_mark_complete(
                    ctx,
                    tc.get(),
                    status,
                    arg(&origin),
                    arg(&summary),
                    arg(&detail),
                )
            })
        });
        match rc {
            Rc::HEGEL_E_INVALID_ARG => Err(InternalError::new_err(format!(
                "libhegel rejected a test case's completion: {}",
                last_error()
            ))),
            rc => check(rc),
        }
    }

    #[pyo3(signature = (p, forced=None))]
    fn generate_boolean(&self, p: f64, forced: Option<bool>) -> PyResult<bool> {
        let mut out = false;
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_boolean(
                    ctx,
                    self.tc(),
                    p,
                    forced.unwrap_or(false),
                    forced.is_some(),
                    &mut out,
                )
            })
        })?;
        Ok(out)
    }

    /// Draw an integer in `[min_value, max_value]`, of any magnitude.
    fn generate_integer(&self, min_value: BigInt, max_value: BigInt) -> PyResult<BigInt> {
        if let (Ok(lo), Ok(hi)) = (i64::try_from(&min_value), i64::try_from(&max_value)) {
            let mut out = 0i64;
            with_ctx(|ctx| {
                check(unsafe { c::hegel_generate_integer(ctx, self.tc(), lo, hi, &mut out) })
            })?;
            return Ok(BigInt::from(out));
        }
        let lo = big_to_le(&min_value);
        let hi = big_to_le(&max_value);
        let mut out = vec![0u8; lo.len().max(hi.len()) + 1];
        let mut out_len = 0usize;
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_integer_big(
                    ctx,
                    self.tc(),
                    lo.as_ptr(),
                    lo.len(),
                    hi.as_ptr(),
                    hi.len(),
                    out.as_mut_ptr(),
                    out.len(),
                    &mut out_len,
                )
            })
        })?;
        if out_len > out.len() {
            return Err(InternalError::new_err(
                "hegel_generate_integer_big wrote more bytes than its buffer holds",
            ));
        }
        Ok(big_from_le(&out[..out_len]))
    }

    fn generate_float(
        &self,
        width: u32,
        min_value: f64,
        max_value: f64,
        allow_nan: bool,
        allow_infinity: bool,
        exclude_min: bool,
        exclude_max: bool,
        smallest_nonzero_magnitude: f64,
    ) -> PyResult<f64> {
        let mut out = 0f64;
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_float(
                    ctx,
                    self.tc(),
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
            })
        })?;
        Ok(out)
    }

    fn generate_bytes<'py>(
        &self,
        py: Python<'py>,
        min_size: u64,
        max_size: Option<u64>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let mut result = c::hegel_generate_bytes_result_t {
            data: ptr::null_mut(),
            len: 0,
        };
        let bytes = with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_bytes(
                    ctx,
                    self.tc(),
                    min_size,
                    max_size_arg(max_size),
                    &mut result,
                )
            })?;
            // SAFETY: on success data points to len bytes owned by us until
            // released with the matching free.
            let bytes = unsafe { std::slice::from_raw_parts(result.data, result.len) }.to_vec();
            let _ = unsafe { c::hegel_generate_bytes_result_free(ctx, &mut result) };
            Ok::<_, PyErr>(bytes)
        })?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Draw a string as UTF-8 (WTF-8 for surrogates) bytes; decode in Python
    /// with `surrogatepass`.
    fn generate_string<'py>(
        &self,
        py: Python<'py>,
        generator: &StringGenerator,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let mut result = c::hegel_owned_string_t::default();
        let bytes = with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_string(ctx, self.tc(), generator.raw(), &mut result)
            })?;
            // SAFETY: as for generate_bytes.
            let bytes = unsafe { std::slice::from_raw_parts(result.data as *const u8, result.len) }
                .to_vec();
            let _ = unsafe { c::hegel_owned_string_free(ctx, &mut result) };
            Ok::<_, PyErr>(bytes)
        })?;
        Ok(PyBytes::new(py, &bytes))
    }

    /// Draw a date in `[min_value, max_value]` on the weekdays and in the
    /// months `options` allows (every one for `None`).
    #[pyo3(signature = (min_value, max_value, options))]
    fn generate_date(
        &self,
        min_value: PyDate,
        max_value: PyDate,
        options: Option<&DateOptions>,
    ) -> PyResult<PyDate> {
        let mut out = date_to_c(min_value);
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_date(
                    ctx,
                    self.tc(),
                    date_to_c(min_value),
                    date_to_c(max_value),
                    options.map_or(ptr::null(), DateOptions::raw),
                    &mut out,
                )
            })
        })?;
        Ok(date_from_c(out))
    }

    /// Draw a time of day in `[min_value, max_value]` that is a whole
    /// number of `precision` units (a `PRECISION_*` constant).
    fn generate_time(
        &self,
        min_value: PyTime,
        max_value: PyTime,
        precision: u32,
    ) -> PyResult<PyTime> {
        let mut out = time_to_c(min_value);
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_time(
                    ctx,
                    self.tc(),
                    time_to_c(min_value),
                    time_to_c(max_value),
                    precision,
                    &mut out,
                )
            })
        })?;
        Ok(time_from_c(out))
    }

    /// Draw a naive datetime in `[min_value, max_value]` whose time of day
    /// is a whole number of `precision` units.
    fn generate_datetime(
        &self,
        min_value: PyDateTime,
        max_value: PyDateTime,
        precision: u32,
    ) -> PyResult<PyDateTime> {
        let mut out = datetime_to_c(min_value);
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_datetime(
                    ctx,
                    self.tc(),
                    datetime_to_c(min_value),
                    datetime_to_c(max_value),
                    precision,
                    &mut out,
                )
            })
        })?;
        Ok(datetime_from_c(out))
    }

    /// Draw a signed duration in `[min_value, max_value]` that is a whole
    /// number of `precision` units, as `(seconds, nanoseconds)` of one sign.
    fn generate_duration(
        &self,
        min_value: PyDuration,
        max_value: PyDuration,
        precision: u32,
    ) -> PyResult<PyDuration> {
        let mut out = duration_to_c(min_value);
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_duration(
                    ctx,
                    self.tc(),
                    duration_to_c(min_value),
                    duration_to_c(max_value),
                    precision,
                    &mut out,
                )
            })
        })?;
        Ok(duration_from_c(out))
    }

    /// Draw an instant in `[min_value, max_value]`, each `(seconds,
    /// nanoseconds)` since the Unix epoch, that is a whole number of
    /// `precision` units since the epoch.
    fn generate_timestamp(
        &self,
        min_value: PyTimestamp,
        max_value: PyTimestamp,
        precision: u32,
    ) -> PyResult<PyTimestamp> {
        let mut out = timestamp_to_c(min_value);
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_timestamp(
                    ctx,
                    self.tc(),
                    timestamp_to_c(min_value),
                    timestamp_to_c(max_value),
                    precision,
                    &mut out,
                )
            })
        })?;
        Ok(timestamp_from_c(out))
    }

    /// Draw a calendar span within `spec`, as its ten unit values from
    /// years to nanoseconds.
    fn generate_span(&self, spec: &SpanSpec) -> PyResult<PySpan> {
        let mut out = c::hegel_span_t {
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
        with_ctx(|ctx| {
            check(unsafe { c::hegel_generate_span(ctx, self.tc(), spec.raw(), &mut out) })
        })?;
        Ok((
            out.years,
            out.months,
            out.weeks,
            out.days,
            out.hours,
            out.minutes,
            out.seconds,
            out.milliseconds,
            out.microseconds,
            out.nanoseconds,
        ))
    }

    /// Draw a known UTC offset in `[min_seconds, max_seconds]` that is a
    /// whole number of `granularity` units (a `GRANULARITY_*` constant).
    fn generate_offset(
        &self,
        min_seconds: i32,
        max_seconds: i32,
        granularity: u32,
    ) -> PyResult<i32> {
        let mut out = c::hegel_offset_t {
            seconds: 0,
            known: false,
        };
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_offset(
                    ctx,
                    self.tc(),
                    min_seconds,
                    max_seconds,
                    granularity,
                    false,
                    &mut out,
                )
            })
        })?;
        Ok(out.seconds)
    }

    /// Draw an IANA time zone name `spec` allows.
    fn generate_timezone(&self, spec: &TimeZoneSpec) -> PyResult<String> {
        let mut result = c::hegel_owned_string_t::default();
        with_ctx(|ctx| {
            check(unsafe { c::hegel_generate_timezone(ctx, self.tc(), spec.raw(), &mut result) })?;
            let name = string_from(result);
            let _ = unsafe { c::hegel_owned_string_free(ctx, &mut result) };
            Ok(name)
        })
    }

    /// Draw a zoned datetime, as `(zone, civil, fold, kind, offset_seconds,
    /// offset_known, timestamp)`. The draw may run a zone source's loader,
    /// so the GIL is released meanwhile.
    #[allow(clippy::type_complexity)]
    fn generate_zoned_datetime(
        &self,
        py: Python<'_>,
        tz_spec: &TimeZoneSpec,
        zoned_spec: &ZonedSpec,
    ) -> PyResult<(String, PyDateTime, bool, u32, i32, bool, (i64, u32))> {
        let tc = SendPtr(self.tc());
        let tz_spec = SendPtr(tz_spec.raw() as *mut c::HegelTimezoneSpec);
        let zoned_spec = SendPtr(zoned_spec.raw() as *mut c::HegelZonedSpec);
        let (rc, name, out) = py.detach(move || {
            let mut zone = c::hegel_owned_string_t::default();
            let mut out = empty_zoned_datetime();
            with_ctx(|ctx| unsafe {
                let rc = c::hegel_generate_zoned_datetime(
                    ctx,
                    tc.get(),
                    tz_spec.get(),
                    zoned_spec.get(),
                    &mut out,
                    &mut zone,
                );
                if rc != Rc::HEGEL_OK {
                    return (rc, String::new(), out);
                }
                let name = string_from(zone);
                let _ = c::hegel_owned_string_free(ctx, &mut zone);
                (rc, name, out)
            })
        });
        check(rc)?;
        Ok((
            name,
            datetime_from_c(out.civil),
            out.fold,
            out.kind as u32,
            out.offset_seconds,
            out.offset_known,
            timestamp_from_c(out.timestamp),
        ))
    }

    /// Draw a zoned datetime in the zone `name` of `source`, as `(civil,
    /// fold, kind, offset_seconds, offset_known, timestamp)`, recording no
    /// zone choice. The draw may run the source's loader, so the GIL is
    /// released meanwhile.
    #[allow(clippy::type_complexity)]
    fn generate_zoned_datetime_for_zone(
        &self,
        py: Python<'_>,
        source: &ZoneSource,
        name: &str,
        zoned_spec: &ZonedSpec,
    ) -> PyResult<(PyDateTime, bool, u32, i32, bool, (i64, u32))> {
        let tc = SendPtr(self.tc());
        let source = SendPtr(source.raw() as *mut c::HegelZoneSource);
        let zoned_spec = SendPtr(zoned_spec.raw() as *mut c::HegelZonedSpec);
        let (rc, out) = py.detach(move || {
            let mut out = empty_zoned_datetime();
            let rc = with_ctx(|ctx| unsafe {
                c::hegel_generate_zoned_datetime_for_zone(
                    ctx,
                    tc.get(),
                    source.get(),
                    hstr(name),
                    zoned_spec.get(),
                    &mut out,
                )
            });
            (rc, out)
        });
        check(rc)?;
        Ok((
            datetime_from_c(out.civil),
            out.fold,
            out.kind as u32,
            out.offset_seconds,
            out.offset_known,
            timestamp_from_c(out.timestamp),
        ))
    }

    #[pyo3(signature = (version))]
    fn generate_uuid<'py>(
        &self,
        py: Python<'py>,
        version: Option<u8>,
    ) -> PyResult<Bound<'py, PyBytes>> {
        let mut out = [0u8; 16];
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_generate_uuid(
                    ctx,
                    self.tc(),
                    version.unwrap_or(0),
                    version.is_some(),
                    out.as_mut_ptr(),
                )
            })
        })?;
        Ok(PyBytes::new(py, &out))
    }

    fn generate_ipv4<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let mut out = [0u8; 4];
        with_ctx(|ctx| check(unsafe { c::hegel_generate_ipv4(ctx, self.tc(), out.as_mut_ptr()) }))?;
        Ok(PyBytes::new(py, &out))
    }

    fn generate_ipv6<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyBytes>> {
        let mut out = [0u8; 16];
        with_ctx(|ctx| check(unsafe { c::hegel_generate_ipv6(ctx, self.tc(), out.as_mut_ptr()) }))?;
        Ok(PyBytes::new(py, &out))
    }

    fn target(&self, value: f64, label: &str) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_target(ctx, self.tc(), value, hstr(label)) }))
    }

    fn event(&self, label: &str) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_event(ctx, self.tc(), hstr(label)) }))
    }

    fn event_value(&self, value: f64, label: &str) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_event_value(ctx, self.tc(), value, hstr(label)) }))
    }

    fn start_span(&self, label: u64) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_start_span(ctx, self.tc(), label) }))
    }

    fn stop_span(&self, discard: bool) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_stop_span(ctx, self.tc(), discard) }))
    }

    /// Pause fault injection on this test case until `unpause_faults`:
    /// inside Antithesis, a stateful invariant declared with
    /// `pause_faults`, or `hegel.antithesis.with_faults_paused`'s callback,
    /// runs between the pair; outside Antithesis nothing happens. Both run
    /// Antithesis's fault-control program, so the GIL is released around
    /// them.
    fn pause_faults(&self, py: Python<'_>) -> PyResult<()> {
        let tc = self.raw;
        check(py.detach(move || with_ctx(|ctx| unsafe { c::hegel_pause_faults(ctx, tc.get()) })))
    }

    /// Resume fault injection paused by `pause_faults`.
    fn unpause_faults(&self, py: Python<'_>) -> PyResult<()> {
        let tc = self.raw;
        check(py.detach(move || with_ctx(|ctx| unsafe { c::hegel_unpause_faults(ctx, tc.get()) })))
    }

    /// Append whole lines of text to this handle's print region. A dead
    /// region (the document was already read) is a silent no-op.
    fn note(&self, text: &str) -> PyResult<()> {
        with_ctx(
            |ctx| match unsafe { c::hegel_note(ctx, self.tc(), hstr(text)) } {
                Rc::HEGEL_E_INVALID_HANDLE => Ok(()),
                rc => check(rc),
            },
        )
    }

    /// A printer onto this handle's region of the test case's document.
    fn printer(&self, max_width: u64) -> PyResult<Printer> {
        let mut raw: *mut c::HegelPrinter = ptr::null_mut();
        with_options(max_width, |ctx, options| {
            check(unsafe { c::hegel_test_case_printer(ctx, self.tc(), options, &mut raw) })
        })?;
        Ok(Printer::from_raw(raw))
    }

    fn new_collection(&self, min_size: u64, max_size: Option<u64>) -> PyResult<Collection> {
        let max_size = max_size.unwrap_or(u64::MAX);
        let mut raw: *mut c::HegelCollection = ptr::null_mut();
        with_ctx(|ctx| {
            check(unsafe { c::hegel_new_collection(ctx, self.tc(), min_size, max_size, &mut raw) })
        })?;
        Ok(Collection { raw: SendPtr(raw) })
    }

    fn new_repeat(&self) -> PyResult<Repeat> {
        let mut raw: *mut c::HegelRepeat = ptr::null_mut();
        with_ctx(|ctx| check(unsafe { c::hegel_new_repeat(ctx, self.tc(), &mut raw) }))?;
        Ok(Repeat { raw: SendPtr(raw) })
    }

    fn new_recursion(&self, max_depth: u64, max_leaves: u64) -> PyResult<Recursion> {
        let mut raw: *mut c::HegelRecursion = ptr::null_mut();
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_new_recursion(ctx, self.tc(), max_depth, max_leaves, &mut raw)
            })
        })?;
        Ok(Recursion { raw: SendPtr(raw) })
    }

    fn new_pool(&self) -> PyResult<Pool> {
        let mut raw: *mut c::HegelPool = ptr::null_mut();
        with_ctx(|ctx| check(unsafe { c::hegel_new_pool(ctx, self.tc(), &mut raw) }))?;
        Ok(Pool { raw: SendPtr(raw) })
    }

    /// Create an empty state machine with its concurrency bounds and step
    /// count; declare rules and invariants on it, then `start` it.
    fn new_state_machine(
        &self,
        min_concurrency: i64,
        max_concurrency: i64,
        step_count: i64,
    ) -> PyResult<StateMachine> {
        let mut raw: *mut c::HegelStateMachine = ptr::null_mut();
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_new_state_machine(
                    ctx,
                    self.tc(),
                    min_concurrency,
                    max_concurrency,
                    step_count,
                    &mut raw,
                )
            })
        })?;
        Ok(StateMachine { raw: SendPtr(raw) })
    }
}

#[pyclass(frozen, name = "Collection", module = "hegel._native")]
pub(crate) struct Collection {
    raw: SendPtr<c::HegelCollection>,
}

impl Drop for Collection {
    fn drop(&mut self) {
        with_ctx(|ctx| unsafe {
            let _ = c::hegel_collection_free(ctx, self.raw.0);
        });
    }
}

#[pymethods]
impl Collection {
    fn more(&self, tc: &TestCase) -> PyResult<bool> {
        let mut out = false;
        with_ctx(|ctx| {
            check(unsafe { c::hegel_collection_more(ctx, tc.tc(), self.raw.0, &mut out) })
        })?;
        Ok(out)
    }

    #[pyo3(signature = (tc, why))]
    fn reject(&self, tc: &TestCase, why: Option<&str>) -> PyResult<()> {
        let s = why.map(hstr);
        let p = s.as_ref().map_or(ptr::null(), |s| s as *const _);
        with_ctx(|ctx| check(unsafe { c::hegel_collection_reject(ctx, tc.tc(), self.raw.0, p) }))
    }
}

#[pyclass(frozen, name = "Repeat", module = "hegel._native")]
pub(crate) struct Repeat {
    raw: SendPtr<c::HegelRepeat>,
}

impl Drop for Repeat {
    fn drop(&mut self) {
        with_ctx(|ctx| unsafe {
            let _ = c::hegel_repeat_free(ctx, self.raw.0);
        });
    }
}

#[pymethods]
impl Repeat {
    fn more(&self, tc: &TestCase) -> PyResult<bool> {
        let mut out = false;
        with_ctx(|ctx| check(unsafe { c::hegel_repeat_more(ctx, tc.tc(), self.raw.0, &mut out) }))?;
        Ok(out)
    }

    fn failed(&self, tc: &TestCase) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_repeat_failed(ctx, tc.tc(), self.raw.0) }))
    }
}

#[pyclass(frozen, name = "Recursion", module = "hegel._native")]
pub(crate) struct Recursion {
    raw: SendPtr<c::HegelRecursion>,
}

impl Drop for Recursion {
    fn drop(&mut self) {
        with_ctx(|ctx| unsafe {
            let _ = c::hegel_recursion_free(ctx, self.raw.0);
        });
    }
}

#[pymethods]
impl Recursion {
    fn branch(&self, tc: &TestCase, depth: u64) -> PyResult<bool> {
        let mut out = false;
        with_ctx(|ctx| {
            check(unsafe { c::hegel_recursion_branch(ctx, tc.tc(), self.raw.0, depth, &mut out) })
        })?;
        Ok(out)
    }

    /// Raises `RetrySignal` when the leaf budget is exceeded.
    fn leaf(&self, tc: &TestCase) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_recursion_leaf(ctx, tc.tc(), self.raw.0) }))
    }

    /// Raises `AssumeFailed` once the retry budget is exhausted.
    fn retry(&self, tc: &TestCase) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_recursion_retry(ctx, tc.tc(), self.raw.0) }))
    }

    /// Raises `RetrySignal` when the finished attempt was mispriced.
    fn finish(&self, tc: &TestCase) -> PyResult<()> {
        with_ctx(|ctx| check(unsafe { c::hegel_recursion_finish(ctx, tc.tc(), self.raw.0) }))
    }
}

#[pyclass(frozen, name = "Pool", module = "hegel._native")]
pub(crate) struct Pool {
    raw: SendPtr<c::HegelPool>,
}

impl Drop for Pool {
    fn drop(&mut self) {
        with_ctx(|ctx| unsafe {
            let _ = c::hegel_pool_free(ctx, self.raw.0);
        });
    }
}

#[pymethods]
impl Pool {
    fn add(&self, tc: &TestCase) -> PyResult<i64> {
        let mut out = 0i64;
        with_ctx(|ctx| check(unsafe { c::hegel_pool_add(ctx, tc.tc(), self.raw.0, &mut out) }))?;
        Ok(out)
    }

    /// Raises `AssumeFailed` when the pool is empty.
    fn generate(&self, tc: &TestCase, consume: bool) -> PyResult<i64> {
        let mut out = 0i64;
        with_ctx(|ctx| {
            check(unsafe { c::hegel_pool_generate(ctx, tc.tc(), self.raw.0, consume, &mut out) })
        })?;
        Ok(out)
    }

    /// Put back `variable_id`, which a consuming `generate` removed, so it
    /// can be drawn again.
    fn restore(&self, tc: &TestCase, variable_id: i64) -> PyResult<()> {
        with_ctx(|ctx| {
            check(unsafe { c::hegel_pool_restore(ctx, tc.tc(), self.raw.0, variable_id) })
        })
    }
}

#[pyclass(frozen, name = "StateMachine", module = "hegel._native")]
pub(crate) struct StateMachine {
    raw: SendPtr<c::HegelStateMachine>,
}

impl Drop for StateMachine {
    fn drop(&mut self) {
        with_ctx(|ctx| unsafe {
            let _ = c::hegel_state_machine_free(ctx, self.raw.0);
        });
    }
}

#[pymethods]
impl StateMachine {
    /// Declare the next rule: its index is the number of rules declared
    /// before it. `groups` lists the ids of the concurrency groups it
    /// belongs to.
    fn add_rule(&self, tc: &TestCase, name: &str, weight: f64, groups: Vec<i64>) -> PyResult<()> {
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_state_machine_add_rule(
                    ctx,
                    tc.tc(),
                    self.raw.0,
                    hstr(name),
                    weight,
                    groups.as_ptr(),
                    groups.len(),
                )
            })
        })
    }

    /// Declare the next invariant: its index is the number of invariants
    /// declared before it.
    fn add_invariant(&self, tc: &TestCase, name: &str, always_check: bool) -> PyResult<()> {
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_state_machine_add_invariant(
                    ctx,
                    tc.tc(),
                    self.raw.0,
                    hstr(name),
                    always_check,
                )
            })
        })
    }

    /// Seal the declared rules and invariants and draw the concurrency
    /// level, returning `max_concurrency`: the number of workers to run.
    fn start(&self, tc: &TestCase) -> PyResult<i64> {
        let mut out = 0i64;
        with_ctx(|ctx| {
            check(unsafe { c::hegel_state_machine_start(ctx, tc.tc(), self.raw.0, &mut out) })
        })?;
        Ok(out)
    }

    /// The next round's group id and concurrency level, or `None` once the
    /// machine is done.
    fn next_group(&self, tc: &TestCase) -> PyResult<Option<(i64, i64)>> {
        let mut out = 0i64;
        let mut concurrency = 0i64;
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_state_machine_next_group(
                    ctx,
                    tc.tc(),
                    self.raw.0,
                    &mut out,
                    &mut concurrency,
                )
            })
        })?;
        Ok((out != c::HEGEL_STATE_MACHINE_DONE).then_some((out, concurrency)))
    }

    /// The next rule index for `worker_index`, or `None` at the join point.
    fn next_rule(&self, tc: &TestCase, worker_index: i64) -> PyResult<Option<i64>> {
        let mut out = 0i64;
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_state_machine_next_rule(ctx, tc.tc(), self.raw.0, worker_index, &mut out)
            })
        })?;
        Ok((out != c::HEGEL_STATE_MACHINE_DONE).then_some(out))
    }

    fn rule_rejected(&self, tc: &TestCase, worker_index: i64) -> PyResult<()> {
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_state_machine_rule_rejected(ctx, tc.tc(), self.raw.0, worker_index)
            })
        })
    }

    fn should_check_invariant(&self, tc: &TestCase, invariant_index: i64) -> PyResult<bool> {
        let mut out = false;
        with_ctx(|ctx| {
            check(unsafe {
                c::hegel_state_machine_should_check_invariant(
                    ctx,
                    tc.tc(),
                    self.raw.0,
                    invariant_index,
                    &mut out,
                )
            })
        })?;
        Ok(out)
    }
}
