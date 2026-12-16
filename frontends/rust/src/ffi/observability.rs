//! Observability listeners (`hegel_add_observability_callback`): Rust
//! closures libhegel calls with each observation record it produces.

use super::hegel_c;
use super::{free_on_drop, require_ok, string_value, with_context};
use std::ffi::c_void;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// A listener as libhegel delivers to it: the record's JSON and the engine's
/// identity for the delivering thread.
pub(crate) type ListenerFn = dyn Fn(&str, u64) + Send + Sync;

unsafe extern "C" fn listener_trampoline(
    user_data: *mut c_void,
    record: hegel_c::hegel_string_t,
    thread_id: u64,
) {
    // SAFETY: user_data is the box `ListenerHandle::add` handed libhegel,
    // which keeps it alive until it calls `listener_release`, never during
    // a delivery, and it is only ever shared.
    let listener = unsafe { &*user_data.cast::<Box<ListenerFn>>() };
    let record = string_value(record);
    if let Err(payload) = catch_unwind(AssertUnwindSafe(|| listener(&record, thread_id))) {
        let _ = writeln!(
            std::io::stderr(),
            "An observability listener panicked: {}",
            crate::run_lifecycle::panic_message(&payload)
        );
    }
}

unsafe extern "C" fn listener_release(user_data: *mut c_void) {
    // SAFETY: user_data is the box `ListenerHandle::add` handed libhegel,
    // which calls this exactly once, when no delivery is in flight or will
    // follow.
    let listener = unsafe { Box::from_raw(user_data.cast::<Box<ListenerFn>>()) };
    let _ = catch_unwind(AssertUnwindSafe(move || drop(listener)));
}

/// One registration of a listener with libhegel, removed on drop. libhegel
/// owns the listener from registration on and releases it after its last
/// delivery, which may follow the removal on another thread.
pub(crate) struct ListenerHandle {
    data: *mut c_void,
}

// SAFETY: `data` is only passed back to libhegel to name the registration,
// and the listener it points at is `Send + Sync`. Removing a thread-local
// registration finds it only from the thread that added it, so the public
// guard for one is `!Send`.
unsafe impl Send for ListenerHandle {}
unsafe impl Sync for ListenerHandle {}

impl ListenerHandle {
    /// Register `listener` for records produced on this thread, or on every
    /// thread when `all_threads` is set.
    pub(crate) fn add(listener: Box<ListenerFn>, all_threads: bool) -> Self {
        let data = Box::into_raw(Box::new(listener)).cast::<c_void>();
        // SAFETY: ctx is this thread's live context; the trampoline and
        // release function match `data`, which libhegel owns from here on.
        // The call fails only for a null callback.
        require_ok(with_context(|ctx| unsafe {
            hegel_c::hegel_add_observability_callback(
                ctx,
                Some(listener_trampoline),
                data,
                all_threads,
                Some(listener_release),
            )
        }));
        ListenerHandle { data }
    }
}

impl Drop for ListenerHandle {
    fn drop(&mut self) {
        // SAFETY: the pair names this handle's registration; libhegel
        // releases `data` itself once no delivery is in flight.
        free_on_drop(|ctx| unsafe {
            hegel_c::hegel_remove_observability_callback(ctx, Some(listener_trampoline), self.data)
        });
    }
}
