use super::*;
use crate::native::core::state::{boolean_threshold, length_p_continue};
use crate::native::core::{ChoiceValue, ManyState, NativeTestCase, RecursionState};
use crate::native::rng::EngineRng;

fn float_spec(width: u32, min_value: f64, max_value: f64) -> FloatSpec {
    FloatSpec {
        width,
        min_value,
        max_value,
        allow_nan: false,
        allow_infinity: false,
        exclude_min: false,
        exclude_max: false,
        smallest_nonzero_magnitude: f64::MIN_POSITIVE,
    }
}

#[test]
fn width_32_float_bounds_must_be_f32_representable() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(3)).unwrap();

    for (min_value, max_value, bad) in [
        (1.0f64.next_up(), 2.0, "min_value"),
        (0.0, 1.0f64.next_up(), "max_value"),
        (f64::MAX, f64::MAX, "min_value"),
    ] {
        let err = generate_float(&mut ntc, &float_spec(32, min_value, max_value)).unwrap_err();
        let EngineError::InvalidArgument(msg) = err else {
            panic!("expected InvalidArgument, got {err:?}");
        };
        assert!(
            msg.contains(bad) && msg.contains("width 32"),
            "unexpected message: {msg}"
        );
    }

    let v = generate_float(&mut ntc, &float_spec(32, 0.5, 2.0)).unwrap();
    assert!((0.5..=2.0).contains(&v));

    let mut inf_spec = float_spec(32, f64::NEG_INFINITY, f64::INFINITY);
    inf_spec.allow_infinity = true;
    generate_float(&mut ntc, &inf_spec).unwrap();

    let v = generate_float(&mut ntc, &float_spec(64, 1.0f64.next_up(), 2.0)).unwrap();
    assert!((1.0f64.next_up()..=2.0).contains(&v));
}

#[test]
fn bounds_leaving_only_an_infinity_without_infinity_are_an_invalid_argument() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(3)).unwrap();
    for (width, min_value, max_value, exclude_min) in [
        (64, f64::INFINITY, f64::INFINITY, false),
        (32, f64::INFINITY, f64::INFINITY, false),
        (64, f64::NEG_INFINITY, f64::NEG_INFINITY, false),
        (64, f64::MAX, f64::INFINITY, true),
    ] {
        let mut spec = float_spec(width, min_value, max_value);
        spec.exclude_min = exclude_min;
        let err = generate_float(&mut ntc, &spec).unwrap_err();
        let EngineError::InvalidArgument(msg) = err else {
            panic!("expected InvalidArgument, got {err:?}");
        };
        assert!(
            msg.contains("allow_infinity=false leaves no value"),
            "unexpected message: {msg}"
        );
    }
    let v = generate_float(&mut ntc, &float_spec(64, 0.0, f64::INFINITY)).unwrap();
    assert!(v.is_finite() && v >= 0.0);
    let mut spec = float_spec(64, f64::INFINITY, f64::INFINITY);
    spec.allow_infinity = true;
    assert_eq!(generate_float(&mut ntc, &spec).unwrap(), f64::INFINITY);
}

fn mirror_float_spec(spec: &FloatSpec) -> FloatSpec {
    FloatSpec {
        width: spec.width,
        min_value: -spec.max_value,
        max_value: -spec.min_value,
        allow_nan: spec.allow_nan,
        allow_infinity: spec.allow_infinity,
        exclude_min: spec.exclude_max,
        exclude_max: spec.exclude_min,
        smallest_nonzero_magnitude: spec.smallest_nonzero_magnitude,
    }
}

#[test]
fn exclusive_infinite_bounds_are_an_invalid_argument() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(3)).unwrap();
    for width in [32, 64] {
        for allow_nan in [false, true] {
            let mut min_inf = float_spec(width, f64::INFINITY, f64::INFINITY);
            min_inf.allow_nan = allow_nan;
            min_inf.allow_infinity = true;
            min_inf.exclude_min = true;
            let max_neg_inf = mirror_float_spec(&min_inf);
            for (spec, expected_field) in [(min_inf, "exclude_min"), (max_neg_inf, "exclude_max")] {
                let EngineError::InvalidArgument(msg) =
                    generate_float(&mut ntc, &spec).unwrap_err()
                else {
                    panic!("expected InvalidArgument");
                };
                assert!(msg.contains(expected_field), "unexpected message: {msg}");
            }
        }
    }

    let mut excl_neg_inf = float_spec(64, f64::NEG_INFINITY, -f64::MAX);
    excl_neg_inf.exclude_min = true;
    assert_eq!(generate_float(&mut ntc, &excl_neg_inf).unwrap(), -f64::MAX);
    assert_eq!(
        generate_float(&mut ntc, &mirror_float_spec(&excl_neg_inf)).unwrap(),
        f64::MAX
    );
}

