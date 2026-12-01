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

fn boolean(v: bool) -> ChoiceValue {
    ChoiceValue::Boolean(v)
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

/// One worker's feature-flag block: the raw disabling probability, then
/// one flag per rule, `true` disabling the rule. At `p_raw` 0 the flags
/// are forced, so their entries are placeholders.
fn flags(p_raw: i64, disabled: &[bool]) -> Vec<ChoiceValue> {
    let mut block = vec![int(p_raw)];
    block.extend(disabled.iter().map(|&d| boolean(d)));
    block
}

/// A feature-flag block enabling every one of `num_rules` rules without
/// consuming entropy.
fn all_enabled(num_rules: usize) -> Vec<ChoiceValue> {
    flags(0, &vec![false; num_rules])
}

/// A simplest-template test case whose prefix keeps a sequential machine
/// of `num_rules` rules with every rule enabled running for `rounds`
/// rounds: the flag block, then per round the continue decision, the
/// re-randomize decision and the rule index. Draws past the prefix take
/// the simplest value, so the machine stops at the next free round
/// decision.
fn sequential_rounds(num_rules: usize, rounds: usize, max_size: usize) -> NativeTestCase {
    let mut prefix = all_enabled(num_rules);
    for _ in 0..rounds {
        prefix.extend([go(), keep(), int(0)]);
    }
    simplest_after(&prefix, max_size)
}

/// The node recording an index chosen by the replay fallback: forced, and
/// in the same `[0, n-1]` domain as the first draw.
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

fn disabled_flags(sm: &NativeStateMachine, worker: usize) -> Vec<bool> {
    sm.workers[worker].flags.is_disabled.clone()
}

#[test]
fn first_round_decision_is_a_forced_keep_going_boolean() {
    let mut prefix = all_enabled(3);
    prefix.extend([stop(), keep(), int(2)]);
    let mut ntc = replay(&prefix, 8);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(ntc.nodes[4].was_forced);
    assert_eq!(ntc.nodes[4].value(), ChoiceValue::Boolean(true));
}

#[test]
fn zero_p_disabled_enables_every_rule_without_entropy() {
    let mut prefix = all_enabled(3);
    prefix.extend([go(), keep(), int(2)]);
    let mut ntc = replay(&prefix, 8);
    let mut sm = machine(&mut ntc, 3);
    assert_eq!(disabled_flags(&sm, 0), [false, false, false]);
    for pos in 1..4 {
        assert!(ntc.nodes[pos].was_forced);
        assert_eq!(ntc.nodes[pos].value(), ChoiceValue::Boolean(false));
    }
    assert_eq!(ntc.spans.len(), 1);
    assert_eq!(
        ntc.spans[0usize].label,
        crate::native::draws::LABEL_FEATURE_FLAG
    );
    assert_eq!(ntc.spans[0usize].start, 0);
    assert_eq!(ntc.spans[0usize].end, 4);
    assert!(!ntc.spans[0usize].discarded);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(2));
    assert_eq!(ntc.nodes.len(), 7);
    assert!(!ntc.nodes[6].was_forced);
}

#[test]
fn the_simplest_flags_enable_every_rule() {
    let mut ntc = simplest_after(&[], 64);
    let sm = machine(&mut ntc, 3);
    assert_eq!(disabled_flags(&sm, 0), [false, false, false]);
    assert_eq!(ntc.nodes.len(), 4);
}

#[test]
fn flags_at_a_positive_disabling_probability_are_free_draws() {
    let mut ntc = replay(&flags(254, &[true, false, true]), 8);
    let sm = machine(&mut ntc, 3);
    assert_eq!(disabled_flags(&sm, 0), [true, false, true]);
    assert_eq!(ntc.nodes.len(), 4);
    for pos in 1..4 {
        assert!(!ntc.nodes[pos].was_forced);
    }
}

#[test]
fn a_block_disabling_every_rule_is_discarded_and_redrawn() {
    let mut prefix = flags(254, &[true, true]);
    prefix.extend(flags(200, &[true, true]));
    prefix.extend(flags(100, &[false, true]));
    prefix.extend([go(), keep()]);
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine(&mut ntc, 2);
    assert_eq!(disabled_flags(&sm, 0), [false, true]);
    assert_eq!(ntc.nodes.len(), 9);
    assert_eq!(count_draws_with_max(&ntc, 254), 3);
    assert_eq!(ntc.spans.len(), 3);
    for (i, discarded) in [true, true, false].into_iter().enumerate() {
        let span = &ntc.spans[i];
        assert_eq!(span.label, crate::native::draws::LABEL_FEATURE_FLAG);
        assert_eq!(span.start, 3 * i);
        assert_eq!(span.end, 3 * i + 3);
        assert_eq!(span.discarded, discarded);
    }
    assert!(ntc.has_discards);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(ntc.nodes.len(), 12);
    assert_forced_index_node(&ntc, 11, 2, 0);
}

