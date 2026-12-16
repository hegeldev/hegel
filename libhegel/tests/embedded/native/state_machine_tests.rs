use super::*;
use crate::native::core::choices::ChoiceTemplate;
use crate::native::core::{ChoiceKind, ChoiceValue, Status};
use crate::native::rng::EngineRng;
use alloc::vec;

fn machine(ntc: &mut NativeTestCase, num_rules: usize) -> NativeStateMachine {
    machine_steps(ntc, num_rules, 50)
}

fn machine_steps(
    ntc: &mut NativeTestCase,
    num_rules: usize,
    step_count: i64,
) -> NativeStateMachine {
    machine_concurrent_steps(ntc, num_rules, 1, step_count)
}

fn machine_concurrent(
    ntc: &mut NativeTestCase,
    num_rules: usize,
    concurrency: i64,
) -> NativeStateMachine {
    machine_concurrent_steps(ntc, num_rules, concurrency, 50)
}

fn machine_concurrent_steps(
    ntc: &mut NativeTestCase,
    num_rules: usize,
    concurrency: i64,
    step_count: i64,
) -> NativeStateMachine {
    build(
        ntc,
        vec![0; num_rules],
        vec![1.0; num_rules],
        Vec::new(),
        concurrency,
        concurrency,
        step_count,
    )
    .unwrap()
}

fn grouped_machine(ntc: &mut NativeTestCase, rule_groups: &[i64]) -> NativeStateMachine {
    build(
        ntc,
        rule_groups.to_vec(),
        vec![1.0; rule_groups.len()],
        Vec::new(),
        1,
        1,
        50,
    )
    .unwrap()
}

/// Declare one single-group rule per entry of `rule_groups` (weighted by
/// `rule_weights`), one invariant per entry of `invariant_always_check`,
/// and start the machine.
fn build(
    ntc: &mut NativeTestCase,
    rule_groups: Vec<i64>,
    rule_weights: Vec<f64>,
    invariant_always_check: Vec<bool>,
    min_concurrency: i64,
    max_concurrency: i64,
    step_count: i64,
) -> Result<NativeStateMachine, EngineError> {
    let memberships: Vec<Vec<i64>> = rule_groups.into_iter().map(|g| vec![g]).collect();
    build_multi(
        ntc,
        memberships,
        rule_weights,
        invariant_always_check,
        min_concurrency,
        max_concurrency,
        step_count,
    )
}

/// [`build`] with each rule's full group list.
fn build_multi(
    ntc: &mut NativeTestCase,
    memberships: Vec<Vec<i64>>,
    rule_weights: Vec<f64>,
    invariant_always_check: Vec<bool>,
    min_concurrency: i64,
    max_concurrency: i64,
    step_count: i64,
) -> Result<NativeStateMachine, EngineError> {
    let mut sm = NativeStateMachine::new(min_concurrency, max_concurrency, step_count)?;
    for (groups, weight) in memberships.iter().zip(rule_weights) {
        sm.add_rule(weight, groups)?;
    }
    for always in invariant_always_check {
        sm.add_invariant(always)?;
    }
    sm.start(ntc)?;
    Ok(sm)
}

fn replay(prefix: &[ChoiceValue], max_size: usize) -> NativeTestCase {
    NativeTestCase::for_choices_and_template(prefix, None, None, max_size, None)
}

fn simplest_after(prefix: &[ChoiceValue], max_size: usize) -> NativeTestCase {
    NativeTestCase::for_choices_and_template(
        prefix,
        None,
        Some(ChoiceTemplate::simplest(None).unwrap()),
        max_size,
        None,
    )
}

fn int(v: i64) -> ChoiceValue {
    ChoiceValue::Integer(BigInt::from(v))
}

/// A keep-going round decision. The first round's decision is forced, so a
/// prefix entry at its position is a placeholder that only keeps later
/// entries aligned.
fn go() -> ChoiceValue {
    ChoiceValue::Boolean(true)
}

/// A stop round decision: the simplest boolean.
fn stop() -> ChoiceValue {
    ChoiceValue::Boolean(false)
}

/// A keep-the-settings re-randomize decision: the simplest boolean.
fn keep() -> ChoiceValue {
    ChoiceValue::Boolean(false)
}

/// A re-randomize decision that redraws the settings.
fn rerandomize() -> ChoiceValue {
    ChoiceValue::Boolean(true)
}

/// A simplest-template test case whose prefix keeps a sequential machine
/// with every rule enabled running for `rounds` rounds: the p_disabled
/// draw, then per round the continue decision, the re-randomize decision
/// (from the second round), the rule index, and the feature-flag
/// placeholder. Draws past the prefix take the simplest value, so the
/// machine stops at the next free round decision.
fn sequential_rounds(rounds: usize, max_size: usize) -> NativeTestCase {
    let mut prefix = vec![int(0)];
    for _ in 0..rounds {
        prefix.extend([go(), keep()]);
        prefix.extend([int(0), ChoiceValue::Boolean(false)]);
    }
    simplest_after(&prefix, max_size)
}

/// The node recording the rule index chosen by the enumeration fallback:
/// forced, and in the same `[0, n-1]` domain as the rejection-sampling tries.
fn assert_forced_index_node(ntc: &NativeTestCase, pos: usize, n: i64, index: i64) {
    let node = &ntc.nodes[pos];
    assert!(node.was_forced);
    assert_eq!(node.value(), ChoiceValue::Integer(BigInt::from(index)));
    assert!(matches!(&node.kind(), ChoiceKind::Integer(k) if k.max_value() == BigInt::from(n - 1)));
}

fn count_draws_with_max(ntc: &NativeTestCase, max_value: i64) -> usize {
    ntc.nodes
        .iter()
        .filter(
            |n| matches!(&n.kind(), ChoiceKind::Integer(k) if k.max_value() == BigInt::from(max_value)),
        )
        .count()
}

#[test]
fn first_round_decision_is_a_forced_keep_going_boolean() {
    let mut ntc = replay(&[int(0), stop(), keep(), int(2)], 8);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(ntc.nodes[1].was_forced);
    assert_eq!(ntc.nodes[1].value(), ChoiceValue::Boolean(true));
}