#[test]
fn smallest_nonzero_magnitude_rejects_empty_intervals() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(5)).unwrap();

    let mut excl_zero_64 = float_spec(64, 0.0, 1e-310);
    excl_zero_64.exclude_min = true;
    excl_zero_64.smallest_nonzero_magnitude = f64::MIN_POSITIVE;

    let mut excl_threshold_64 = float_spec(64, f64::MIN_POSITIVE / 2.0, f64::MIN_POSITIVE);
    excl_threshold_64.exclude_max = true;
    excl_threshold_64.smallest_nonzero_magnitude = f64::MIN_POSITIVE;

    let mut closed_inside_64 = float_spec(64, 0.1, 0.5);
    closed_inside_64.smallest_nonzero_magnitude = 1.0;

    let mut excl_zero_32 = float_spec(32, 0.0, f64::from(1e-40_f32));
    excl_zero_32.exclude_min = true;
    excl_zero_32.smallest_nonzero_magnitude = f64::from(f32::MIN_POSITIVE);

    let mut sub_ulp_snm_32 = float_spec(32, 1.0, 1.0);
    sub_ulp_snm_32.smallest_nonzero_magnitude = 1.0_f64.next_up();

    let mut clamped_f32_max = float_spec(32, 1.0, f64::INFINITY);
    clamped_f32_max.smallest_nonzero_magnitude = 2.0_f64.powi(128);

    let mut excl_inf_f32_max = float_spec(32, 1.0, f64::INFINITY);
    excl_inf_f32_max.allow_infinity = true;
    excl_inf_f32_max.exclude_max = true;
    excl_inf_f32_max.smallest_nonzero_magnitude = 2.0_f64.powi(128);

    for pos in [
        excl_zero_64,
        excl_threshold_64,
        closed_inside_64,
        excl_zero_32,
        sub_ulp_snm_32,
        clamped_f32_max,
        excl_inf_f32_max,
    ] {
        let neg = mirror_float_spec(&pos);
        for spec in [pos, neg] {
            let EngineError::InvalidArgument(msg) = generate_float(&mut ntc, &spec).unwrap_err()
            else {
                panic!("expected InvalidArgument");
            };
            assert!(
                msg.contains("smallest_nonzero_magnitude"),
                "unexpected message: {msg}"
            );
        }
    }
}

#[test]
fn smallest_nonzero_magnitude_accepts_intervals_with_a_valid_float() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(5)).unwrap();

    let mut zero_only = float_spec(64, 0.0, 0.5);
    zero_only.smallest_nonzero_magnitude = 1.0;
    assert_eq!(generate_float(&mut ntc, &zero_only).unwrap(), 0.0);
    assert_eq!(
        generate_float(&mut ntc, &mirror_float_spec(&zero_only)).unwrap(),
        0.0
    );
    let mut zero_straddle = float_spec(64, -0.5, 0.5);
    zero_straddle.smallest_nonzero_magnitude = 1.0;
    assert_eq!(generate_float(&mut ntc, &zero_straddle).unwrap(), 0.0);

    let mut at_snm = float_spec(64, 0.5, 1.0_f64.next_up());
    at_snm.exclude_max = true;
    at_snm.smallest_nonzero_magnitude = 1.0;
    assert_eq!(generate_float(&mut ntc, &at_snm).unwrap(), 1.0);
    assert_eq!(
        generate_float(&mut ntc, &mirror_float_spec(&at_snm)).unwrap(),
        -1.0
    );

    for (width, max_finite, snm) in [
        (32, f64::from(f32::MAX), 2.0_f64.powi(128)),
        (64, f64::MAX, f64::MAX),
    ] {
        let mut inf_only = float_spec(width, max_finite, f64::INFINITY);
        inf_only.allow_infinity = true;
        inf_only.exclude_min = true;
        inf_only.smallest_nonzero_magnitude = snm;
        assert_eq!(generate_float(&mut ntc, &inf_only).unwrap(), f64::INFINITY);
        assert_eq!(
            generate_float(&mut ntc, &mirror_float_spec(&inf_only)).unwrap(),
            f64::NEG_INFINITY
        );
    }
}