/// A one-rule machine fails each flag block with the drawn disabling
/// probability, so a run of fresh draws takes a few attempts but always
/// lands on a block that enables the rule.
#[test]
fn the_flag_block_is_redrawn_until_a_rule_survives() {
    let mut attempts = 0;
    for seed in 0..40 {
        let mut ntc = NativeTestCase::new_random(EngineRng::seeded(seed)).unwrap();
        let sm = machine(&mut ntc, 1);
        assert_eq!(disabled_flags(&sm, 0), [false]);
        let blocks = count_draws_with_max(&ntc, 254);
        assert_eq!(ntc.nodes.len(), 2 * blocks);
        attempts += blocks;
    }
    assert!(attempts > 40, "some seed needed a second block: {attempts}");
}

#[test]
fn bounded_case_runs_at_most_step_count_rounds() {
    let mut ntc = sequential_rounds(2, 6, 4096);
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
    assert_eq!(ntc.nodes.len(), 7);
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
    let mut prefix = flags(254, &[false, false]);
    prefix.extend([go(), keep(), int(0), stop()]);
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

#[test]
fn sequential_machine_hands_out_exactly_one_rule_per_round() {
    let mut ntc = sequential_rounds(2, 2, 4096);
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
fn flags_are_not_redrawn_while_the_settings_are_kept() {
    let mut ntc = sequential_rounds(3, 2, 64);
    let mut sm = machine(&mut ntc, 3);
    assert_eq!(count_draws_with_max(&ntc, 254), 1);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    sm.next_rule(&mut ntc, 0).unwrap();
    sm.next_group(&mut ntc).unwrap();
    sm.next_rule(&mut ntc, 0).unwrap();
    assert_eq!(count_draws_with_max(&ntc, 254), 1);
    assert_eq!(ntc.spans.len(), 3, "one flag block, two re-randomize spans");
}

#[test]
fn a_single_enabled_rule_is_drawn_forced() {
    let mut prefix = flags(254, &[true, false, true]);
    prefix.extend([go(), keep()]);
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(1));
    assert_eq!(ntc.nodes.len(), 7);
    assert_forced_index_node(&ntc, 6, 3, 1);
}

/// A three-rule machine with rule 1 disabled whose replayed rule index is
/// 1: the fallback draws among rules 0 and 2 in `[0, 1]` and records the
/// chosen index as a forced draw in the first draw's `[0, 3)` domain.
fn fallback_prefix() -> Vec<ChoiceValue> {
    let mut prefix = flags(254, &[false, true, false]);
    prefix.extend([go(), keep(), int(1), int(1)]);
    prefix
}

#[test]
fn a_replayed_index_of_a_disabled_rule_is_redrawn_among_the_enabled() {
    let mut ntc = replay(&fallback_prefix(), 16);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(2));
    assert_eq!(ntc.nodes.len(), 9);
    assert!(!ntc.nodes[6].was_forced);
    assert!(
        matches!(&ntc.nodes[7].kind(), ChoiceKind::Integer(k) if k.max_value() == BigInt::from(1))
    );
    assert_forced_index_node(&ntc, 8, 3, 2);
}

/// Count the rules worker 0 runs until the machine finishes or re-randomizes.
fn run_until_rerandomized(
    sm: &mut NativeStateMachine,
    ntc: &mut NativeTestCase,
    counts: &mut [usize],
) {
    let blocks = count_draws_with_max(ntc, 254);
    while sm.next_group(ntc).unwrap().is_some() && count_draws_with_max(ntc, 254) == blocks {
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
        let mut ntc =
            NativeTestCase::for_probe(&all_enabled(2), EngineRng::seeded(seed), 4096).unwrap();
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
        let prefix = flags(1, &[true, false, false]);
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
    let mut prefix = all_enabled(3);
    prefix.extend([go(), keep(), int(1)]);
    let mut ntc = replay(&prefix, 8);
    let mut sm = grouped_machine(&mut ntc, &[0, 0, 1]);
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(1));
    assert!(!ntc.nodes[6].was_forced);
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(2));
    assert_eq!(ntc.nodes.len(), 8);
    assert_forced_index_node(&ntc, 7, 1, 0);
}