#[test]
fn zero_p_disabled_enables_every_rule() {
    let mut ntc = replay(&[int(0), go(), keep(), int(2)], 8);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    let rule = sm.next_rule(&mut ntc, 0).unwrap();
    assert_eq!(rule, Some(2));
    assert_eq!(ntc.nodes.len(), 5);
    assert!(ntc.nodes[4].was_forced);
    assert_eq!(ntc.nodes[4].value(), ChoiceValue::Boolean(false));
    assert_eq!(ntc.spans.len(), 2);
    assert_eq!(
        ntc.spans[1usize].label,
        crate::native::draws::LABEL_FEATURE_FLAG
    );
    assert!(!ntc.spans[1usize].discarded);
}

#[test]
fn bounded_case_runs_at_most_step_count_rounds() {
    let mut ntc = sequential_rounds(6, 4096);
    let mut sm = machine_steps(&mut ntc, 2, 5);
    for _ in 0..5 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    }
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
    assert!(
        ntc.nodes.last().unwrap().was_forced,
        "the stop at the step count is forced"
    );
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn simplest_template_runs_exactly_one_round() {
    let mut ntc = simplest_after(&[], 4096);
    let mut sm = machine_steps(&mut ntc, 2, 500);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
    assert!(
        !ntc.nodes.last().unwrap().was_forced,
        "the stop is the simplest value"
    );
    assert_eq!(
        ntc.nodes.last().unwrap().value(),
        ChoiceValue::Boolean(false)
    );
    assert_eq!(ntc.nodes.len(), 6);
}

#[test]
fn bounded_case_runs_at_least_one_round_even_with_step_count_one() {
    let mut ntc = simplest_after(&[], 64);
    let mut sm = machine_steps(&mut ntc, 2, 1);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn free_stop_decision_can_halt_before_the_step_count() {
    let prefix = [
        int(254),
        go(),
        keep(),
        int(0),
        ChoiceValue::Boolean(false),
        stop(),
    ];
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn sequential_machine_hands_out_exactly_one_rule_per_round() {
    let mut ntc = sequential_rounds(2, 4096);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(sm.next_rule(&mut ntc, 0).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(sm.next_rule(&mut ntc, 0).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
}

#[test]
fn p_disabled_is_not_redrawn_while_the_settings_are_kept() {
    let mut ntc = sequential_rounds(2, 64);
    let mut sm = machine(&mut ntc, 3);
    assert_eq!(count_draws_with_max(&ntc, 254), 1);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    sm.next_rule(&mut ntc, 0).unwrap();
    sm.next_group(&mut ntc).unwrap();
    sm.next_rule(&mut ntc, 0).unwrap();
    assert_eq!(count_draws_with_max(&ntc, 254), 1);
}

#[test]
fn last_undecided_rule_is_forced_enabled() {
    let prefix = [
        int(254),
        go(),
        keep(),
        int(0),
        ChoiceValue::Boolean(true),
        int(1),
    ];
    let mut ntc = replay(&prefix, 8);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap();
    assert_eq!(rule, 1);
    assert_eq!(ntc.nodes.len(), 7);
    assert!(ntc.nodes[6].was_forced);
    assert_eq!(ntc.nodes[6].value(), ChoiceValue::Boolean(false));
}

#[test]
fn decided_flag_is_rewritten_as_forced_draw_on_later_queries() {
    let prefix = [
        int(254),
        go(),
        keep(),
        int(0),
        ChoiceValue::Boolean(false),
        go(),
        keep(),
        int(0),
    ];
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap().unwrap(), 0);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap().unwrap(), 0);
    assert_eq!(ntc.nodes.len(), 9);
    assert!(ntc.nodes[8].was_forced);
    assert_eq!(ntc.nodes[8].value(), ChoiceValue::Boolean(false));
}

#[test]
fn known_disabled_rule_is_skipped_without_redrawing_its_flag() {
    let prefix = [
        int(254),
        go(),
        keep(),
        int(1),
        ChoiceValue::Boolean(true),
        int(1),
        int(2),
        ChoiceValue::Boolean(false),
    ];
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap();
    assert_eq!(rule, 2);
    assert_eq!(ntc.nodes.len(), 8);
}

/// Two tries land on disabled rules, leaving a single candidate: the third
/// try is forced to it without consulting the prefix, and the candidate is
/// then forced enabled as the group's last undecided rule.
#[test]
fn a_single_remaining_candidate_is_drawn_forced() {
    let prefix = [
        int(254),
        go(),
        keep(),
        int(0),
        ChoiceValue::Boolean(true),
        int(1),
        ChoiceValue::Boolean(true),
    ];
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap();
    assert_eq!(rule, 2);
    assert_eq!(ntc.nodes.len(), 9);
    assert_forced_index_node(&ntc, 7, 3, 2);
    assert!(ntc.nodes[8].was_forced);
    assert_eq!(ntc.nodes[8].value(), ChoiceValue::Boolean(false));
}

/// A four-rule machine whose first two tries disable rules 0 and 1 and
/// whose third try replays an already-disabled index, burning the try:
/// the fallback then decides the flags of rules 2 and 3 (both enabled),
/// draws among them in `[0, 1]`, and records the chosen index as a forced
/// draw in the tries' `[0, n)` domain.
fn fallback_prefix() -> [ChoiceValue; 11] {
    [
        int(254),
        go(),
        keep(),
        int(0),
        ChoiceValue::Boolean(true),
        int(1),
        ChoiceValue::Boolean(true),
        int(0),
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(false),
        int(1),
    ]
}

#[test]
fn fallback_draws_among_every_enabled_remaining_candidate() {
    let mut ntc = replay(&fallback_prefix(), 16);
    let mut sm = machine(&mut ntc, 4);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap();
    assert_eq!(rule, 3);
    assert_eq!(ntc.nodes.len(), 12);
    assert!(!ntc.nodes[8].was_forced);
    assert!(!ntc.nodes[9].was_forced);
    assert!(
        matches!(&ntc.nodes[10].kind(), ChoiceKind::Integer(k) if k.max_value() == BigInt::from(1))
    );
    assert_forced_index_node(&ntc, 11, 4, 3);
}

/// Count the rules worker 0 runs until the machine finishes or re-randomizes.
fn run_until_rerandomized(
    sm: &mut NativeStateMachine,
    ntc: &mut NativeTestCase,
    counts: &mut [usize],
) {
    let p_disabled = sm.workers[0].flags.p_disabled;
    while sm.next_group(ntc).unwrap().is_some() && sm.workers[0].flags.p_disabled == p_disabled {
        while let Some(rule) = sm.next_rule(ntc, 0).unwrap() {
            counts[rule as usize] += 1;
        }
    }
}

/// With every rule enabled, selection follows the registered weights.
#[test]
fn selection_follows_the_rule_weights_among_enabled_rules() {
    let mut counts = [0usize; 2];
    for seed in 0..40 {
        let mut ntc = NativeTestCase::for_probe(&[int(0)], EngineRng::seeded(seed), 4096).unwrap();
        let mut sm = build(&mut ntc, vec![0, 0], vec![1.0, 9.0], Vec::new(), 1, 1, 200).unwrap();
        run_until_rerandomized(&mut sm, &mut ntc, &mut counts);
    }
    let total = counts[0] + counts[1];
    assert!(total >= 500, "expected many selections, got {counts:?}");
    assert!(
        counts[1] > total * 8 / 10,
        "expected the weight-9 rule to dominate, got {counts:?}"
    );
}

#[test]
fn weights_are_conditioned_on_the_enabled_rules() {
    let mut counts = [0usize; 3];
    for seed in 0..40 {
        let prefix = [int(1), go(), keep(), int(0), ChoiceValue::Boolean(true)]; // disable 100 weight rule
        let mut ntc = NativeTestCase::for_probe(&prefix, EngineRng::seeded(seed), 4096).unwrap();
        let mut sm = build(
            &mut ntc,
            vec![0, 0, 0],
            vec![100.0, 1.0, 1.0],
            Vec::new(),
            1,
            1,
            200,
        )
        .unwrap();
        run_until_rerandomized(&mut sm, &mut ntc, &mut counts);
    }
    assert_eq!(
        counts[0], 0,
        "a disabled rule is never selected: {counts:?}"
    );
    let total = counts[1] + counts[2];
    assert!(total >= 500, "expected many selections, got {counts:?}");
    assert!(
        counts[1] > total * 3 / 7 && counts[2] > total * 3 / 7,
        "expected a somewhat even split between the enabled rules, got {counts:?}"
    );
}

#[test]
fn next_group_draws_and_returns_the_current_group_when_there_are_several() {
    let prefix = [int(254), go(), keep(), int(1), int(0)];
    let mut ntc = replay(&prefix, 8);
    let mut sm = grouped_machine(&mut ntc, &[0, 0, 1]);
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(1));
    let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap();
    assert_eq!(rule, 2);
    assert_eq!(ntc.nodes.len(), 6);
    assert!(ntc.nodes[5].was_forced);
    assert_eq!(ntc.nodes[5].value(), ChoiceValue::Boolean(false));
}

#[test]
fn group_ids_are_arbitrary_and_deduplicated_by_first_appearance() {
    let prefix = [int(254), go(), keep(), int(1), int(0)];
    let mut ntc = replay(&prefix, 8);
    let mut sm = grouped_machine(&mut ntc, &[7, 7, -3]);
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(-3));
    let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap();
    assert_eq!(rule, 2);
}