#[test]
fn narrow_to_f32_keeps_overflowing_finite_draws_finite() {
    let snm = f64::from(f32::from_bits(1));
    assert_eq!(
        narrow_to_f32(f64::NEG_INFINITY, f64::INFINITY, snm, 1.5),
        1.5
    );
    for raw in [1e300, -1e300, f64::MAX, f64::from(f32::MAX) * 2.0] {
        let v = narrow_to_f32(f64::NEG_INFINITY, f64::INFINITY, snm, raw);
        assert!(v.is_finite(), "{raw} narrowed to non-finite {v}");
        assert!(v.abs() <= f64::from(f32::MAX));
        assert_eq!(v, f64::from(v as f32));
    }
    let v = narrow_to_f32(0.0, f64::INFINITY, snm, 1e300);
    assert!(v.is_finite() && v >= 0.0);
}

#[test]
fn many_reject_marks_invalid_when_cannot_reach_min_size() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(1)).unwrap();
    let mut state = ManyState::new(6, Some(10));
    state.count = 5;
    state.rejections = 9;

    let result = many_reject(&mut ntc, &mut state);
    assert!(
        result.is_err(),
        "expected StopTest once rejections overflow"
    );
    assert_eq!(ntc.status(), Some(Status::Invalid));
}

#[test]
fn many_more_respects_fixed_and_bounded_sizes() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(2)).unwrap();
    let mut fixed = ManyState::new(3, Some(3));
    let mut count = 0;
    while many_more(&mut ntc, &mut fixed).unwrap() {
        count += 1;
    }
    assert_eq!(count, 3);

    let mut bounded = ManyState::new(1, Some(4));
    let mut count = 0;
    while many_more(&mut ntc, &mut bounded).unwrap() {
        count += 1;
    }
    assert!((1..=4).contains(&count));
}

/// A repetition's continue decisions are the weighted draws of the
/// continue probability its sizes set, which the threshold kept with it
/// follows.
#[test]
fn many_more_draws_against_the_continue_probability_set() {
    let mut state = ManyState::new(0, None);
    let p = length_p_continue(0, None);
    assert_eq!(state.p_continue(), p);
    assert_eq!(state.continue_threshold(), boolean_threshold(p));
    let mut a = NativeTestCase::new_random(EngineRng::seeded(4)).unwrap();
    let mut b = NativeTestCase::new_random(EngineRng::seeded(4)).unwrap();
    let mut elements = 0;
    let mut longest = 0;
    for _ in 0..50 {
        let mut run = 0;
        while many_more(&mut a, &mut state).unwrap() {
            run += 1;
        }
        let mut expected = 0;
        while b.weighted(p, None).unwrap() {
            expected += 1;
        }
        assert_eq!(run, expected);
        elements += run;
        longest = longest.max(run);
        state.count = 0;
    }
    assert_eq!(a.nodes, b.nodes);
    assert!(
        elements > 0 && longest >= 2,
        "{elements} elements, longest {longest}"
    );
}

#[test]
fn recursion_branch_probability_pins_the_expected_leaf_count_to_the_budget() {
    for k in [1.3, 2.0, 3.0, 4.0, 10.0] {
        for max_leaves in [8u64, 100, 1_000_000] {
            let p = recursion_branch_probability(k, max_leaves);
            assert!(p > 0.0 && p < 1.0 / k);
            let expected = (1.0 - p) / (1.0 - k * p);
            let budget = max_leaves as f64;
            assert!(
                (expected - budget).abs() < budget * 1e-9,
                "arity {k}, max_leaves {max_leaves}: E[L] = {expected} != {budget}"
            );
        }
    }
}