#[test]
fn group_ids_are_arbitrary_and_deduplicated_by_first_appearance() {
    let mut prefix = all_enabled(3);
    prefix.extend([go(), keep(), int(1)]);
    let mut ntc = replay(&prefix, 8);
    let mut sm = grouped_machine(&mut ntc, &[7, 7, -3]);
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(-3));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(2));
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
fn a_group_the_swarm_fully_disabled_is_never_chosen() {
    let mut prefix = flags(254, &[false, true, true]);
    prefix.extend([go(), keep()]);
    let mut ntc = replay(&prefix, 16);
    let mut sm = grouped_machine(&mut ntc, &[0, 0, 1]);
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(0));
    assert_eq!(ntc.nodes.len(), 7);
    assert_forced_index_node(&ntc, 6, 2, 0);
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_forced_index_node(&ntc, 7, 2, 0);
}

#[test]
fn a_replayed_index_of_a_disabled_group_is_redrawn_among_the_live() {
    let mut prefix = flags(254, &[false, true, false]);
    prefix.extend([go(), keep(), int(1), int(1)]);
    let mut ntc = replay(&prefix, 16);
    let mut sm = grouped_machine(&mut ntc, &[0, 1, 2]);
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(2));
    assert_eq!(ntc.nodes.len(), 9);
    assert!(!ntc.nodes[6].was_forced);
    assert!(
        matches!(&ntc.nodes[7].kind(), ChoiceKind::Integer(k) if k.max_value() == BigInt::from(1))
    );
    assert_forced_index_node(&ntc, 8, 3, 2);
}

/// Over many random cases, every group is sometimes left without an
/// enabled rule, and a round of such a group never runs.
#[test]
fn whole_groups_are_sometimes_disabled_and_then_skipped() {
    let mut dead_seen = [false; 2];
    for seed in 0..60 {
        let mut ntc = NativeTestCase::new_random(EngineRng::seeded(seed)).unwrap();
        let mut sm = grouped_machine(&mut ntc, &[0, 0, 1, 1]);
        let disabled = disabled_flags(&sm, 0);
        let dead = [disabled[0] && disabled[1], disabled[2] && disabled[3]];
        for group in 0..2 {
            dead_seen[group] |= dead[group];
        }
        let blocks = count_draws_with_max(&ntc, 254);
        for _ in 0..30 {
            let Some(group) = sm.next_group(&mut ntc).unwrap() else {
                break;
            };
            if count_draws_with_max(&ntc, 254) != blocks {
                break;
            }
            assert!(!dead[group as usize], "seed {seed} ran dead group {group}");
            assert!(sm.next_rule(&mut ntc, 0).unwrap().is_some());
        }
    }
    assert_eq!(dead_seen, [true, true]);
}

/// The flag blocks of `workers` workers with the same `disabled` flags,
/// free draws when any rule is disabled and forced otherwise.
fn same_flags(workers: usize, disabled: &[bool]) -> Vec<ChoiceValue> {
    let p_raw = if disabled.contains(&true) { 254 } else { 0 };
    (0..workers).flat_map(|_| flags(p_raw, disabled)).collect()
}

#[test]
fn concurrent_workers_have_their_own_flags_and_round_budgets() {
    let mut prefix = same_flags(2, &[false, false]);
    prefix.extend([
        go(),
        keep(),
        boolean(true),
        int(0),
        boolean(false),
        boolean(true),
        int(0),
        boolean(false),
        go(),
        keep(),
        boolean(true),
        int(0),
        boolean(true),
        int(0),
    ]);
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
fn a_worker_with_no_enabled_rule_in_the_current_group_sits_the_round_out() {
    let mut prefix = flags(254, &[false, true]);
    prefix.extend(flags(254, &[true, false]));
    prefix.extend([go(), keep(), int(1), boolean(true)]);
    let mut ntc = replay(&prefix, 16);
    let mut sm = build(&mut ntc, vec![0, 1], vec![1.0, 1.0], Vec::new(), 2, 2, 50).unwrap();
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(1));
    assert!(!ntc.nodes[8].was_forced, "both groups are live");
    assert_eq!(ntc.nodes.len(), 9);
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert_eq!(ntc.nodes.len(), 9, "sitting out draws nothing");
    assert!(matches!(
        sm.rule_rejected(0),
        Err(EngineError::InvalidArgument(_))
    ));
    assert_eq!(sm.next_rule(&mut ntc, 1).unwrap(), Some(1));
    assert_eq!(ntc.nodes.len(), 11);
}