#[test]
fn selection_stays_in_the_current_group() {
    for seed in 0..20 {
        let mut ntc = NativeTestCase::new_random(EngineRng::seeded(seed)).unwrap();
        let mut sm = grouped_machine(&mut ntc, &[0, 1, 0, 1, 1]);
        let mut rounds = 0;
        for _ in 0..30 {
            let Some(group) = sm.next_group(&mut ntc).unwrap() else {
                break;
            };
            let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap() as usize;
            assert_eq!([0, 1, 0, 1, 1][rule], group);
            rounds += 1;
        }
        assert!(rounds >= 1, "the first round is always forced to run");
    }
}

#[test]
fn at_least_one_rule_per_group_is_forced_enabled() {
    let prefix = [
        int(254),
        go(),
        keep(),
        int(0),
        int(0),
        ChoiceValue::Boolean(true),
        int(1),
    ];
    let mut ntc = replay(&prefix, 16);
    let mut sm = grouped_machine(&mut ntc, &[0, 0, 1]);
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(0));
    let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap();
    assert_eq!(rule, 1);
    assert_eq!(ntc.nodes.len(), 8);
    assert!(ntc.nodes[7].was_forced);
    assert_eq!(ntc.nodes[7].value(), ChoiceValue::Boolean(false));
}

#[test]
fn concurrent_workers_have_their_own_flags_and_round_budgets() {
    let prefix = [
        int(0),
        int(0),
        go(),
        keep(),
        ChoiceValue::Boolean(true),
        int(0),
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(true),
        int(0),
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(false),
        go(),
        keep(),
        ChoiceValue::Boolean(true),
        int(0),
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(true),
        int(0),
        ChoiceValue::Boolean(false),
    ];
    let mut ntc = replay(&prefix, 32);
    let mut sm = machine_concurrent(&mut ntc, 2, 2);
    assert_eq!(count_draws_with_max(&ntc, 254), 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert_eq!(sm.next_rule(&mut ntc, 1).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 1).unwrap(), None);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 1).unwrap(), Some(0));
}