#[test]
fn recursion_branch_probability_decreases_with_arity_and_grows_with_budget() {
    for arity in 2..10 {
        let k = arity as f64;
        assert!(recursion_branch_probability(k + 1.0, 100) < recursion_branch_probability(k, 100));
    }
    assert!(recursion_branch_probability(2.0, 100) < recursion_branch_probability(2.0, 1000));
}

#[test]
fn recursion_branch_probability_clamps_tiny_budgets_to_two_leaves() {
    let floor = recursion_branch_probability(2.0, 2);
    assert!(floor > 0.0);
    assert_eq!(recursion_branch_probability(2.0, 0), floor);
    assert_eq!(recursion_branch_probability(2.0, 1), floor);
}

#[test]
fn recursion_branch_probability_stays_finite_at_a_maximal_budget() {
    let p = recursion_branch_probability(2.0, u64::MAX);
    assert!(p > 0.49 && p < 0.5);
}

#[test]
fn recursion_branch_probability_caps_chain_like_arities() {
    assert_eq!(
        recursion_branch_probability(1.0, 100),
        RECURSION_MAX_BRANCH_PROBABILITY
    );
    assert_eq!(
        recursion_branch_probability(0.5, 100),
        RECURSION_MAX_BRANCH_PROBABILITY
    );
    assert_eq!(
        recursion_branch_probability(1.01, 100),
        RECURSION_MAX_BRANCH_PROBABILITY
    );
    assert!(recursion_branch_probability(1.3, 100) < RECURSION_MAX_BRANCH_PROBABILITY);
}

/// A recursion state with a chosen target, as if `new_recursion_state`
/// had drawn `target`, without consuming any draws from `ntc`.
fn recursion_state(
    max_depth: u64,
    max_leaves: u64,
    target: u64,
    ntc: &NativeTestCase,
) -> RecursionState {
    let mut state = RecursionState {
        max_depth,
        max_leaves,
        attempt: 0,
        leaves: 0,
        base_span_depth: ntc.span_depth(),
        attempt_spans: ntc.spans.len(),
        target,
        branch_probability: 0.0,
        closed_children: 0,
        closed_branches: 0,
        open_branches: Vec::new(),
        reprices: 0,
    };
    state.branch_probability = recursion_priced_probability(&state);
    state
}

/// Evaluate a solved profile's expected leaf count independently of the
/// solver's own incremental bookkeeping: start from the tail fixed point
/// and fold one level of growth per depth up to the root.
fn profile_expectation(profile: &RecursionProfile, arity: f64, tail_probability: f64) -> f64 {
    let mut f = (1.0 - tail_probability) / (1.0 - tail_probability * arity);
    for depth in (0..=profile.boundary_depth).rev() {
        let p = if depth < profile.boundary_depth {
            RECURSION_MAX_BRANCH_PROBABILITY
        } else {
            profile.boundary_probability
        };
        f = (1.0 - p) + p * arity * f;
    }
    f
}

#[test]
fn recursion_profile_solves_the_target_expectation_exactly() {
    for arity in [1.3, 1.5, 2.0, 3.0, 10.0] {
        let tail = recursion_branch_probability(arity, 2);
        let profile = recursion_profile(50.0, arity, tail, 32);
        assert_eq!(profile.expected_leaves, 50.0);
        assert!(profile.boundary_probability >= tail);
        assert!(profile.boundary_probability <= RECURSION_MAX_BRANCH_PROBABILITY);
        let checked = profile_expectation(&profile, arity, tail);
        assert!(
            (checked - 50.0).abs() < 1e-6,
            "arity {arity}: E[L] = {checked} != 50"
        );
    }
}

#[test]
fn recursion_profile_caps_growth_at_the_depth_limit() {
    let profile = recursion_profile(1000.0, 2.0, 0.0, 3);
    assert_eq!(profile.boundary_depth, 3);
    assert_eq!(
        profile.boundary_probability,
        RECURSION_MAX_BRANCH_PROBABILITY
    );
    assert!(profile.expected_leaves > 1.0);
    assert!(profile.expected_leaves < 1000.0);
}

