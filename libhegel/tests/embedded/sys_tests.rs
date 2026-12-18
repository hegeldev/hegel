use alloc::format;
use alloc::string::ToString;
use alloc::vec;
use core::time::Duration;

use tempfile::TempDir;

use super::*;

fn temp_path(dir: &TempDir, name: &str) -> String {
    format!("{}/{}", dir.path().to_str().unwrap(), name)
}

#[test]
fn fs_write_truncates_an_existing_file() {
    let dir = TempDir::new().unwrap();
    let path = temp_path(&dir, "file");
    fs::write(&path, b"a much longer first draft").unwrap();
    fs::write(&path, b"short").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"short".to_vec());
}

#[test]
fn fs_append_creates_then_extends_a_file() {
    let dir = TempDir::new().unwrap();
    let path = temp_path(&dir, "file");
    let mut first = fs::AppendFile::open(&path).unwrap();
    let mut second = fs::AppendFile::open(&path).unwrap();
    first.append(b"first line\n").unwrap();
    second.append(b"second line\n").unwrap();
    first.append(b"third line\n").unwrap();
    assert_eq!(
        fs::read(&path).unwrap(),
        b"first line\nsecond line\nthird line\n".to_vec()
    );
}

#[test]
#[cfg(unix)]
fn append_holds_the_lock_across_short_writes() {
    use rustix::fs::{FlockOperation, Mode, OFlags, flock, open};

    let dir = TempDir::new().unwrap();
    let path = temp_path(&dir, "file");
    let mut writer = fs::AppendFile::open(&path).unwrap();
    let other = open(&path, OFlags::WRONLY, Mode::empty()).unwrap();
    let try_lock = || flock(&other, FlockOperation::NonBlockingLockExclusive);
    writer
        .with_lock(|fd| {
            imp::write_all(b"record\n", |chunk| {
                assert_eq!(try_lock(), Err(rustix::io::Errno::WOULDBLOCK));
                rustix::io::write(fd, &chunk[..1])
            })
        })
        .unwrap();
    try_lock().unwrap();
    flock(&other, FlockOperation::Unlock).unwrap();
    assert!(writer.with_lock(|_| Err(Error)).is_err());
    try_lock().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"record\n");
}

#[test]
fn fs_append_into_missing_directory_fails() {
    let dir = TempDir::new().unwrap();
    assert!(fs::append(&temp_path(&dir, "missing/file"), b"data").is_err());
}

#[test]
fn fs_read_of_missing_file_fails() {
    let dir = TempDir::new().unwrap();
    assert!(fs::read(&temp_path(&dir, "missing")).is_err());
}

#[test]
fn fs_write_into_missing_directory_fails() {
    let dir = TempDir::new().unwrap();
    assert!(fs::write(&temp_path(&dir, "no-such-dir/file"), b"x").is_err());
}

#[test]
fn fs_create_dir_all_builds_nested_directories() {
    let dir = TempDir::new().unwrap();
    let nested = temp_path(&dir, "a/b/c");
    fs::create_dir_all(&nested).unwrap();
    assert!(fs::exists(&nested));
    fs::write(&format!("{nested}/file"), b"x").unwrap();
}

#[test]
fn fs_create_dir_all_is_idempotent() {
    let dir = TempDir::new().unwrap();
    let nested = temp_path(&dir, "a/b");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir_all(&nested).unwrap();
    assert!(fs::exists(&nested));
}

#[test]
fn fs_create_dir_all_of_an_existing_file_reports_success() {
    let dir = TempDir::new().unwrap();
    let file = temp_path(&dir, "file");
    fs::write(&file, b"x").unwrap();
    fs::create_dir_all(&file).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"x".to_vec());
}

#[test]
fn fs_create_dir_all_fails_under_a_file() {
    let dir = TempDir::new().unwrap();
    let file = temp_path(&dir, "file");
    fs::write(&file, b"x").unwrap();
    assert!(fs::create_dir_all(&format!("{file}/sub")).is_err());
}