#[test]
fn simplest_template_runs_no_rules() {
    let mut ntc = simplest_after(
        &[
            int(0),
            int(0),
            int(0),
            go(),
            keep(),
            stop(),
            stop(),
            stop(),
            go(),
            keep(),
        ],
        4096,
    );
    let mut sm = machine_concurrent_steps(&mut ntc, 2, 3, 2);
    for _ in 0..2 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
        for worker in 0..3 {
            assert_eq!(sm.next_rule(&mut ntc, worker).unwrap(), None);
        }
    }
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn concurrent_worker_continue_decision_is_a_recorded_hazard_boolean() {
    let prefix = [
        int(0),
        int(0),
        go(),
        keep(),
        ChoiceValue::Boolean(true),
        int(0),
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(true),
        int(0),
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(false),
    ];
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine_concurrent(&mut ntc, 2, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert!(
        !ntc.nodes[4].was_forced,
        "the first continue is a free draw: a worker can run zero rules"
    );
    assert_eq!(ntc.nodes[4].value(), ChoiceValue::Boolean(true));
    assert!(
        !ntc.nodes[7].was_forced,
        "mid-round continues are free draws"
    );
    assert_eq!(ntc.nodes[7].value(), ChoiceValue::Boolean(true));
    assert!(!ntc.nodes[10].was_forced, "the stop is the simplest value");
    assert_eq!(ntc.nodes[10].value(), ChoiceValue::Boolean(false));
}

#[test]
fn concurrent_rounds_stop_at_the_step_count() {
    let mut ntc = simplest_after(
        &[
            int(0),
            int(0),
            int(0),
            go(),
            keep(),
            go(),
            keep(),
            go(),
            keep(),
            go(),
            keep(),
        ],
        4096,
    );
    let mut sm = machine_concurrent_steps(&mut ntc, 2, 3, 4);
    for _ in 0..4 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
    }
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn concurrent_rejections_refund_the_worker_round_budget() {
    let mut ntc = simplest_after(
        &[int(0), int(0), go(), keep(), ChoiceValue::Boolean(true)],
        4096,
    );
    let mut sm = machine_concurrent(&mut ntc, 2, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    for _ in 0..10 {
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
        sm.rule_rejected(0).unwrap();
    }
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
}

#[test]
fn concurrent_worker_attempts_are_capped_per_round() {
    let mut ntc = simplest_after(
        &[int(0), int(0), go(), keep(), ChoiceValue::Boolean(true)],
        4096,
    );
    let mut sm = machine_concurrent(&mut ntc, 2, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    for _ in 0..(MAX_ROUND_RULES * ATTEMPT_MULTIPLIER) {
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
        sm.rule_rejected(0).unwrap();
    }
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
}

#[test]
fn rejected_rounds_do_not_count_toward_the_round_budget() {
    let mut ntc = sequential_rounds(9, 4096);
    let mut sm = machine_steps(&mut ntc, 2, 3);
    for _ in 0..5 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
        sm.rule_rejected(0).unwrap();
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    }
    for _ in 0..3 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    }
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn round_attempts_stop_at_ten_times_the_step_count_once_a_round_has_succeeded() {
    let mut ntc = sequential_rounds(21, 4096);
    let mut sm = machine_steps(&mut ntc, 2, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    for _ in 0..19 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
        sm.rule_rejected(0).unwrap();
    }
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn a_machine_with_no_successful_rounds_gets_a_thousand_attempts() {
    let mut ntc = sequential_rounds(1001, 16384);
    let mut sm = machine_steps(&mut ntc, 2, 2);
    for _ in 0..1000 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
        sm.rule_rejected(0).unwrap();
    }
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn rule_rejected_without_an_outstanding_rule_is_an_error() {
    let mut ntc = sequential_rounds(2, 64);
    let mut sm = machine_steps(&mut ntc, 2, 5);
    assert!(matches!(
        sm.rule_rejected(0),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    sm.rule_rejected(0).unwrap();
    assert!(matches!(
        sm.rule_rejected(0),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    sm.rule_rejected(0).unwrap();
}

#[test]
fn rule_rejected_for_an_out_of_range_worker_is_an_error() {
    let mut ntc = simplest_after(
        &[int(0), int(0), go(), keep(), ChoiceValue::Boolean(true)],
        64,
    );
    let mut sm = machine_concurrent(&mut ntc, 2, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert!(matches!(
        sm.rule_rejected(2),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.rule_rejected(-1),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn a_rule_outstanding_at_the_join_point_is_not_rejectable_next_round() {
    let mut ntc = sequential_rounds(2, 64);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.rule_rejected(0),
        Err(EngineError::InvalidArgument(_))
    ));
}

/// A one-rule machine declared but not started.
fn unstarted(min_concurrency: i64, max_concurrency: i64) -> NativeStateMachine {
    let mut sm = NativeStateMachine::new(min_concurrency, max_concurrency, 50).unwrap();
    sm.add_rule(1.0, &[0]).unwrap();
    sm
}

#[test]
fn fixed_concurrency_bounds_consume_no_entropy() {
    let mut ntc = replay(&[int(0), int(0), int(0)], 8);
    let mut sm = unstarted(3, 3);
    assert_eq!(sm.start(&mut ntc).unwrap(), 3);
    assert_eq!(sm.concurrency(), 3);
    assert_eq!(ntc.nodes.len(), 3);
}

#[test]
fn concurrency_draw_is_max_when_the_weighted_choice_hits() {
    let prefix = [ChoiceValue::Boolean(true), int(0), int(0), int(0), int(0)];
    let mut ntc = replay(&prefix, 8);
    let mut sm = unstarted(1, 4);
    assert_eq!(sm.start(&mut ntc).unwrap(), 4);
    assert_eq!(sm.concurrency(), 4);
    assert_eq!(
        ntc.spans[0usize].label,
        crate::native::draws::LABEL_CONCURRENCY
    );
}

#[test]
fn concurrency_draw_falls_back_to_a_uniform_level() {
    let prefix = [ChoiceValue::Boolean(false), int(2)];
    let mut ntc = simplest_after(&prefix, 16);
    let mut sm = unstarted(1, 4);
    assert_eq!(sm.start(&mut ntc).unwrap(), 4, "every worker is spawned");
    assert_eq!(sm.concurrency(), 2);
    let active: Vec<bool> = sm.workers.iter().map(|w| w.active).collect();
    assert_eq!(
        active,
        [true, true, false, false],
        "the simplest active set is the first workers"
    );
}

#[test]
fn drawn_concurrency_respects_bounds() {
    for seed in 0..20 {
        let mut ntc = NativeTestCase::new_random(EngineRng::seeded(seed)).unwrap();
        let mut sm = unstarted(2, 5);
        assert_eq!(sm.start(&mut ntc).unwrap(), 5);
        assert!((2..=5).contains(&sm.concurrency()));
    }
}

#[test]
fn overrun_while_drawing_the_concurrency_level_propagates() {
    let mut ntc = replay(&[], 0);
    let mut sm = unstarted(1, 4);
    assert!(matches!(sm.start(&mut ntc), Err(EngineError::Overrun)));
}

#[test]
fn nothing_is_drawn_before_start() {
    let ntc = replay(&[], 0);
    let mut sm = NativeStateMachine::new(1, 4, 50).unwrap();
    sm.add_rule(1.0, &[0, 1]).unwrap();
    sm.add_rule(2.0, &[1]).unwrap();
    sm.add_invariant(true).unwrap();
    assert_eq!(ntc.nodes.len(), 0);
    assert_eq!(sm.rule_count(), 2);
}

#[test]
fn rules_cannot_be_added_after_start() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    let mut sm = unstarted(1, 1);
    sm.start(&mut ntc).unwrap();
    assert!(matches!(
        sm.add_rule(1.0, &[0]),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.add_invariant(false),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.start(&mut ntc),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn the_machine_cannot_be_driven_before_start() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    let mut sm = NativeStateMachine::new(1, 1, 50).unwrap();
    sm.add_rule(1.0, &[0]).unwrap();
    sm.add_invariant(false).unwrap();
    assert!(matches!(
        sm.next_group(&mut ntc),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.rule_rejected(0),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.should_check_invariant(&mut ntc, 0),
        Err(EngineError::InvalidArgument(_))
    ));
    assert_eq!(ntc.nodes.len(), 0);
}

#[test]
fn a_rule_in_several_groups_is_handed_out_in_each() {
    let memberships = vec![vec![0], vec![0, 1], vec![1]];
    let mut seen = [[false; 2]; 3];
    for seed in 0..40 {
        let mut ntc = NativeTestCase::new_random(EngineRng::seeded(seed)).unwrap();
        let mut sm = build_multi(
            &mut ntc,
            memberships.clone(),
            vec![1.0; 3],
            Vec::new(),
            1,
            1,
            50,
        )
        .unwrap();
        for _ in 0..30 {
            let Some(group) = sm.next_group(&mut ntc).unwrap() else {
                break;
            };
            let rule = sm.next_rule(&mut ntc, 0).unwrap().unwrap() as usize;
            assert!(
                memberships[rule].contains(&group),
                "rule {rule} in group {group}"
            );
            seen[rule][group as usize] = true;
        }
    }
    assert_eq!(seen, [[true, false], [true, true], [false, true]]);
}

/// Rules 0 `{0, 1}`, 1 `{0, 2}`, 2 `{2}`, 3 `{1}`. A round of group 2
/// disables rule 1, which leaves rule 0 the last candidate of group 0 even
/// though no round of group 0 has run. Rule 0 is then queried during a
/// round of group 1, where rule 3 is still undecided — and is forced
/// enabled anyway, because group 0 would otherwise be left without a
/// rule.
#[test]
fn a_rules_last_candidate_status_in_any_of_its_groups_forces_it_enabled() {
    let prefix = [
        int(254),
        go(),
        keep(),
        int(2),
        int(0),
        ChoiceValue::Boolean(true),
        int(1),
        ChoiceValue::Boolean(false),
        go(),
        keep(),
        int(1),
        int(0),
        ChoiceValue::Boolean(false),
    ];
    let mut ntc = replay(&prefix, 16);
    let mut sm = build_multi(
        &mut ntc,
        vec![vec![0, 1], vec![0, 2], vec![2], vec![1]],
        vec![1.0; 4],
        Vec::new(),
        1,
        1,
        50,
    )
    .unwrap();
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(2));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(2));
    assert_eq!(ntc.nodes.len(), 8);
    assert!(ntc.nodes[7].was_forced);
    assert_eq!(ntc.nodes[7].value(), ChoiceValue::Boolean(false));
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(1));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(ntc.nodes.len(), 13);
    assert!(ntc.nodes[12].was_forced);
    assert_eq!(ntc.nodes[12].value(), ChoiceValue::Boolean(false));
}

/// Enabling a rule satisfies the guarantee of every group it belongs to:
/// once rule 1 (in both groups) is enabled, rule 0 and rule 2 are free to
/// be disabled.
#[test]
fn an_enabled_rule_releases_every_group_it_belongs_to() {
    let prefix = [
        int(254),
        go(),
        keep(),
        int(1),
        int(0),
        ChoiceValue::Boolean(false),
        go(),
        keep(),
        int(0),
        int(0),
        ChoiceValue::Boolean(true),
        int(1),
    ];
    let mut ntc = replay(&prefix, 16);
    let mut sm = build_multi(
        &mut ntc,
        vec![vec![0], vec![0, 1], vec![1]],
        vec![1.0; 3],
        Vec::new(),
        1,
        1,
        50,
    )
    .unwrap();
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(1));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(1));
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(1));
    assert_eq!(ntc.nodes.len(), 13);
    assert!(!ntc.nodes[10].was_forced, "rule 0 was free to be disabled");
    assert!(ntc.nodes[12].was_forced, "rule 1 is already decided");
}

#[test]
fn next_rule_before_next_group_is_an_invalid_argument() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    let mut sm = machine(&mut ntc, 2);
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn out_of_range_worker_index_is_an_invalid_argument() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    let mut sm = machine_concurrent(&mut ntc, 2, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.next_rule(&mut ntc, 2),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.next_rule(&mut ntc, -1),
        Err(EngineError::InvalidArgument(_))
    ));
}

fn try_machine(
    ntc: &mut NativeTestCase,
    num_rules: usize,
) -> Result<NativeStateMachine, EngineError> {
    build(
        ntc,
        vec![0; num_rules],
        vec![1.0; num_rules],
        Vec::new(),
        1,
        1,
        50,
    )
}

#[test]
fn overrun_while_drawing_p_disabled_at_creation_propagates() {
    let mut ntc = replay(&[], 0);
    assert!(matches!(
        try_machine(&mut ntc, 2),
        Err(EngineError::Overrun)
    ));
}

#[test]
fn overrun_while_drawing_the_round_decision_propagates() {
    let mut ntc = replay(&[int(0)], 1);
    let mut sm = machine(&mut ntc, 2);
    assert!(matches!(sm.next_group(&mut ntc), Err(EngineError::Overrun)));
}

#[test]
fn overrun_while_drawing_a_try_index_propagates() {
    let mut ntc = replay(&[int(0), go(), keep()], 2);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::Overrun)
    ));
}

