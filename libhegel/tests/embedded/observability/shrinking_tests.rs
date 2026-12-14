use super::ShrinkObserver;

#[test]
fn pass_invocations_number_their_candidates_and_nest() {
    use crate::native::shrinker::SweepMode;
    let observer = ShrinkObserver::new();
    observer.set_enabled(true);
    observer.next_candidate(false);
    assert_eq!(observer.shrink_step(), None);
    let outer = observer.enter_pass("outer", SweepMode::Fast);
    observer.next_candidate(false);
    let inner = observer.enter_pass("inner", SweepMode::Confirm);
    observer.next_candidate(false);
    observer.next_candidate(false);
    let step = observer.shrink_step().unwrap();
    assert_eq!(
        (step.pass, step.invocation, step.candidate),
        ("inner", 2, 2)
    );
    assert_eq!(step.sweep.name(), "confirm");
    observer.leave_pass(inner);
    let step = observer.shrink_step().unwrap();
    assert_eq!(
        (step.pass, step.invocation, step.candidate),
        ("outer", 1, 1)
    );
    assert_eq!(step.sweep.name(), "fast");
    observer.leave_pass(outer);
    assert_eq!(observer.shrink_step(), None);
}

#[test]
fn shrink_bookkeeping_is_off_unless_observing() {
    use crate::native::shrinker::SweepMode;
    let observer = ShrinkObserver::new();
    assert_eq!(observer.enter_pass("pass", SweepMode::Fast), None);
    observer.next_candidate(true);
    observer.executed(|| unreachable!());
    observer.adopted();
    observer.leave_pass(None);
    assert_eq!(observer.shrink_step(), None);
    assert_eq!(observer.take_verdict(), None);
}

#[test]
fn an_adoption_marks_only_the_candidate_that_executed() {
    use crate::native::shrinker::SweepMode;
    let observer = ShrinkObserver::new();
    observer.set_enabled(true);
    observer.next_candidate(false);
    observer.executed(|| unreachable!());
    assert_eq!(observer.take_verdict(), None);
    let previous = observer.enter_pass("pass", SweepMode::Fast);
    observer.next_candidate(true);
    observer.executed(|| true);
    observer.adopted();
    let verdict = observer.take_verdict().unwrap();
    assert_eq!(
        (
            verdict.invocation,
            verdict.candidate,
            verdict.misaligned,
            verdict.accepted
        ),
        (1, 1, true, true)
    );
    observer.next_candidate(false);
    observer.executed(|| false);
    observer.next_candidate(false);
    observer.adopted();
    let verdict = observer.take_verdict().unwrap();
    assert_eq!((verdict.candidate, verdict.accepted), (2, false));
    observer.adopted();
    observer.leave_pass(previous);
    observer.adopted();
    assert_eq!(observer.take_verdict(), None);
}