#[test]
fn recursion_profile_plateaus_on_a_chain_like_grammar() {
    let profile = recursion_profile(100.0, 1.0, 0.0, u64::MAX);
    assert_eq!(profile.boundary_depth, 0);
    assert_eq!(
        profile.boundary_probability,
        RECURSION_MAX_BRANCH_PROBABILITY
    );
    assert!((profile.expected_leaves - 1.0).abs() < 1e-9);
}

#[test]
fn recursion_profile_stops_searching_at_the_horizon() {
    let profile = recursion_profile(1_000_000.0, 1.055, 0.0, u64::MAX);
    assert_eq!(profile.boundary_depth, RECURSION_PROFILE_HORIZON);
    assert_eq!(
        profile.boundary_probability,
        RECURSION_MAX_BRANCH_PROBABILITY
    );
    assert!(profile.expected_leaves < 1_000_000.0);
}

#[test]
fn recursion_profile_of_a_leaf_only_depth_limit_expects_one_leaf() {
    let profile = recursion_profile(64.0, 2.0, 0.0, 0);
    assert_eq!(profile.expected_leaves, 1.0);
}

#[test]
fn recursion_profile_uses_the_tail_when_it_already_meets_the_target() {
    let tail = recursion_branch_probability(2.0, 2);
    let profile = recursion_profile(2.0, 2.0, tail, 32);
    assert_eq!(profile.boundary_depth, 0);
    assert_eq!(profile.boundary_probability, tail);
    assert!((profile.expected_leaves - 2.0).abs() < 1e-9);
}

#[test]
fn new_recursion_state_draws_a_spread_of_targets() {
    let mut single = 0;
    let mut large = 0;
    for seed in 0..200 {
        let mut ntc = NativeTestCase::new_random(EngineRng::seeded(seed)).unwrap();
        let state = new_recursion_state(&mut ntc, 32, 100).unwrap();
        assert!(state.target == 1 || (2..=100).contains(&state.target));
        if state.target == 1 {
            single += 1;
        }
        if state.target >= 90 {
            large += 1;
        }
    }
    assert!((20..=90).contains(&single), "{single} single-leaf targets");
    assert!(large >= 1, "no large targets in 200 draws");
}

#[test]
fn new_recursion_state_with_a_tiny_budget_aims_for_a_single_leaf() {
    for max_leaves in [0, 1] {
        let mut ntc = NativeTestCase::new_random(EngineRng::seeded(23)).unwrap();
        let state = new_recursion_state(&mut ntc, 32, max_leaves).unwrap();
        assert_eq!(state.target, 1);
        assert_eq!(
            state.branch_probability,
            recursion_branch_probability(2.0, 2)
        );
    }
}

#[test]
fn recursion_pricing_never_moves_for_a_binary_branch_function() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(7)).unwrap();
    let mut state = recursion_state(32, 100, 1, &ntc);
    let priced = state.branch_probability;
    assert_eq!(priced, recursion_branch_probability(2.0, 2));

    let mut pending = Vec::from([0u64]);
    let mut leaves = 0;
    while let Some(depth) = pending.pop() {
        if recursion_branch(&mut ntc, &mut state, depth).unwrap() {
            pending.push(depth + 1);
            pending.push(depth + 1);
        } else {
            assert!(state.count_leaf());
            leaves += 1;
        }
    }
    assert!(leaves >= 1);
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(state.branch_probability, priced);
    assert_eq!(state.reprices, 0);
    assert_eq!(state.closed_children, 2 * state.closed_branches);
}

#[test]
fn recursion_target_steering_drives_a_binary_tree_toward_its_target() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(29)).unwrap();
    let mut state = recursion_state(32, 100, 64, &ntc);

    let leaves = 'drawn: loop {
        let mut pending = Vec::from([0u64]);
        let mut leaves = 0u64;
        while let Some(depth) = pending.pop() {
            if recursion_branch(&mut ntc, &mut state, depth).unwrap() {
                pending.push(depth + 1);
                pending.push(depth + 1);
            } else if state.count_leaf() {
                leaves += 1;
            } else {
                recursion_retry(&mut ntc, &mut state).unwrap();
                continue 'drawn;
            }
        }
        if recursion_finish(&mut ntc, &mut state).unwrap() {
            break leaves;
        }
    };
    assert!((1..=100).contains(&leaves));
    assert!(
        leaves.saturating_mul(2) >= core::cmp::max(1, state.target >> state.attempt)
            || state.reprices == RECURSION_MAX_REPRICES
    );
}