#[test]
fn overrun_while_drawing_a_group_index_propagates() {
    let prefix = [int(254), go(), keep()];
    let mut ntc = replay(&prefix, 2);
    let mut sm = grouped_machine(&mut ntc, &[0, 1]);
    assert!(matches!(sm.next_group(&mut ntc), Err(EngineError::Overrun)));
}

#[test]
fn overrun_while_drawing_the_fallback_index_propagates() {
    let mut ntc = replay(&fallback_prefix(), 9);
    let mut sm = machine(&mut ntc, 4);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::Overrun)
    ));
}

#[test]
fn overrun_while_recording_the_fallback_forced_index_propagates() {
    let mut ntc = replay(&fallback_prefix(), 10);
    let mut sm = machine(&mut ntc, 4);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::Overrun)
    ));
}

#[test]
fn overrun_inside_is_enabled_leaves_the_span_open_until_freeze() {
    let mut ntc = replay(&[int(254), go(), keep(), int(0)], 4);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::Overrun)
    ));
    assert_eq!(ntc.status(), Some(Status::EarlyStop));
    ntc.freeze();
    assert_eq!(ntc.spans.len(), 2);
    assert_eq!(
        ntc.spans[1usize].label,
        crate::native::draws::LABEL_FEATURE_FLAG
    );
    assert_eq!(ntc.spans[1usize].start, 4);
    assert_eq!(ntc.spans[1usize].end, 4);
}