#[test]
fn simplest_template_runs_no_rules() {
    let mut prefix = same_flags(3, &[false, false]);
    prefix.extend([go(), keep(), stop(), stop(), stop(), go(), keep()]);
    let mut ntc = simplest_after(&prefix, 4096);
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
    let mut prefix = same_flags(2, &[false, false]);
    prefix.extend([
        go(),
        keep(),
        boolean(true),
        int(0),
        boolean(true),
        int(0),
        boolean(false),
    ]);
    let mut ntc = replay(&prefix, 16);
    let mut sm = machine_concurrent(&mut ntc, 2, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), None);
    assert!(
        !ntc.nodes[8].was_forced,
        "the first continue is a free draw: a worker can run zero rules"
    );
    assert_eq!(ntc.nodes[8].value(), ChoiceValue::Boolean(true));
    assert!(
        !ntc.nodes[10].was_forced,
        "mid-round continues are free draws"
    );
    assert_eq!(ntc.nodes[10].value(), ChoiceValue::Boolean(true));
    assert!(!ntc.nodes[12].was_forced, "the stop is the simplest value");
    assert_eq!(ntc.nodes[12].value(), ChoiceValue::Boolean(false));
}

#[test]
fn concurrent_rounds_stop_at_the_step_count() {
    let mut prefix = same_flags(3, &[false, false]);
    prefix.extend([go(), keep(), go(), keep(), go(), keep(), go(), keep()]);
    let mut ntc = simplest_after(&prefix, 4096);
    let mut sm = machine_concurrent_steps(&mut ntc, 2, 3, 4);
    for _ in 0..4 {
        assert!(sm.next_group(&mut ntc).unwrap().is_some());
    }
    assert!(sm.next_group(&mut ntc).unwrap().is_none());
}

/// Two workers with every rule enabled, at the first round, with worker
/// 0's first continue decision drawn as a keep-going.
fn two_workers_continuing() -> Vec<ChoiceValue> {
    let mut prefix = same_flags(2, &[false, false]);
    prefix.extend([go(), keep(), boolean(true)]);
    prefix
}

#[test]
fn concurrent_rejections_refund_the_worker_round_budget() {
    let mut ntc = simplest_after(&two_workers_continuing(), 4096);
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
    let mut ntc = simplest_after(&two_workers_continuing(), 4096);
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
    let mut ntc = sequential_rounds(2, 9, 4096);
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
    let mut ntc = sequential_rounds(2, 21, 4096);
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
    let mut ntc = sequential_rounds(2, 1001, 16384);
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
    let mut ntc = sequential_rounds(2, 2, 64);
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
    let mut ntc = simplest_after(&two_workers_continuing(), 64);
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
    let mut ntc = sequential_rounds(2, 2, 64);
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
    let mut ntc = replay(&same_flags(3, &[false]), 8);
    let mut sm = unstarted(3, 3);
    assert_eq!(sm.start(&mut ntc).unwrap(), 3);
    assert_eq!(sm.concurrency(), 3);
    assert_eq!(ntc.nodes.len(), 6, "three flag blocks and nothing else");
}

