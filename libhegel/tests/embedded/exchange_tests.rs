//! Embedded tests for `src/exchange.rs`.

use super::*;
use alloc::string::ToString;

use crate::backend::TestCaseResult;
use crate::native::core::NativeTestCase;
use crate::native::data_source::NativeDataSource;

fn fresh_source() -> BoxedDataSource {
    let ntc = NativeTestCase::for_choices(&[], None, None);
    let (data_source, _handle) = NativeDataSource::new(ntc);
    Box::new(data_source)
}

#[test]
fn drive_hands_each_offered_case_to_run_case_and_returns_the_result() {
    let exchange = CaseExchange::new();
    let fut = async {
        for _ in 0..3 {
            exchange.offer(fresh_source()).await;
        }
        "done"
    };
    let mut seen = 0;
    let out = drive(&exchange, fut, |ds| {
        seen += 1;
        ds.mark_complete(&TestCaseResult::Valid);
    });
    assert_eq!(out, "done");
    assert_eq!(seen, 3);
}

#[test]
fn offer_resumes_only_after_the_driver_polls_again() {
    let exchange = CaseExchange::new();
    let resumed = std::cell::Cell::new(false);
    let fut = async {
        exchange.offer(fresh_source()).await;
        resumed.set(true);
    };
    let mut fut = std::pin::pin!(fut);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    assert!(fut.as_mut().poll(&mut cx).is_pending());
    assert!(!resumed.get());
    exchange
        .take()
        .unwrap()
        .mark_complete(&TestCaseResult::Valid);
    assert!(fut.as_mut().poll(&mut cx).is_ready());
    assert!(resumed.get());
}

#[test]
fn take_errors_when_nothing_was_offered() {
    let err = CaseExchange::new().take().err().unwrap();
    let msg = err.to_string();
    assert!(
        msg.contains("suspended without offering a test case"),
        "{msg}"
    );
    assert!(msg.contains("bug in hegel"), "{msg}");
}

#[test]
fn default_is_an_empty_exchange() {
    let exchange = CaseExchange::default();
    let fut = async {
        exchange.offer(fresh_source()).await;
        7
    };
    let out = drive(&exchange, fut, |ds| {
        ds.mark_complete(&TestCaseResult::Valid);
    });
    assert_eq!(out, 7);
}

#[test]
fn drive_no_yield_returns_the_value_of_a_non_offering_future() {
    assert_eq!(drive_no_yield(async { 41 + 1 }), 42);
}

#[test]
fn a_replay_has_no_observed_phase_until_its_scope_ends() {
    let exchange = CaseExchange::new();
    let shrink = exchange.scoped_phase(Some(Phase::Shrink));
    let outer = exchange.scoped_replay();
    let inner = exchange.scoped_replay();
    drop(inner);
    assert_eq!(exchange.observed_phase(), None);
    assert_eq!(*exchange.phase.lock(), Some(Phase::Shrink));
    drop(outer);
    assert_eq!(exchange.observed_phase(), Some(Phase::Shrink));
    drop(shrink);
    assert_eq!(exchange.observed_phase(), Some(Phase::Generate));
}

#[test]
fn pass_invocations_number_their_candidates_and_nest() {
    use crate::native::shrinker::SweepMode;
    let exchange = CaseExchange::new();
    exchange.observe();
    exchange.next_candidate(false);
    assert_eq!(exchange.shrink_step(), None);
    let outer = exchange.enter_pass("outer", SweepMode::Fast);
    exchange.next_candidate(false);
    let inner = exchange.enter_pass("inner", SweepMode::Confirm);
    exchange.next_candidate(false);
    exchange.next_candidate(false);
    let step = exchange.shrink_step().unwrap();
    assert_eq!(
        (step.pass, step.invocation, step.candidate),
        ("inner", 2, 2)
    );
    assert_eq!(step.sweep.name(), "confirm");
    exchange.leave_pass(inner);
    let step = exchange.shrink_step().unwrap();
    assert_eq!(
        (step.pass, step.invocation, step.candidate),
        ("outer", 1, 1)
    );
    assert_eq!(step.sweep.name(), "fast");
    exchange.leave_pass(outer);
    assert_eq!(exchange.shrink_step(), None);
}

#[test]
fn shrink_bookkeeping_is_off_unless_observing() {
    use crate::native::shrinker::SweepMode;
    let exchange = CaseExchange::new();
    assert_eq!(exchange.enter_pass("pass", SweepMode::Fast), None);
    exchange.next_candidate(true);
    exchange.executed(|| unreachable!());
    exchange.adopted();
    exchange.leave_pass(None);
    assert_eq!(exchange.shrink_step(), None);
    assert_eq!(exchange.take_verdict(), None);
}

#[test]
fn an_adoption_marks_only_the_candidate_that_executed() {
    use crate::native::shrinker::SweepMode;
    let exchange = CaseExchange::new();
    exchange.observe();
    exchange.next_candidate(false);
    exchange.executed(|| unreachable!());
    assert_eq!(exchange.take_verdict(), None);
    let previous = exchange.enter_pass("pass", SweepMode::Fast);
    exchange.next_candidate(true);
    exchange.executed(|| true);
    exchange.adopted();
    let verdict = exchange.take_verdict().unwrap();
    assert_eq!(
        (
            verdict.invocation,
            verdict.candidate,
            verdict.misaligned,
            verdict.accepted
        ),
        (1, 1, true, true)
    );
    exchange.next_candidate(false);
    exchange.executed(|| false);
    exchange.next_candidate(false);
    exchange.adopted();
    let verdict = exchange.take_verdict().unwrap();
    assert_eq!((verdict.candidate, verdict.accepted), (2, false));
    exchange.adopted();
    exchange.leave_pass(previous);
    exchange.adopted();
    assert_eq!(exchange.take_verdict(), None);
}