#[test]
fn all_selected_rules_are_in_range() {
    for seed in 0..20 {
        let mut ntc = NativeTestCase::new_random(EngineRng::seeded(seed)).unwrap();
        let mut sm = machine(&mut ntc, 5);
        let mut rounds = 0;
        for _ in 0..30 {
            if sm.next_group(&mut ntc).unwrap().is_none() {
                break;
            }
            assert!(sm.next_rule(&mut ntc, 0).unwrap().unwrap() < 5);
            rounds += 1;
        }
        assert!(rounds >= 1, "the first round is always forced to run");
    }
}

#[test]
fn simplest_template_always_selects_rule_zero() {
    let mut ntc = sequential_rounds(5, 64);
    let mut sm = machine(&mut ntc, 3);
    for _ in 0..5 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
        assert_eq!(sm.next_rule(&mut ntc, 0).unwrap().unwrap(), 0);
    }
}

#[test]
#[should_panic(expected = "Stateful testing: there must be at least one rule")]
fn no_rules_is_error() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    try_machine(&mut ntc, 0).unwrap();
}

#[test]
#[should_panic(expected = "Stateful testing: concurrency bounds must satisfy 1 <= min <= max")]
fn zero_min_concurrency_is_error() {
    NativeStateMachine::new(0, 1, 50).unwrap();
}

#[test]
#[should_panic(expected = "Stateful testing: concurrency bounds must satisfy 1 <= min <= max")]
fn inverted_concurrency_bounds_is_error() {
    NativeStateMachine::new(2, 1, 50).unwrap();
}

#[test]
#[should_panic(expected = "Stateful testing: step count must be at least 1")]
fn zero_step_count_is_error() {
    NativeStateMachine::new(1, 1, 0).unwrap();
}

#[test]
#[should_panic(expected = "Stateful testing: rule weights must be finite and positive")]
fn non_positive_rule_weight_is_error() {
    unstarted(1, 1).add_rule(0.0, &[0]).unwrap();
}

#[test]
#[should_panic(expected = "Stateful testing: a rule must belong to at least one group")]
fn a_rule_without_groups_is_error() {
    unstarted(1, 1).add_rule(1.0, &[]).unwrap();
}

#[test]
#[should_panic(expected = "Stateful testing: a rule's groups must be distinct")]
fn a_rule_with_a_repeated_group_is_error() {
    unstarted(1, 1).add_rule(1.0, &[3, 1, 3]).unwrap();
}

#[test]
fn rule_weights_are_kept_in_registration_order() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    let sm = build(
        &mut ntc,
        vec![0, 1, 0],
        vec![3.0, 0.5, 1.0],
        Vec::new(),
        1,
        1,
        50,
    )
    .unwrap();
    assert_eq!(sm.rule_weights, vec![3.0, 0.5, 1.0]);
}

#[test]
fn should_check_invariant_rejects_out_of_range_indices() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    let mut sm = build(&mut ntc, vec![0], vec![1.0], vec![false, false], 1, 1, 50).unwrap();
    assert!(matches!(
        sm.should_check_invariant(&mut ntc, 2),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.should_check_invariant(&mut ntc, -1),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn should_check_invariant_is_always_true_at_step_count_one() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    let mut sm = build(&mut ntc, vec![0], vec![1.0], vec![false], 1, 1, 1).unwrap();
    for _ in 0..10 {
        assert!(sm.should_check_invariant(&mut ntc, 0).unwrap());
    }
}

#[test]
fn should_check_invariant_samples_at_expected_rates() {
    const SEED_COUNT: u64 = 20;
    const DRAWS_PER_SEED: u64 = 200;
    const TOLERANCE: f64 = 0.004;

    for (step_count, expected_rate) in [(50, 0.02), (100, 0.01), (1_000, 0.01)] {
        let mut checks = 0;
        for seed in 0..SEED_COUNT {
            let mut ntc = NativeTestCase::new_random(EngineRng::seeded(seed)).unwrap();
            let mut sm =
                build(&mut ntc, vec![0], vec![1.0], vec![false], 1, 1, step_count).unwrap();
            for _ in 0..DRAWS_PER_SEED {
                checks += u64::from(sm.should_check_invariant(&mut ntc, 0).unwrap());
            }
        }

        let observed_rate = checks as f64 / (SEED_COUNT * DRAWS_PER_SEED) as f64;
        assert!(
            (observed_rate - expected_rate).abs() <= TOLERANCE,
            "expected a sampling rate near {expected_rate} at {step_count} steps, got {observed_rate}"
        );
    }
}

#[test]
fn always_check_invariants_are_checked_without_consuming_entropy() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    let mut sm = build(&mut ntc, vec![0], vec![1.0], vec![true, false], 1, 1, 50).unwrap();
    let nodes_before = ntc.nodes.len();
    for _ in 0..20 {
        assert!(sm.should_check_invariant(&mut ntc, 0).unwrap());
    }
    assert_eq!(ntc.nodes.len(), nodes_before);
    sm.should_check_invariant(&mut ntc, 1).unwrap();
    assert_eq!(ntc.nodes.len(), nodes_before + 1);
}

/// Three workers starting at level 2 (workers 2 and 0) with every rule
/// enabled, then a first round, then a second round that re-randomizes to
/// level 3 with every worker's disabling probability at 254.
fn rerandomizing_prefix() -> Vec<ChoiceValue> {
    vec![
        ChoiceValue::Boolean(false),
        int(2),
        int(2),
        int(0),
        int(0),
        int(0),
        int(0),
        go(),
        keep(),
        go(),
        rerandomize(),
        ChoiceValue::Boolean(true),
        int(254),
        int(254),
        int(254),
    ]
}

fn rerandomizing_machine(ntc: &mut NativeTestCase) -> NativeStateMachine {
    build(ntc, vec![0, 0], vec![1.0, 1.0], Vec::new(), 1, 3, 50).unwrap()
}

