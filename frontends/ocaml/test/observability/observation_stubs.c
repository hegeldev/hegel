#include <errno.h>
#include <pthread.h>
#include <stdint.h>
#include <stdatomic.h>
#include <time.h>

#include <caml/alloc.h>
#include <caml/fail.h>
#include <caml/misc.h>
#include <caml/mlvalues.h>

CAMLprim value hegel_test_thread_id(value unit) {
  (void)unit;
  return caml_copy_int64((int64_t)(uintptr_t)pthread_self());
}

/* A raising finalizer skips the end hook and can terminate the test process
   on OxCaml. Reproduce the unmatched begin hook directly. */
CAMLprim value hegel_test_interrupted_finalizer(value unit) {
  (void)unit;
  caml_timing_hook begin = atomic_load(&caml_finalise_begin_hook);
  if (!begin) caml_failwith("missing finalizer timing hook");
  begin();
  return Val_unit;
}

/* A real collection can run both phases. Drive each pair of runtime hooks
   separately so one phase cannot hide a missing timer for the other. */
CAMLprim value hegel_test_gc_pause(value major, value milliseconds) {
  caml_timing_hook begin = Bool_val(major) ? atomic_load(&caml_major_slice_begin_hook)
                                          : atomic_load(&caml_minor_gc_begin_hook);
  caml_timing_hook end = Bool_val(major) ? atomic_load(&caml_major_slice_end_hook)
                                        : atomic_load(&caml_minor_gc_end_hook);
  if (!begin || !end) caml_failwith("missing GC timing hook");
  struct timespec delay = {0, Long_val(milliseconds) * 1000000};
  begin();
  while (nanosleep(&delay, &delay) == -1 && errno == EINTR) {}
  end();
  return Val_unit;
}