#[test]
fn concurrency_draw_is_max_when_the_weighted_choice_hits() {
    let mut prefix = vec![boolean(true)];
    prefix.extend(same_flags(4, &[false]));
    let mut ntc = replay(&prefix, 16);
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
    let prefix = [boolean(false), int(2)];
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

/// Rules 0 `{0, 1}`, 1 `{0, 2}`, 2 `{2}`, 3 `{1}`, with only rule 1
/// enabled: it keeps groups 0 and 2 live, group 1 is dead, and it is the
/// rule handed out in a round of either live group.
#[test]
fn a_rule_in_several_groups_keeps_each_of_them_live() {
    let mut prefix = flags(254, &[true, false, true, true]);
    prefix.extend([go(), keep(), int(2), int(0), go(), keep(), int(0)]);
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
    assert!(!ntc.nodes[7].was_forced, "two groups are live");
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(1));
    assert_forced_index_node(&ntc, 8, 2, 0);
    assert_eq!(sm.next_group(&mut ntc).unwrap(), Some(0));
    assert_eq!(sm.next_rule(&mut ntc, 0).unwrap(), Some(1));
    assert_forced_index_node(&ntc, 12, 2, 1);
    assert_eq!(ntc.nodes.len(), 13);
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
fn overrun_while_drawing_a_flag_closes_the_block_undiscarded() {
    let mut ntc = replay(&[int(254)], 1);
    assert!(matches!(
        try_machine(&mut ntc, 2),
        Err(EngineError::Overrun)
    ));
    assert_eq!(ntc.status(), Some(Status::EarlyStop));
    ntc.freeze();
    assert_eq!(ntc.spans.len(), 1);
    assert_eq!(
        ntc.spans[0usize].label,
        crate::native::draws::LABEL_FEATURE_FLAG
    );
    assert_eq!(ntc.spans[0usize].start, 0);
    assert_eq!(ntc.spans[0usize].end, 1);
    assert!(!ntc.spans[0usize].discarded);
}

#[test]
fn overrun_while_redrawing_a_rejected_block_propagates() {
    let mut ntc = replay(&flags(254, &[true, true]), 3);
    assert!(matches!(
        try_machine(&mut ntc, 2),
        Err(EngineError::Overrun)
    ));
    assert!(ntc.spans[0usize].discarded);
}

#[test]
fn overrun_while_drawing_the_round_decision_propagates() {
    let mut ntc = replay(&all_enabled(2), 3);
    let mut sm = machine(&mut ntc, 2);
    assert!(matches!(sm.next_group(&mut ntc), Err(EngineError::Overrun)));
}

#[test]
fn overrun_while_drawing_the_rule_index_propagates() {
    let mut prefix = all_enabled(2);
    prefix.extend([go(), keep()]);
    let mut ntc = replay(&prefix, 5);
    let mut sm = machine(&mut ntc, 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::Overrun)
    ));
}

#[test]
fn overrun_while_drawing_a_group_index_propagates() {
    let mut prefix = all_enabled(2);
    prefix.extend([go(), keep()]);
    let mut ntc = replay(&prefix, 5);
    let mut sm = grouped_machine(&mut ntc, &[0, 1]);
    assert!(matches!(sm.next_group(&mut ntc), Err(EngineError::Overrun)));
}

#[test]
fn overrun_while_drawing_the_fallback_index_propagates() {
    let mut ntc = replay(&fallback_prefix(), 7);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::Overrun)
    ));
}

#[test]
fn overrun_while_recording_the_fallback_forced_index_propagates() {
    let mut ntc = replay(&fallback_prefix(), 8);
    let mut sm = machine(&mut ntc, 3);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert!(matches!(
        sm.next_rule(&mut ntc, 0),
        Err(EngineError::Overrun)
    ));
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
    let mut ntc = sequential_rounds(3, 5, 64);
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
/// level 3 with every worker's disabling probability at 254 and only
/// rule 0 enabled.
fn rerandomizing_prefix() -> Vec<ChoiceValue> {
    let mut prefix = vec![boolean(false), int(2), int(2), int(0)];
    prefix.extend(same_flags(3, &[false, false]));
    prefix.extend([go(), keep(), go(), rerandomize(), boolean(true)]);
    prefix.extend(same_flags(3, &[false, true]));
    prefix
}

fn rerandomizing_machine(ntc: &mut NativeTestCase) -> NativeStateMachine {
    build(ntc, vec![0, 0], vec![1.0, 1.0], Vec::new(), 1, 3, 50).unwrap()
}

#[test]
fn a_round_can_rerandomize_the_concurrency_level_and_every_workers_flags() {
    let mut ntc = replay(&rerandomizing_prefix(), 32);
    let mut sm = rerandomizing_machine(&mut ntc);
    assert_eq!(sm.concurrency(), 2);
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(
        ntc.nodes.len(),
        15,
        "the first round makes a re-randomize decision too"
    );
    assert!(sm.next_group(&mut ntc).unwrap().is_some());
    assert_eq!(ntc.nodes.len(), 27);
    assert_eq!(sm.concurrency(), 3);
    for worker in 0..3 {
        assert_eq!(disabled_flags(&sm, worker), [false, true]);
        assert!(sm.workers[worker].active);
    }
    assert_eq!(count_draws_with_max(&ntc, 254), 6);
    assert!(
        ntc.spans
            .iter()
            .any(|span| span.label == crate::native::draws::LABEL_RERANDOMIZE && span.start == 16)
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
    let mut prefix = rerandomizing_prefix();
    prefix.truncate(15);
    prefix.extend([boolean(true), int(0)]);
    let mut ntc = replay(&prefix, 32);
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
    assert_eq!(sm.next_rule(&mut ntc, 2).unwrap(), Some(0));
}