#[test]
fn a_round_can_rerandomize_the_concurrency_level_and_every_workers_flags() {
    let mut ntc = replay(&rerandomizing_prefix(), 16);
    let mut sm = rerandomizing_machine(&mut ntc);
    assert_eq!(sm.concurrency(), 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(
        ntc.nodes.len(),
        9,
        "the first round makes a re-randomize decision too"
    );
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(ntc.nodes.len(), 15);
    assert_eq!(sm.concurrency(), 3);
    for worker in &sm.workers {
        assert_eq!(worker.flags.p_disabled, 254.0 / 255.0);
        assert!(worker.active);
    }
    assert!(
        ntc.spans
            .iter()
            .any(|span| span.label == crate::native::draws::LABEL_RERANDOMIZE && span.start == 10)
    );
    assert_eq!(
        ntc.generation_parameters(),
        crate::native::core::GenerationParameters::default(),
        "a replay without an RNG has no value weights to redraw"
    );
}

#[test]
fn rerandomizing_redraws_the_value_weights() {
    let mut ntc =
        NativeTestCase::for_probe(&rerandomizing_prefix(), EngineRng::seeded(0), 64).unwrap();
    let mut sm = rerandomizing_machine(&mut ntc);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    let before = ntc.generation_parameters();
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_ne!(ntc.generation_parameters(), before);
}

#[test]
fn a_worker_outside_the_active_set_sits_the_round_out_without_drawing() {
    let mut ntc = replay(&rerandomizing_prefix(), 16);
    let mut sm = rerandomizing_machine(&mut ntc);
    let active: Vec<bool> = sm.workers.iter().map(|w| w.active).collect();
    assert_eq!(active, [true, false, true]);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    let nodes = ntc.nodes.len();
    assert_eq!(sm.next_rule(&mut ntc, 1).unwrap(), None);
    assert_eq!(ntc.nodes.len(), nodes);
    assert!(matches!(
        sm.rule_rejected(1),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(sm.next_rule(&mut ntc, 2).unwrap().is_some());
}

fn hooked_machine(hooks: &[&str], lifecycle: crate::antithesis::Lifecycle) -> NativeStateMachine {
    let mut sm = NativeStateMachine::new(1, 1, 50).unwrap();
    sm.set_lifecycle(lifecycle);
    sm.add_rule(1.0, &[0]).unwrap();
    for hook in hooks {
        sm.add_hook(hook).unwrap();
    }
    sm
}

fn lifecycle(
    output_dir: Option<&std::path::Path>,
    fault_control: Option<&std::path::Path>,
    rollouts_dir: &std::path::Path,
) -> crate::antithesis::Lifecycle {
    let output_dir = output_dir.map(|dir| dir.to_str().unwrap().to_string());
    let fault_control = fault_control.map(|program| program.to_str().unwrap().to_string());
    let env = move |name: &str| match name {
        "ANTITHESIS_OUTPUT_DIR" => output_dir.clone(),
        "ANTITHESIS_FAULT_CONTROL" => fault_control.clone(),
        _ => None,
    };
    crate::antithesis::Lifecycle::from_env(
        env,
        rollouts_dir.to_str().unwrap(),
        alloc::sync::Arc::new(crate::antithesis::Rollouts::default()),
    )
}

fn outside_antithesis() -> crate::antithesis::Lifecycle {
    lifecycle(None, None, std::path::Path::new("/unused"))
}

/// A fault-control program in `dir` that logs each flag it is run with to
/// the returned log file. A child shell writes it, so no sibling test's
/// fork can hold it open for writing when it runs.
fn fault_control_program(dir: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let program = dir.join("fault-control");
    let log = dir.join("faults.log");
    let script = format!("#!/bin/sh\nprintf '%s\\n' \"$1\" >> {}", log.display());
    let write = "printf '%s\\n' \"$2\" > \"$1\" && chmod 755 \"$1\"";
    let args = ["-c", write, "sh", program.to_str().unwrap(), &script];
    assert_eq!(crate::sys::process::run("/bin/sh", &args).unwrap(), 0);
    (program, log)
}

fn read_or_empty(path: &std::path::Path) -> std::string::String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Touch `dir/new` once `dir/../output/sdk.jsonl` reports setup complete,
/// as Antithesis starts the first rollout after the snapshot.
fn start_rollout_after_setup_complete(
    sdk_file: std::path::PathBuf,
    rollout_file: std::path::PathBuf,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !read_or_empty(&sdk_file).contains("antithesis_setup") {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::fs::write(&rollout_file, b"").unwrap();
    })
}

#[test]
fn hooks_are_handed_out_run_setup_first_then_timeline_setup() {
    let mut sm = hooked_machine(
        &[
            "antithesis:timeline:setup",
            "antithesis:run:setup",
            "antithesis:timeline:setup",
            "antithesis:run:setup",
        ],
        outside_antithesis(),
    );
    let mut order = Vec::new();
    while let Some(index) = sm.next_hook().unwrap() {
        order.push(index);
    }
    assert_eq!(order, [1, 3, 0, 2]);
    assert_eq!(sm.next_hook().unwrap(), None);
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    assert_eq!(sm.start(&mut ntc).unwrap(), 1);
}

#[test]
fn a_machine_without_hooks_has_none_to_hand_out() {
    let mut sm = hooked_machine(&[], outside_antithesis());
    assert_eq!(sm.next_hook().unwrap(), None);
}

#[test]
fn an_unknown_hook_name_is_rejected_with_the_known_names() {
    let mut sm = hooked_machine(&[], outside_antithesis());
    let Err(EngineError::InvalidArgument(message)) = sm.add_hook("antithesis:run:setpu") else {
        panic!("an unknown hook name was accepted");
    };
    assert!(message.contains("\"antithesis:run:setpu\""));
    assert!(message.contains("antithesis:run:setup, antithesis:timeline:setup"));
}

#[test]
fn hooks_cannot_be_added_once_they_have_begun_to_run() {
    let mut sm = hooked_machine(&["antithesis:run:setup"], outside_antithesis());
    sm.next_hook().unwrap();
    assert!(matches!(
        sm.add_hook("antithesis:run:setup"),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn a_machine_with_hooks_cannot_start_before_they_have_run() {
    let mut sm = hooked_machine(&["antithesis:run:setup"], outside_antithesis());
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    assert!(matches!(
        sm.start(&mut ntc),
        Err(EngineError::InvalidArgument(_))
    ));
    assert_eq!(sm.next_hook().unwrap(), Some(0));
    assert!(matches!(
        sm.start(&mut ntc),
        Err(EngineError::InvalidArgument(_))
    ));
    assert_eq!(sm.next_hook().unwrap(), None);
    sm.start(&mut ntc).unwrap();
    assert!(matches!(
        sm.next_hook(),
        Err(EngineError::InvalidArgument(_))
    ));
    assert!(matches!(
        sm.add_hook("antithesis:run:setup"),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn faults_are_paused_while_each_timeline_setup_hook_runs() {
    let dir = tempfile::TempDir::new().unwrap();
    let (program, log) = fault_control_program(dir.path());
    let mut sm = hooked_machine(
        &[
            "antithesis:timeline:setup",
            "antithesis:run:setup",
            "antithesis:timeline:setup",
        ],
        lifecycle(None, Some(&program), std::path::Path::new("/unused")),
    );
    assert_eq!(sm.next_hook().unwrap(), Some(1));
    assert_eq!(read_or_empty(&log), "");
    assert_eq!(sm.next_hook().unwrap(), Some(0));
    assert_eq!(read_or_empty(&log), "--pause\n");
    assert_eq!(sm.next_hook().unwrap(), Some(2));
    assert_eq!(read_or_empty(&log), "--pause\n--unpause\n--pause\n");
    assert_eq!(sm.next_hook().unwrap(), None);
    assert_eq!(
        read_or_empty(&log),
        "--pause\n--unpause\n--pause\n--unpause\n"
    );
}

#[test]
fn dropping_the_machine_during_a_timeline_setup_hook_unpauses_faults() {
    let dir = tempfile::TempDir::new().unwrap();
    let (program, log) = fault_control_program(dir.path());
    let mut sm = hooked_machine(
        &["antithesis:timeline:setup"],
        lifecycle(None, Some(&program), std::path::Path::new("/unused")),
    );
    assert_eq!(sm.next_hook().unwrap(), Some(0));
    drop(sm);
    assert_eq!(read_or_empty(&log), "--pause\n--unpause\n");
}

#[test]
fn a_failing_fault_control_program_fails_the_hook() {
    let dir = tempfile::TempDir::new().unwrap();
    let program = dir.path().join("fault-control");
    std::fs::write(&program, b"").unwrap();
    let mut sm = hooked_machine(
        &["antithesis:timeline:setup"],
        lifecycle(None, Some(&program), std::path::Path::new("/unused")),
    );
    assert!(matches!(
        sm.next_hook(),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[test]
fn timeline_setup_hooks_need_rollouts_inside_antithesis() {
    let output = tempfile::TempDir::new().unwrap();
    let mut sm = hooked_machine(
        &["antithesis:timeline:setup"],
        lifecycle(
            Some(output.path()),
            None,
            std::path::Path::new("/no/such/rollouts/dir/for/hegel/tests"),
        ),
    );
    let Err(EngineError::InvalidArgument(message)) = sm.next_hook() else {
        panic!("timeline setup hooks ran without rollouts");
    };
    assert!(message.starts_with("This version of Hegel requires a newer version of Antithesis"));
}

#[test]
fn an_unwritable_sdk_file_fails_the_hooks() {
    let rollouts = tempfile::TempDir::new().unwrap();
    let mut sm = hooked_machine(
        &["antithesis:run:setup"],
        lifecycle(
            Some(std::path::Path::new("/no/such/output/dir/for/hegel/tests")),
            None,
            rollouts.path(),
        ),
    );
    assert_eq!(sm.next_hook().unwrap(), Some(0));
    assert!(matches!(
        sm.next_hook(),
        Err(EngineError::InvalidArgument(_))
    ));
}

#[cfg(target_os = "linux")]
#[test]
fn inside_antithesis_timeline_setup_waits_for_the_first_rollout() {
    let output = tempfile::TempDir::new().unwrap();
    let rollouts = tempfile::TempDir::new().unwrap();
    let mut sm = hooked_machine(
        &["antithesis:run:setup", "antithesis:timeline:setup"],
        lifecycle(Some(output.path()), None, rollouts.path()),
    );
    let sdk_file = output.path().join("sdk.jsonl");
    assert_eq!(sm.next_hook().unwrap(), Some(0));
    assert_eq!(read_or_empty(&sdk_file), "");
    let antithesis =
        start_rollout_after_setup_complete(sdk_file.clone(), rollouts.path().join("new"));
    assert_eq!(sm.next_hook().unwrap(), Some(1));
    antithesis.join().unwrap();
    assert_eq!(
        read_or_empty(&sdk_file),
        "{\"antithesis_setup\":{\"status\":\"complete\",\"details\":null}}\n"
    );
    assert_eq!(sm.next_hook().unwrap(), None);
}

/// The probability of every boolean draw recorded inside a re-randomize
/// span.
fn rerandomize_probabilities(ntc: &NativeTestCase) -> Vec<f64> {
    ntc.spans
        .iter()
        .filter(|span| span.label == crate::native::draws::LABEL_RERANDOMIZE)
        .filter_map(|span| match &ntc.nodes[span.start].data {
            crate::native::core::choices::ChoiceData::Boolean(choice, _) => Some(choice.p),
            _ => None,
        })
        .collect()
}

#[cfg(target_os = "linux")]
#[test]
fn the_round_after_a_new_rollout_rerandomizes_with_probability_one_half() {
    let output = tempfile::TempDir::new().unwrap();
    let rollouts = tempfile::TempDir::new().unwrap();
    let rollout_file = rollouts.path().join("new");
    let mut sm = hooked_machine(
        &["antithesis:run:setup"],
        lifecycle(Some(output.path()), None, rollouts.path()),
    );
    assert_eq!(sm.next_hook().unwrap(), Some(0));
    let antithesis =
        start_rollout_after_setup_complete(output.path().join("sdk.jsonl"), rollout_file.clone());
    assert_eq!(sm.next_hook().unwrap(), None);
    antithesis.join().unwrap();

    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(0)).unwrap();
    sm.start(&mut ntc).unwrap();
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    std::fs::write(&rollout_file, b"").unwrap();
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(
        rerandomize_probabilities(&ntc),
        [1.0 / 50.0, 0.5, 1.0 / 50.0]
    );
}