#[test]
fn fs_read_dir_lists_entry_names() {
    let dir = TempDir::new().unwrap();
    fs::write(&temp_path(&dir, "one"), b"1").unwrap();
    fs::write(&temp_path(&dir, "two"), b"2").unwrap();
    let mut names = fs::read_dir(dir.path().to_str().unwrap()).unwrap();
    names.sort();
    assert_eq!(names, vec!["one".to_string(), "two".to_string()]);
}

#[test]
fn fs_read_dir_of_missing_directory_fails() {
    let dir = TempDir::new().unwrap();
    assert!(fs::read_dir(&temp_path(&dir, "missing")).is_err());
}

#[test]
fn fs_read_dir_of_a_file_fails() {
    let dir = TempDir::new().unwrap();
    let file = temp_path(&dir, "file");
    fs::write(&file, b"x").unwrap();
    assert!(fs::read_dir(&file).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn fs_read_dir_skips_non_unicode_names() {
    use std::os::unix::ffi::OsStrExt;
    let dir = TempDir::new().unwrap();
    fs::write(&temp_path(&dir, "plain"), b"x").unwrap();
    let weird = dir
        .path()
        .join(std::ffi::OsStr::from_bytes(&[0x66, 0xff, 0xfe]));
    std::fs::write(&weird, b"y").unwrap();
    let names = fs::read_dir(dir.path().to_str().unwrap()).unwrap();
    assert_eq!(names, vec!["plain".to_string()]);
}

#[test]
fn fs_rename_moves_and_replaces() {
    let dir = TempDir::new().unwrap();
    let from = temp_path(&dir, "from");
    let to = temp_path(&dir, "to");
    fs::write(&from, b"new").unwrap();
    fs::write(&to, b"old").unwrap();
    fs::rename(&from, &to).unwrap();
    assert!(!fs::exists(&from));
    assert_eq!(fs::read(&to).unwrap(), b"new".to_vec());
}

#[cfg(unix)]
#[test]
fn fs_modified_reads_the_modification_time_in_nanoseconds() {
    let dir = TempDir::new().unwrap();
    let file = temp_path(&dir, "file");
    fs::write(&file, b"x").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::new(42, 7))
        .unwrap();
    assert_eq!(fs::modified(&file).unwrap(), 42_000_000_007);
    assert!(fs::modified(&temp_path(&dir, "missing")).is_err());
}

#[test]
fn fs_rename_of_missing_source_fails() {
    let dir = TempDir::new().unwrap();
    assert!(fs::rename(&temp_path(&dir, "missing"), &temp_path(&dir, "to")).is_err());
}

#[test]
fn fs_remove_file_deletes_and_reports_missing() {
    let dir = TempDir::new().unwrap();
    let path = temp_path(&dir, "file");
    fs::write(&path, b"x").unwrap();
    fs::remove_file(&path).unwrap();
    assert!(!fs::exists(&path));
    assert!(fs::remove_file(&path).is_err());
}

#[test]
fn fs_remove_dir_only_removes_empty_directories() {
    let dir = TempDir::new().unwrap();
    let sub = temp_path(&dir, "sub");
    fs::create_dir_all(&sub).unwrap();
    fs::write(&format!("{sub}/file"), b"x").unwrap();
    assert!(fs::remove_dir(&sub).is_err());
    fs::remove_file(&format!("{sub}/file")).unwrap();
    fs::remove_dir(&sub).unwrap();
    assert!(!fs::exists(&sub));
}

#[test]
fn instant_now_is_monotonic() {
    let a = Instant::now().unwrap();
    let b = Instant::now().unwrap();
    assert!(b >= a);
}

#[test]
fn instant_elapsed_and_duration_since_saturate() {
    let now = Instant::now().unwrap();
    let future = now + Duration::from_secs(3600);
    assert_eq!(now.duration_since(future), Duration::ZERO);
    assert!(future.duration_since(now) >= Duration::from_secs(3600));
    assert!(now.elapsed() < Duration::from_secs(3600));
}

#[test]
fn instant_add_and_sub_order_correctly() {
    let now = Instant::now().unwrap();
    assert!(now - Duration::from_secs(1) < now);
    assert!(now + Duration::from_secs(1) > now);
    assert!(now - Duration::MAX <= now);
    assert!(now + Duration::MAX >= now);
}

#[test]
fn entropy_fills_distinct_buffers() {
    let mut a = [0u8; 16];
    let mut b = [0u8; 16];
    entropy(&mut a).unwrap();
    entropy(&mut b).unwrap();
    assert_ne!(a, b, "two 16-byte entropy draws must differ");
}

#[cfg(unix)]
#[test]
fn urandom_is_available_and_fills_distinct_buffers() {
    assert!(urandom_available());
    let mut a = [0u8; 16];
    let mut b = [0u8; 16];
    urandom(&mut a).unwrap();
    urandom(&mut b).unwrap();
    assert_ne!(a, b, "two 16-byte urandom draws must differ");
}

#[cfg(windows)]
#[test]
fn urandom_is_unavailable() {
    assert!(!urandom_available());
    let mut buf = [0u8; 4];
    assert!(urandom(&mut buf).is_err());
}

/// Compile `source` into a shared library in `dir` and return its path.
#[cfg(unix)]
pub(crate) fn build_library(dir: &TempDir, name: &str, source: &str) -> String {
    let c_file = temp_path(dir, &format!("{name}.c"));
    std::fs::write(&c_file, source).unwrap();
    let lib = temp_path(dir, &format!("lib{name}.so"));
    let status = std::process::Command::new("cc")
        .args(["-shared", "-fPIC", "-o", &lib, &c_file])
        .status()
        .unwrap();
    assert!(status.success(), "cc failed: {status}");
    lib
}

/// Build a libvoidstar stand-in in `dir` whose `fuzz_json_data` appends
/// each event to `events` and whose `fuzz_flush` ends the line, returning
/// its path.
#[cfg(unix)]
pub(crate) fn fake_voidstar(dir: &TempDir, events: &str) -> String {
    build_library(
        dir,
        "voidstar",
        &format!(
            "#include <stdio.h>\n\
             static void put(const char *data, size_t len) {{\n\
               FILE *f = fopen(\"{events}\", \"a\"); fwrite(data, 1, len, f); fclose(f);\n\
             }}\n\
             void fuzz_json_data(const char *data, size_t len) {{ put(data, len); }}\n\
             void fuzz_flush(void) {{ put(\"\\n\", 1); }}\n"
        ),
    )
}

#[cfg(unix)]
#[test]
fn json_sink_sends_each_event_then_flushes() {
    let dir = TempDir::new().unwrap();
    let events = temp_path(&dir, "events");
    let lib = fake_voidstar(&dir, &events);
    let sink = json_sink(&lib, "fuzz_json_data", "fuzz_flush").unwrap();
    sink.send("{\"a\":1}");
    sink.send("{\"b\":2}");
    assert_eq!(
        std::fs::read_to_string(&events).unwrap(),
        "{\"a\":1}\n{\"b\":2}\n"
    );
}

#[cfg(unix)]
#[test]
fn json_sink_is_none_without_either_symbol_or_the_library() {
    let dir = TempDir::new().unwrap();
    let lib = fake_voidstar(&dir, &temp_path(&dir, "events"));
    assert!(json_sink(&lib, "fuzz_json_data", "fuzz_flushed").is_none());
    assert!(json_sink(&lib, "fuzz_json", "fuzz_flush").is_none());
    let missing = temp_path(&dir, "libmissing.so");
    assert!(json_sink(&missing, "fuzz_json_data", "fuzz_flush").is_none());
}

#[cfg(unix)]
#[test]
fn fuzz_source_lays_out_each_call_to_the_named_symbol_little_endian() {
    let dir = TempDir::new().unwrap();
    let lib = build_library(
        &dir,
        "counting",
        "#include <stdint.h>\n\
         uint64_t fuzz_get_random(void) { static uint64_t n = 0x0807060504030201; return n++; }\n",
    );
    let source = fuzz_source(&lib, "fuzz_get_random").unwrap();
    let mut buf = [0u8; 11];
    source.fill(&mut buf);
    assert_eq!(buf, [1, 2, 3, 4, 5, 6, 7, 8, 2, 2, 3]);
    let mut buf = [0u8; 4];
    source.fill(&mut buf);
    assert_eq!(buf, [3, 2, 3, 4]);
}

#[cfg(unix)]
#[test]
fn fuzz_source_is_none_when_the_library_lacks_the_symbol() {
    let dir = TempDir::new().unwrap();
    let lib = build_library(&dir, "other", "int fuzz_getchar(void) { return 4; }\n");
    assert!(fuzz_source(&lib, "fuzz_get_random").is_none());
    assert!(fuzz_source(&lib, "fuzz\0getchar").is_none());
}

#[cfg(unix)]
#[test]
fn fuzz_source_is_none_without_the_library() {
    let dir = TempDir::new().unwrap();
    assert!(fuzz_source(&temp_path(&dir, "libmissing.so"), "fuzz_get_random").is_none());
    assert!(fuzz_source(&temp_path(&dir, "lib\0.so"), "fuzz_get_random").is_none());
}

#[cfg(windows)]
#[test]
fn fuzz_source_is_unavailable() {
    assert!(fuzz_source("C:\\no\\such\\library.dll", "fuzz_get_random").is_none());
}

#[cfg(unix)]
#[test]
fn retry_intr_retries_interrupted_calls() {
    let mut calls = 0;
    let result = imp::retry_intr(|| {
        calls += 1;
        if calls < 3 {
            Err(rustix::io::Errno::INTR)
        } else {
            Ok(7)
        }
    });
    assert_eq!(result, Ok(7));
    assert_eq!(calls, 3);
}

#[cfg(unix)]
#[test]
fn retry_intr_passes_other_errors_through() {
    let mut calls = 0;
    let result: Result<u8, rustix::io::Errno> = imp::retry_intr(|| {
        calls += 1;
        Err(rustix::io::Errno::NOENT)
    });
    assert_eq!(result, Err(rustix::io::Errno::NOENT));
    assert_eq!(calls, 1);
}

#[cfg(unix)]
#[test]
fn fill_all_resumes_after_short_and_interrupted_fills() {
    let mut buf = [0u8; 6];
    let mut calls = 0;
    imp::fill_all(&mut buf, |chunk| {
        calls += 1;
        match calls {
            1 => Err(rustix::io::Errno::INTR),
            2 => {
                chunk[..2].copy_from_slice(b"ab");
                Ok(2)
            }
            _ => {
                let len = chunk.len();
                chunk.copy_from_slice(&b"cdef"[..len]);
                Ok(len)
            }
        }
    })
    .unwrap();
    assert_eq!(&buf, b"abcdef");
    assert_eq!(calls, 3);
}

#[cfg(unix)]
#[test]
fn fill_all_fails_on_zero_progress() {
    let mut buf = [0u8; 4];
    assert_eq!(imp::fill_all(&mut buf, |_| Ok(0)), Err(Error));
}

#[cfg(unix)]
#[test]
fn write_all_resumes_after_short_and_interrupted_writes() {
    let mut written = alloc::vec::Vec::new();
    let mut calls = 0;
    imp::write_all(b"abcdef", |chunk| {
        calls += 1;
        match calls {
            1 => Err(rustix::io::Errno::INTR),
            2 => {
                written.extend_from_slice(&chunk[..2]);
                Ok(2)
            }
            _ => {
                written.extend_from_slice(chunk);
                Ok(chunk.len())
            }
        }
    })
    .unwrap();
    assert_eq!(written, b"abcdef");
    assert_eq!(calls, 3);
}

#[cfg(unix)]
#[test]
fn write_all_fails_on_zero_progress() {
    assert_eq!(imp::write_all(b"data", |_| Ok(0)), Err(Error));
}

#[cfg(unix)]
#[test]
fn read_exact_requires_enough_bytes() {
    let dir = TempDir::new().unwrap();
    let path = temp_path(&dir, "file");
    fs::write(&path, b"1234").unwrap();
    let mut exact = [0u8; 4];
    imp::read_exact(&path, &mut exact).unwrap();
    assert_eq!(&exact, b"1234");
    let mut too_big = [0u8; 8];
    assert!(imp::read_exact(&path, &mut too_big).is_err());
    assert!(imp::read_exact(&temp_path(&dir, "missing"), &mut exact).is_err());
}

#[test]
fn env_var_reads_set_variables() {
    let expected = std::env::var("CARGO_PKG_NAME").unwrap();
    assert_eq!(env_var("CARGO_PKG_NAME"), Some(expected));
}

#[test]
fn env_var_of_unset_variable_is_none() {
    assert_eq!(env_var("HEGEL_SYS_TEST_DEFINITELY_UNSET"), None);
}

#[cfg(unix)]
#[test]
fn env_var_rejects_interior_nul() {
    assert_eq!(env_var("HEGEL\0SYS"), None);
}

#[cfg(windows)]
#[test]
fn env_var_distinguishes_empty_from_unset() {
    // SAFETY: the Win32 environment functions this exercises (and that
    // `env_var` calls directly) serialise access internally, so setting a
    // test-unique variable cannot race other tests' lookups.
    unsafe { std::env::set_var("HEGEL_SYS_TEST_EMPTY", "") };
    assert_eq!(env_var("HEGEL_SYS_TEST_EMPTY"), Some(String::new()));
}

#[cfg(windows)]
#[test]
fn env_var_reads_values_longer_than_its_first_buffer() {
    let long = "x".repeat(4000);
    // SAFETY: as in `env_var_distinguishes_empty_from_unset`.
    unsafe { std::env::set_var("HEGEL_SYS_TEST_LONG", &long) };
    assert_eq!(env_var("HEGEL_SYS_TEST_LONG"), Some(long));
}

#[test]
fn stderr_line_is_best_effort() {
    stderr_line("sys_tests: this line goes to the raw stderr fd");
}

#[test]
fn pid_is_nonzero_and_stable() {
    assert_ne!(pid(), 0);
    assert_eq!(pid(), pid());
}

#[test]
fn cwd_reports_an_absolute_directory() {
    let dir = cwd().unwrap();
    assert!(!dir.is_empty());
    assert!(fs::exists(&dir));
}

/// `body` as an executable `#!/bin/sh` script in `dir`, returning its path.
/// A child shell writes it: a file this process wrote could still be open
/// for writing in a sibling test's child between its fork and exec, and
/// executing it would then fail with `ETXTBSY`.
#[cfg(unix)]
fn executable_script(dir: &TempDir, name: &str, body: &str) -> String {
    let path = temp_path(dir, name);
    let script = format!("#!/bin/sh\n{body}");
    let write = "printf '%s\\n' \"$2\" > \"$1\" && chmod 755 \"$1\"";
    assert_eq!(
        process::run("/bin/sh", &["-c", write, "sh", &path, &script]).unwrap(),
        0
    );
    path
}

#[cfg(unix)]
#[test]
fn process_run_reports_the_exit_status() {
    assert_eq!(process::run("/bin/sh", &["-c", "exit 0"]).unwrap(), 0);
    assert_eq!(process::run("/bin/sh", &["-c", "exit 7"]).unwrap(), 7);
}

#[cfg(unix)]
#[test]
fn process_run_passes_the_program_as_its_own_first_argument_then_the_rest() {
    let dir = TempDir::new().unwrap();
    let script = executable_script(
        &dir,
        "record",
        "printf '%s\\n' \"$0\" \"$@\" > \"$(dirname \"$0\")/args\"",
    );
    assert_eq!(process::run(&script, &["--pause", "two words"]).unwrap(), 0);
    assert_eq!(
        fs::read(&temp_path(&dir, "args")).unwrap(),
        format!("{script}\n--pause\ntwo words\n").into_bytes()
    );
}

#[cfg(unix)]
#[test]
fn process_run_fails_for_a_program_that_cannot_start() {
    let dir = TempDir::new().unwrap();
    assert!(process::run(&temp_path(&dir, "missing"), &[]).is_err());
    let plain = temp_path(&dir, "plain");
    fs::write(&plain, b"not executable").unwrap();
    assert!(process::run(&plain, &[]).is_err());
    assert!(process::run("/bin/sh\0", &[]).is_err());
    assert!(process::run("/bin/sh", &["-c\0"]).is_err());
}

#[cfg(unix)]
#[test]
fn process_run_fails_for_a_program_killed_by_a_signal() {
    assert!(process::run("/bin/sh", &["-c", "kill -KILL $$"]).is_err());
}