#[test]
fn recursion_finish_reprices_a_chain_heavy_value_and_accepts_the_redraw() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(11)).unwrap();
    let base = ntc.span_depth();
    let mut state = recursion_state(32, 100, 1, &ntc);
    let priced = state.branch_probability;

    for depth in 0..6 {
        state.observe_decision(depth);
        state.observe_branch(depth);
    }
    state.observe_decision(6);
    state.leaves = 1;
    ntc.start_span(17);

    assert!(!recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(ntc.span_depth(), base);
    assert_eq!(state.leaves, 0);
    assert_eq!(state.reprices, 1);
    assert!(state.branch_probability > priced);
    assert_eq!(state.closed_branches, 6);
    assert_eq!(state.closed_children, 6);

    let repriced = state.branch_probability;
    for depth in 0..6 {
        state.observe_decision(depth);
        state.observe_branch(depth);
    }
    state.observe_decision(6);
    state.leaves = 1;
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(state.reprices, 1);
    assert_eq!(state.branch_probability, repriced);
}

#[test]
fn recursion_finish_reprices_an_undersized_value_with_a_reachable_target() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(31)).unwrap();
    let base = ntc.span_depth();
    let mut state = recursion_state(32, 100, 64, &ntc);
    state.closed_children = 8;
    state.closed_branches = 4;
    state.leaves = 5;
    ntc.start_span(17);

    assert!(!recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(ntc.span_depth(), base);
    assert_eq!(state.leaves, 0);
    assert_eq!(state.reprices, 1);

    state.leaves = 40;
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(state.reprices, 1);
}

#[test]
fn recursion_finish_accepts_an_undersized_value_whose_target_is_unreachable() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(37)).unwrap();
    let mut state = recursion_state(32, 100, 64, &ntc);
    for depth in 0..6 {
        state.observe_decision(depth);
        state.observe_branch(depth);
    }
    state.observe_decision(6);
    state.leaves = 1;
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(state.reprices, 0);
}

#[test]
fn recursion_finish_stops_repricing_at_the_cap() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(13)).unwrap();
    let mut state = recursion_state(32, 100, 1, &ntc);

    for round in 0..RECURSION_MAX_REPRICES {
        state.observe_decision(0);
        state.observe_branch(0);
        state.observe_decision(1);
        state.leaves = 1;
        let accepted = recursion_finish(&mut ntc, &mut state).unwrap();
        assert!(!accepted, "round {round} should have repriced");
    }
    assert_eq!(state.reprices, RECURSION_MAX_REPRICES);

    state.observe_decision(0);
    state.observe_branch(0);
    state.observe_decision(1);
    state.leaves = 1;
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(state.reprices, RECURSION_MAX_REPRICES);
}

#[test]
fn recursion_finish_accepts_a_branchless_value_at_first_sight() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(17)).unwrap();
    let mut state = recursion_state(32, 100, 1, &ntc);
    let priced = state.branch_probability;
    state.observe_decision(0);
    state.leaves = 1;
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(state.branch_probability, priced);
    assert_eq!(state.reprices, 0);
}

#[test]
fn recursion_retry_discards_partial_observations_and_halves_the_target() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(19)).unwrap();
    let base = ntc.span_depth();
    let mut state = recursion_state(32, 100, 40, &ntc);
    let priced = state.branch_probability;
    assert_eq!(priced, recursion_branch_probability(2.0, 40));

    state.observe_decision(0);
    state.observe_branch(0);
    state.observe_decision(1);
    state.observe_branch(1);
    state.leaves = 3;
    ntc.start_span(17);

    recursion_retry(&mut ntc, &mut state).unwrap();
    assert_eq!(ntc.span_depth(), base);
    assert_eq!(state.leaves, 0);
    assert_eq!(state.attempt, 1);
    assert!(state.open_branches.is_empty());
    assert_eq!(state.closed_branches, 0);
    assert!(state.branch_probability < priced);
    assert_eq!(
        state.branch_probability,
        recursion_branch_probability(3.0, 20)
    );
}

