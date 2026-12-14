//! Unit tests for `Shrinker::fixate_shrink_passes`.

use crate::exchange::drive_no_yield;
use crate::native::HashMap;
use crate::native::bignum::BigInt;
use crate::native::core::choices::IntegerChoice;
use crate::native::core::{ChoiceNode, ChoiceValue, Spans};
use crate::native::shrinker::{ShrinkPass, ShrinkRun, Shrinker};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

fn int_node(value: i128) -> ChoiceNode {
    ChoiceNode::integer(
        IntegerChoice::new(BigInt::from(0), BigInt::from(100), BigInt::from(0)),
        BigInt::from(value),
        false,
    )
}

#[test]
fn fixate_shrink_passes_runs_passes_to_fixed_point() {
    let initial = vec![int_node(10), int_node(20)];
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    let mut passes = vec![ShrinkPass::new(
        "zero_choices",
        Box::new(|sh| Box::pin(sh.zero_choices())),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    let values: Vec<_> = shrinker
        .current_nodes
        .iter()
        .map(|n| match &n.value() {
            ChoiceValue::Integer(v) => i128::try_from(v).unwrap(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(values, vec![0, 0]);
}

#[test]
fn fixate_shrink_passes_records_deletion_stat_when_pass_shortens() {
    let initial = vec![int_node(1); 5];
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    shrinker.set_debug(|_| {});
    let mut passes = vec![ShrinkPass::new(
        "delete_chunks",
        Box::new(|sh| Box::pin(sh.delete_chunks())),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    assert!(shrinker.current_nodes.is_empty());
    assert_eq!(passes[0].deletions, 5);
}

#[test]
fn consider_short_circuits_when_stalled() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let counter = Arc::new(AtomicUsize::new(0));
    let counter_clone = counter.clone();
    let mut shrinker = Shrinker::with_probe(
        Box::new(move |run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                counter_clone.fetch_add(1, Ordering::Relaxed);
                let interesting = matches!(&nodes[0].value(),
                    ChoiceValue::Integer(v) if i128::try_from(v).unwrap() < 5);
                (interesting, nodes.to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    drive_no_yield(shrinker.consider(&[int_node(3)])).unwrap();
    let baseline = counter.load(Ordering::Relaxed);
    shrinker.max_stall = 10;
    shrinker.calls_at_last_shrink = shrinker.calls;
    for v in 10..60 {
        drive_no_yield(shrinker.consider(&[int_node(v)])).unwrap();
    }
    assert!(
        counter.load(Ordering::Relaxed) - baseline <= 10,
        "test_fn invoked {} times post-baseline, expected <= 10",
        counter.load(Ordering::Relaxed) - baseline
    );
}

#[test]
fn max_stall_grows_after_shrink() {
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                let v = match &nodes[0].value() {
                    ChoiceValue::Integer(v) => i128::try_from(v).unwrap(),
                    _ => unreachable!(),
                };
                (v == 1 || v == 9, nodes.to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(20)],
        Spans::new(),
    );
    shrinker.max_stall = 5;
    let accepted_first = drive_no_yield(shrinker.consider(&[int_node(9)])).unwrap();
    assert!(accepted_first);
    let stall_after_first = shrinker.max_stall;
    for v in [8, 7, 6] {
        drive_no_yield(shrinker.consider(&[int_node(v)])).unwrap();
    }
    drive_no_yield(shrinker.consider(&[int_node(1)])).unwrap();
    assert!(
        shrinker.max_stall > stall_after_first,
        "max_stall failed to grow: {} -> {}",
        stall_after_first,
        shrinker.max_stall
    );
}

#[test]
fn consider_adopts_early_exit_nodes_from_a_longer_candidate() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = calls.clone();
    let mut shrinker = Shrinker::with_probe(
        Box::new(move |run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                calls_clone.fetch_add(1, Ordering::Relaxed);
                (true, nodes[..1].to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    let adopted = drive_no_yield(shrinker.consider(&[int_node(3), int_node(9)])).unwrap();
    assert!(adopted);
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(shrinker.current_nodes.len(), 1);
    match &shrinker.current_nodes[0].value() {
        ChoiceValue::Integer(v) => assert_eq!(i128::try_from(v).unwrap(), 3),
        _ => unreachable!(),
    }
}

#[test]
fn consider_rejects_a_longer_candidate_whose_prefix_is_larger_without_running() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = calls.clone();
    let mut shrinker = Shrinker::with_probe(
        Box::new(move |run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                calls_clone.fetch_add(1, Ordering::Relaxed);
                (true, nodes.to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(2)],
        Spans::new(),
    );
    let adopted = drive_no_yield(shrinker.consider(&[int_node(7), int_node(0)])).unwrap();
    assert!(!adopted);
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(shrinker.current_nodes.len(), 1);
    match &shrinker.current_nodes[0].value() {
        ChoiceValue::Integer(v) => assert_eq!(i128::try_from(v).unwrap(), 2),
        _ => unreachable!(),
    }
}

#[test]
fn shrink_terminates_when_stalled() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = calls.clone();
    let initial = vec![int_node(5); 100];
    let mut shrinker = Shrinker::with_probe(
        Box::new(move |run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                calls_clone.fetch_add(1, Ordering::Relaxed);
                (true, nodes.to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    shrinker.max_stall = 200;
    drive_no_yield(shrinker.shrink()).unwrap();
    assert!(
        calls.load(Ordering::Relaxed) <= 2 + 4 * shrinker.max_stall,
        "shrinker did not terminate fast enough: {} calls, max_stall {}",
        calls.load(Ordering::Relaxed),
        shrinker.max_stall
    );
}

#[test]
fn fixate_passes_does_full_run_even_when_stalled() {
    let initial: Vec<ChoiceNode> = (0..20).map(int_node).collect();
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                let interesting = nodes.len() == 20 && nodes
                    .iter()
                    .enumerate()
                    .all(|(i, n)| matches!(&n.value(), ChoiceValue::Integer(v) if i128::try_from(v).unwrap() == i as i128));
                (interesting, nodes.to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    shrinker.max_stall = 5;
    shrinker.set_debug(|_| {});
    let mut passes: Vec<ShrinkPass> = (1..=5)
        .map(|i| {
            ShrinkPass::new(
                "node_program",
                Box::new(move |sh| Box::pin(sh.node_program(i))),
            )
        })
        .collect();
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    assert!(passes.last().unwrap().calls > 0);
}

#[test]
fn fixate_steps_a_failing_pass_only_once_per_outer_iteration() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = calls.clone();
    let mut shrinker = Shrinker::with_probe(
        Box::new(move |run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                calls_clone.fetch_add(1, Ordering::Relaxed);
                let interesting = matches!(&nodes[0].value(),
                    ChoiceValue::Integer(v) if i128::try_from(v).unwrap() == 5);
                (interesting, nodes.to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    let mut passes = vec![ShrinkPass::new(
        "always_fails",
        Box::new(|sh| {
            Box::pin(async move {
                sh.consider(&[int_node(4)]).await?;
                Ok(())
            })
        }),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "a pass that makes calls without improving must not be re-stepped"
    );
}

#[test]
fn fixate_re_steps_a_failing_stochastic_pass_up_to_its_retry_budget() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = calls.clone();
    let mut shrinker = Shrinker::with_probe(
        Box::new(move |run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                calls_clone.fetch_add(1, Ordering::Relaxed);
                let interesting = matches!(&nodes[0].value(),
                    ChoiceValue::Integer(v) if i128::try_from(v).unwrap() == 5);
                (interesting, nodes.to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    let mut passes = vec![
        ShrinkPass::new(
            "always_fails",
            Box::new(|sh| {
                Box::pin(async move {
                    sh.consider(&[int_node(4)]).await?;
                    Ok(())
                })
            }),
        )
        .stochastic(),
    ];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    assert_eq!(
        calls.load(Ordering::Relaxed),
        6,
        "a stochastic pass gets the full consecutive-failure retry budget"
    );
}

#[test]
fn fixate_stops_re_stepping_a_stochastic_pass_that_makes_no_calls() {
    let attempts = std::sync::atomic::AtomicUsize::new(0);
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    let mut passes = vec![
        ShrinkPass::new(
            "no_op",
            Box::new(|_| {
                attempts.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                Box::pin(async { Ok(()) })
            }),
        )
        .stochastic(),
    ];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    assert_eq!(attempts.load(std::sync::atomic::Ordering::Relaxed), 1);
}

#[test]
fn fixate_grants_each_outer_iteration_a_fresh_stall_window() {
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    shrinker.improvements = 1;
    shrinker.calls = 1000;
    shrinker.calls_at_last_shrink = 0;
    shrinker.max_stall = 10;
    let mut passes = vec![ShrinkPass::new(
        "zero_choices",
        Box::new(|sh| Box::pin(sh.zero_choices())),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    let v = match &shrinker.current_nodes[0].value() {
        ChoiceValue::Integer(v) => i128::try_from(v).unwrap(),
        _ => unreachable!(),
    };
    assert_eq!(
        v, 0,
        "a stall latched in a previous iteration must not gate the next iteration's candidates"
    );
}

#[test]
fn fixate_shrink_passes_reorders_useful_passes_to_the_front() {
    let initial = vec![int_node(5)];
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    let mut passes = vec![
        ShrinkPass::new("useless", Box::new(|_| Box::pin(async { Ok(()) }))),
        ShrinkPass::new(
            "useful",
            Box::new(|sh| Box::pin(sh.binary_search_integer_towards_zero())),
        ),
    ];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    assert_eq!(passes[0].name, "useful");
    assert_eq!(passes[1].name, "useless");
}

#[test]
fn fixate_emits_debug_per_pass_step_when_debug_set() {
    use std::sync::{Arc, Mutex};
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let log_clone = log.clone();
    let initial = vec![int_node(5)];
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    shrinker.set_debug(move |msg| log_clone.lock().unwrap().push(msg.to_string()));
    let mut passes = vec![ShrinkPass::new(
        "binary_search_integer_towards_zero",
        Box::new(|sh| Box::pin(sh.binary_search_integer_towards_zero())),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    let messages = log.lock().unwrap();
    assert!(
        messages
            .iter()
            .any(|m| m == "Trying shrink pass: binary_search_integer_towards_zero"),
        "expected per-pass running message in log, got: {:?}",
        *messages
    );
}

#[test]
fn shrink_emits_profile_report_when_debug_set() {
    use std::sync::{Arc, Mutex};
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let log_clone = log.clone();
    let initial = vec![int_node(5); 3];
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    shrinker.set_debug(move |msg| log_clone.lock().unwrap().push(msg.to_string()));
    drive_no_yield(shrinker.shrink()).unwrap();
    let messages = log.lock().unwrap();
    let profile = messages
        .iter()
        .position(|m| m == "Shrink pass profiling")
        .unwrap();
    let report = &messages[profile + 1..];
    let useful = report.iter().position(|m| m == "Useful passes:").unwrap();
    let useless = report.iter().position(|m| m == "Useless passes:").unwrap();
    assert!(
        report[useful + 1..useless]
            .iter()
            .any(|m| m.starts_with("  * ") && m.contains(" shrank and "))
    );
    assert!(
        report
            .iter()
            .filter(|m| m.starts_with("  * "))
            .all(|m| !m.contains(" made 0 calls"))
    );
}

#[test]
fn shrink_profile_reports_singular_call_unit() {
    use std::sync::{Arc, Mutex};
    let log = Arc::new(Mutex::new(Vec::<String>::new()));
    let log_clone = log.clone();
    let initial = vec![int_node(0)];
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    shrinker.set_debug(move |msg| log_clone.lock().unwrap().push(msg.to_string()));
    drive_no_yield(shrinker.shrink()).unwrap();
    let combined = log.lock().unwrap().join("\n");
    assert!(
        combined.contains("1 call of which 1 shrank and 0 were misaligned, deleting 1 choice."),
        "incorrect pluralization for 1 choice. log: {}",
        combined
    );
}

#[test]
fn shrink_stops_immediately_when_deadline_already_passed() {
    use core::time::Duration;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::sys::Instant;
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = calls.clone();
    let initial = vec![int_node(5); 50];
    let mut shrinker = Shrinker::with_probe(
        Box::new(move |run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => {
                calls_clone.fetch_add(1, Ordering::Relaxed);
                (true, nodes.to_vec(), Spans::new())
            }
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    shrinker.deadline = Some(Instant::now().unwrap() - Duration::from_secs(1));
    drive_no_yield(shrinker.shrink()).unwrap();
    assert!(shrinker.timed_out, "expected the shrink to time out");
    assert_eq!(
        shrinker.calls, 0,
        "no candidate should have been considered"
    );
    assert_eq!(
        calls.load(Ordering::Relaxed),
        0,
        "the test fn must not have been invoked"
    );
    assert_eq!(
        shrinker.current_nodes.len(),
        50,
        "the example must be left unshrunk when the deadline has passed"
    );
}

#[test]
fn shrink_completes_normally_with_a_future_deadline() {
    use core::time::Duration;

    use crate::sys::Instant;
    let initial = vec![int_node(10), int_node(20)];
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (!nodes.is_empty(), nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        initial,
        Spans::new(),
    );
    shrinker.deadline = Some(Instant::now().unwrap() + Duration::from_secs(300));
    drive_no_yield(shrinker.shrink()).unwrap();
    assert!(!shrinker.timed_out);
    let values: Vec<_> = shrinker
        .current_nodes
        .iter()
        .map(|n| match &n.value() {
            ChoiceValue::Integer(v) => i128::try_from(v).unwrap(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        values,
        vec![0],
        "should shrink to the minimal non-empty sequence"
    );
}

#[test]
fn consider_and_probe_stop_when_improvement_cap_reached() {
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    shrinker.max_improvements = 0;
    assert!(drive_no_yield(shrinker.consider(&[int_node(0)])).is_err());
    assert!(drive_no_yield(shrinker.probe(&[ChoiceValue::Integer(BigInt::from(0))], 8)).is_err());
    assert_eq!(shrinker.calls, 0, "the cap stops before any execution");
}

#[test]
fn fixate_hands_an_improving_stochastic_pass_over_to_the_deterministic_passes() {
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(10)],
        Spans::new(),
    );
    shrinker.set_debug(|_| {});
    let mut passes = vec![
        ShrinkPass::new(
            "decrement",
            Box::new(|sh| {
                Box::pin(async move {
                    let Some(v) = sh.int_value_bigint(0) else {
                        return Ok(());
                    };
                    if v > BigInt::from(0) {
                        sh.replace_int(0, &(v - BigInt::from(1))).await?;
                    }
                    Ok(())
                })
            }),
        )
        .stochastic(),
        ShrinkPass::new("zero_choices", Box::new(|sh| Box::pin(sh.zero_choices()))),
    ];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    let shrinks_of = |name: &str| passes.iter().find(|s| s.name == name).unwrap().shrinks;
    assert_eq!(
        shrinks_of("decrement"),
        1,
        "the stochastic pass is stepped once after it improves, not walked to the end"
    );
    assert_eq!(shrinks_of("zero_choices"), 1);
    match &shrinker.current_nodes[0].value() {
        ChoiceValue::Integer(v) => assert_eq!(i128::try_from(v).unwrap(), 0),
        _ => unreachable!(),
    }
}

#[test]
fn past_deadline_latches_and_short_circuits_consider_and_probe() {
    use core::time::Duration;

    use crate::sys::Instant;
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    shrinker.deadline = Some(Instant::now().unwrap() - Duration::from_secs(1));
    assert!(drive_no_yield(shrinker.consider(&[int_node(0)])).is_err());
    assert!(shrinker.timed_out);
    assert!(drive_no_yield(shrinker.consider(&[int_node(0)])).is_err());
    assert!(drive_no_yield(shrinker.probe(&[ChoiceValue::Integer(BigInt::from(0))], 8)).is_err());
    let replacement = HashMap::from_iter([(0, ChoiceValue::Integer(BigInt::from(0)))]);
    assert!(drive_no_yield(shrinker.replace(&replacement)).is_err());
    assert_eq!(shrinker.calls, 0, "nothing should have been executed");
}

use crate::native::shrinker::{ProbeFuture, ShrinkProbe, SweepMode};
use std::sync::{Arc, Mutex};

/// The adversarial landscape for a dry-sweep rule: every candidate is
/// truly interesting, but every fast single-run judgment misses, so a
/// fast sweep is dry from the first proposal. Confirm-mode judgments
/// report the truth.
struct L3Probe {
    mode: SweepMode,
    mode_calls: Arc<Mutex<Vec<SweepMode>>>,
}

impl ShrinkProbe for L3Probe {
    fn set_sweep_mode(&mut self, mode: SweepMode) -> Option<SweepMode> {
        let previous = self.mode;
        self.mode = mode;
        self.mode_calls.lock().unwrap().push(mode);
        Some(previous)
    }

    fn run<'s>(&'s mut self, req: ShrinkRun<'s>) -> ProbeFuture<'s> {
        let outcome = match req {
            ShrinkRun::Full(nodes) => (
                self.mode == SweepMode::Confirm,
                nodes.to_vec(),
                Spans::new(),
            ),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        };
        Box::pin(core::future::ready(Ok(outcome.into())))
    }
}

#[test]
fn a_confirmation_sweep_rescues_improvements_dry_fast_sweeps_missed() {
    let mode_calls: Arc<Mutex<Vec<SweepMode>>> = Arc::default();
    let mut shrinker = Shrinker::with_probe(
        Box::new(L3Probe {
            mode: SweepMode::Fast,
            mode_calls: Arc::clone(&mode_calls),
        }),
        vec![int_node(10), int_node(20)],
        Spans::new(),
    );
    let mut passes = vec![ShrinkPass::new(
        "zero_choices",
        Box::new(|sh| Box::pin(sh.zero_choices())),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    let values: Vec<_> = shrinker
        .current_nodes
        .iter()
        .map(|n| match &n.value() {
            ChoiceValue::Integer(v) => i128::try_from(v).unwrap(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        values,
        vec![0, 0],
        "every improvement here is only reachable through a confirmation sweep"
    );
    let calls = mode_calls.lock().unwrap();
    assert_eq!(calls.first(), Some(&SweepMode::Confirm));
    assert_eq!(
        calls.last(),
        Some(&SweepMode::Fast),
        "the scheduler must restore the entry mode after each confirmation sweep"
    );
}

#[test]
fn a_probe_that_declines_sweep_modes_gets_no_confirmation_sweep() {
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (false, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    let mut passes = vec![ShrinkPass::new(
        "zero_choices",
        Box::new(|sh| Box::pin(sh.zero_choices())),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    assert_eq!(
        shrinker.calls, 1,
        "a dry fast fixpoint with a declining probe ends the shrink outright"
    );
}

use core::sync::atomic::{AtomicUsize, Ordering};

struct AdoptionRecorder {
    adopted: Arc<AtomicUsize>,
}

impl crate::native::shrinker::ShrinkProbe for AdoptionRecorder {
    fn run<'s>(&'s mut self, req: ShrinkRun<'s>) -> crate::native::shrinker::ProbeFuture<'s> {
        Box::pin(core::future::ready(Ok(match req {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            ShrinkRun::Probe { .. } => (true, vec![int_node(0)], Spans::new()),
        }
        .into())))
    }

    fn candidate_adopted(&mut self) -> Result<(), crate::control::InternalError> {
        self.adopted.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// Interesting only in a confirmation sweep, and only for the value 40 —
/// the last candidate the wiring test's pass proposes.
struct ConfirmOnlyWinner {
    mode: SweepMode,
}

impl ShrinkProbe for ConfirmOnlyWinner {
    fn set_sweep_mode(&mut self, mode: SweepMode) -> Option<SweepMode> {
        let previous = self.mode;
        self.mode = mode;
        Some(previous)
    }

    fn run<'s>(&'s mut self, req: ShrinkRun<'s>) -> ProbeFuture<'s> {
        let outcome = match req {
            ShrinkRun::Full(nodes) => (
                self.mode == SweepMode::Confirm
                    && matches!(&nodes[0].value(),
                        ChoiceValue::Integer(v) if i128::try_from(v).unwrap() == 40),
                nodes.to_vec(),
                Spans::new(),
            ),
            ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
        };
        Box::pin(core::future::ready(Ok(outcome.into())))
    }
}

/// Pins the scheduler's sweep bookkeeping around the confirmation
/// iteration: with `improvements` set and a tiny `max_stall`, the fast
/// iteration latches its stall guard after three quiet candidates and
/// drops the rest, so the pass's only winning candidate — its last
/// proposal, interesting only under Confirm — is reachable solely through
/// a confirmation iteration that runs with the guard off.
#[test]
fn the_confirmation_sweep_reaches_candidates_the_latched_stall_guard_dropped() {
    let mut shrinker = Shrinker::with_probe(
        Box::new(ConfirmOnlyWinner {
            mode: SweepMode::Fast,
        }),
        vec![int_node(50)],
        Spans::new(),
    );
    shrinker.improvements = 1;
    shrinker.max_stall = 3;
    let mut passes = vec![ShrinkPass::new(
        "descend_to_forty",
        Box::new(|sh| {
            Box::pin(async move {
                for v in (40..50).rev() {
                    sh.consider(&[int_node(v)]).await?;
                }
                Ok(())
            })
        }),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).unwrap();
    let v = match &shrinker.current_nodes[0].value() {
        ChoiceValue::Integer(v) => i128::try_from(v).unwrap(),
        _ => unreachable!(),
    };
    assert_eq!(
        v, 40,
        "the confirmation iteration must run with the stall guard off"
    );
}

#[test]
fn the_stall_guard_yields_to_the_confirmation_sweep() {
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_clone = calls.clone();
    let mut shrinker = Shrinker::with_probe(
        Box::new(move |run: ShrinkRun<'_>| {
            calls_clone.fetch_add(1, Ordering::Relaxed);
            match run {
                ShrinkRun::Full(nodes) => (false, nodes.to_vec(), Spans::new()),
                ShrinkRun::Probe { .. } => (false, Vec::new(), Spans::new()),
            }
        }),
        vec![int_node(5)],
        Spans::new(),
    );
    shrinker.improvements = 1;
    shrinker.max_stall = 0;
    assert!(!drive_no_yield(shrinker.consider(&[int_node(0)])).unwrap());
    drive_no_yield(shrinker.probe(&[ChoiceValue::Integer(BigInt::from(0))], 8)).unwrap();
    assert_eq!(
        calls.load(Ordering::Relaxed),
        0,
        "a latched stall guard drops fast-sweep candidates without executing"
    );
    shrinker.sweep = SweepMode::Confirm;
    drive_no_yield(shrinker.consider(&[int_node(0)])).unwrap();
    drive_no_yield(shrinker.probe(&[ChoiceValue::Integer(BigInt::from(0))], 8)).unwrap();
    assert_eq!(
        calls.load(Ordering::Relaxed),
        2,
        "the confirmation sweep must execute candidates the stall guard would drop"
    );
}

#[test]
fn accept_improvement_notifies_the_probe() {
    let adopted = Arc::new(AtomicUsize::new(0));
    let mut shrinker = Shrinker::with_probe(
        Box::new(AdoptionRecorder {
            adopted: adopted.clone(),
        }),
        vec![int_node(10), int_node(10)],
        Spans::new(),
    );

    let accepted = drive_no_yield(shrinker.consider(&[int_node(5), int_node(10)])).unwrap();
    assert!(accepted);
    assert_eq!(adopted.load(Ordering::SeqCst), 1);

    let rejected = drive_no_yield(shrinker.consider(&[int_node(9), int_node(10)])).unwrap();
    assert!(!rejected, "a sort-key-larger candidate is not adopted");
    assert_eq!(
        adopted.load(Ordering::SeqCst),
        1,
        "an unadopted run must not notify the probe"
    );

    drive_no_yield(shrinker.probe(&[ChoiceValue::Integer(BigInt::from(0))], 2)).unwrap();
    assert_eq!(adopted.load(Ordering::SeqCst), 2);
}

#[test]
fn interrupted_pass_records_every_completed_execution_and_improvement() {
    let mut shrinker = Shrinker::with_probe(
        Box::new(|run: ShrinkRun<'_>| match run {
            ShrinkRun::Full(nodes) => (true, nodes.to_vec(), Spans::new()),
            _ => unreachable!(),
        }),
        vec![int_node(5); 4],
        Spans::new(),
    );
    shrinker.set_debug(|_| {});
    let mut passes = vec![ShrinkPass::new(
        "reduce",
        Box::new(|s| {
            Box::pin(async move {
                s.consider(&[int_node(4); 1]).await?;
                s.consider(&[int_node(2)]).await?;
                Err(super::super::ShrinkHalt::Stop)
            })
        }),
    )];
    assert!(drive_no_yield(shrinker.fixate_shrink_passes(&mut passes)).is_err());
    assert_eq!(
        (passes[0].calls, passes[0].shrinks, passes[0].deletions),
        (2, 2, 3)
    );
}

struct PassRecordingProbe {
    passes: Arc<Mutex<Vec<&'static str>>>,
    current: Option<&'static str>,
}

impl ShrinkProbe for PassRecordingProbe {
    fn enter_pass(
        &mut self,
        pass: &'static str,
        sweep: SweepMode,
    ) -> Option<crate::observability::shrinking::ShrinkStep> {
        self.current = Some(pass);
        Some(crate::observability::shrinking::ShrinkStep {
            pass,
            sweep,
            invocation: 0,
            candidate: 0,
            probe: false,
        })
    }

    fn leave_pass(&mut self, _previous: Option<crate::observability::shrinking::ShrinkStep>) {
        self.current = None;
    }

    fn run<'s>(&'s mut self, req: ShrinkRun<'s>) -> ProbeFuture<'s> {
        self.passes
            .lock()
            .unwrap()
            .push(self.current.unwrap_or("none"));
        let nodes = match req {
            ShrinkRun::Full(nodes) => nodes.to_vec(),
            ShrinkRun::Probe { .. } => Vec::new(),
        };
        Box::pin(core::future::ready(Ok((true, nodes, Spans::new()).into())))
    }
}

#[test]
fn removing_discarded_spans_between_passes_is_a_remove_discarded_invocation() {
    let passes: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let mut spans = Spans::new();
    spans.push(crate::native::core::Span {
        start: 1,
        end: 2,
        label: 1,
        depth: 0,
        parent: None,
        discarded: true,
    });
    let mut shrinker = Shrinker::with_probe(
        Box::new(PassRecordingProbe {
            passes: Arc::clone(&passes),
            current: None,
        }),
        vec![int_node(10), int_node(20)],
        spans,
    );
    let mut pass_list = vec![ShrinkPass::new(
        "idle",
        Box::new(|_| Box::pin(core::future::ready(Ok(())))),
    )];
    drive_no_yield(shrinker.fixate_shrink_passes(&mut pass_list)).unwrap();
    assert_eq!(*passes.lock().unwrap(), ["remove_discarded"]);
    assert_eq!(shrinker.current_nodes.len(), 1);
}

#[test]
fn the_initial_coarse_reduction_is_a_reduce_each_alternative_invocation() {
    let passes: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let mut shrinker = Shrinker::with_probe(
        Box::new(PassRecordingProbe {
            passes: Arc::clone(&passes),
            current: None,
        }),
        vec![int_node(3), int_node(20)],
        Spans::new(),
    );
    drive_no_yield(shrinker.initial_coarse_reduction()).unwrap();
    let passes = passes.lock().unwrap();
    assert!(!passes.is_empty());
    assert!(passes.iter().all(|&p| p == "reduce_each_alternative"));
}