/// Draw a chain of `branches` one-child branches ending in a leaf, the
/// way a frontend walks the recursion protocol, each node in a span.
fn draw_chain(ntc: &mut NativeTestCase, state: &mut RecursionState, branches: u64) {
    for depth in 0..=branches {
        ntc.start_span(17);
        state.observe_decision(depth);
        if depth < branches {
            state.observe_branch(depth);
        }
    }
    state.leaves = 1;
    ntc.weighted(0.5, None).unwrap();
    for _ in 0..=branches {
        ntc.stop_span(false);
    }
}

fn discarded_ranges(ntc: &NativeTestCase) -> Vec<(usize, usize)> {
    ntc.spans
        .iter()
        .filter(|span| span.discarded)
        .map(|span| (span.start, span.end))
        .collect()
}

#[test]
fn recursion_finish_records_its_verdict_and_discards_the_whole_repriced_attempt() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(41)).unwrap();
    let mut state = recursion_state(32, 100, 1, &ntc);

    draw_chain(&mut ntc, &mut state, 6);
    assert!(!recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(ntc.nodes.len(), 2);
    assert!(!ntc.nodes[1].was_forced);
    assert!(ntc.has_discards);
    assert_eq!(discarded_ranges(&ntc), [(0, 1), (1, 2)]);

    draw_chain(&mut ntc, &mut state, 0);
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(ntc.nodes.len(), 4);
    assert!(!ntc.nodes[3].was_forced);
    assert_eq!(discarded_ranges(&ntc), [(0, 1), (1, 2)]);
}

#[test]
fn recursion_finish_forces_its_verdict_once_repricing_is_exhausted() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(43)).unwrap();
    let mut state = recursion_state(32, 100, 1, &ntc);
    for _ in 0..RECURSION_MAX_REPRICES {
        draw_chain(&mut ntc, &mut state, 1);
        assert!(!recursion_finish(&mut ntc, &mut state).unwrap());
    }
    draw_chain(&mut ntc, &mut state, 1);
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    let verdict = ntc.nodes.last().unwrap();
    assert!(verdict.was_forced);
    assert_eq!(verdict.value(), ChoiceValue::Boolean(false));
}

#[test]
fn a_replay_overrules_the_verdict_of_recursion_finish() {
    let accept = [ChoiceValue::Boolean(true), ChoiceValue::Boolean(false)];
    let mut ntc = NativeTestCase::for_choices(&accept, None, None);
    let mut state = recursion_state(32, 100, 1, &ntc);
    draw_chain(&mut ntc, &mut state, 6);
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(state.reprices, 0);

    let redraw = [ChoiceValue::Boolean(true), ChoiceValue::Boolean(true)];
    let mut ntc = NativeTestCase::for_choices(&redraw, None, None);
    let mut state = recursion_state(32, 100, 1, &ntc);
    draw_chain(&mut ntc, &mut state, 0);
    assert!(!recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(state.reprices, 1);
}

#[test]
fn recursion_retry_discards_every_span_of_the_abandoned_attempt() {
    let mut ntc = NativeTestCase::new_random(EngineRng::seeded(47)).unwrap();
    let mut state = recursion_state(32, 100, 40, &ntc);
    ntc.start_span(17);
    ntc.weighted(0.5, None).unwrap();
    ntc.stop_span(false);
    ntc.start_span(17);
    ntc.start_span(17);
    ntc.weighted(0.5, None).unwrap();

    recursion_retry(&mut ntc, &mut state).unwrap();
    assert!(ntc.has_discards);
    assert_eq!(discarded_ranges(&ntc), [(0, 1), (1, 2), (1, 2)]);

    ntc.start_span(17);
    ntc.weighted(0.5, None).unwrap();
    ntc.stop_span(false);
    state.observe_decision(0);
    state.leaves = 20;
    assert!(recursion_finish(&mut ntc, &mut state).unwrap());
    assert_eq!(discarded_ranges(&ntc), [(0, 1), (1, 2), (1, 2)]);
}

#[test]
fn default_max_size_is_100_or_100_past_the_minimum() {
    assert_eq!(default_max_size(0), 100);
    assert_eq!(default_max_size(100), 100);
    assert_eq!(default_max_size(101), 201);
    assert_eq!(default_max_size(usize::MAX), usize::MAX);
}
