use super::*;
use crate::native::bignum::BigInt;
use crate::native::core::choices::{BooleanChoice, IntegerChoice};
use crate::native::core::{ChoiceKind, ChoiceNode, ChoiceValue, CloneRecord, Status};
use alloc::vec;

fn record_tree(root: &mut DataTree, nodes: &[ChoiceNode], status: Status) {
    root.record_path(
        nodes,
        &[],
        &[],
        Some(Conclusion {
            discarded_spans: Box::default(),
            status,
            origin: None,
            target_observations: HashMap::default(),
        }),
    );
}

fn simulate(root: &DataTree, choices: &[ChoiceValue]) -> Option<Status> {
    root.simulate_full(choices, None, 0)
        .unwrap()
        .map(|run| run.status)
}

fn int_kind(min: i128, max: i128) -> ChoiceKind {
    ChoiceKind::Integer(IntegerChoice::new(min, max, 0))
}

fn int_node(min: i128, max: i128, value: i128) -> ChoiceNode {
    ChoiceNode::new(
        int_kind(min, max)
            .resolve(&ChoiceValue::Integer(BigInt::from(value)))
            .unwrap(),
        false,
    )
}

fn bool_node(value: bool) -> ChoiceNode {
    ChoiceNode::boolean(BooleanChoice { p: 0.5 }, value, false)
}

fn forced_bool_node(value: bool) -> ChoiceNode {
    ChoiceNode::boolean(BooleanChoice { p: 0.5 }, value, true)
}

#[test]
fn record_and_drop_deep_paths_without_recursion() {
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let mut root = DataTree::default();
            let nodes: Vec<ChoiceNode> = (0..20_000).map(|_| forced_bool_node(true)).collect();
            record_tree(&mut root, &nodes, Status::Valid);
            assert_eq!(simulate(&root, &[]), Some(Status::EarlyStop));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn simulate_unseen_on_empty_tree() {
    let root = DataTree::default();
    assert_eq!(simulate(&root, &[ChoiceValue::Boolean(false)]), None);
    assert_eq!(simulate(&root, &[]), None);
}

#[test]
fn simulate_returns_recorded_conclusion_for_exact_match() {
    let mut root = DataTree::default();
    record_tree(&mut root, &[bool_node(false)], Status::Valid);
    assert_eq!(
        simulate(&root, &[ChoiceValue::Boolean(false)]),
        Some(Status::Valid)
    );
}

#[test]
fn simulate_ignores_trailing_choices_past_a_conclusion() {
    let mut root = DataTree::default();
    record_tree(&mut root, &[bool_node(false)], Status::Invalid);
    assert_eq!(
        simulate(
            &root,
            &[
                ChoiceValue::Boolean(false),
                ChoiceValue::Boolean(true),
                ChoiceValue::Boolean(true),
            ],
        ),
        Some(Status::Invalid)
    );
}

#[test]
fn simulate_unseen_when_path_diverges() {
    let mut root = DataTree::default();
    record_tree(
        &mut root,
        &[bool_node(false), bool_node(false)],
        Status::Valid,
    );
    assert_eq!(simulate(&root, &[ChoiceValue::Boolean(true)]), None);
}

#[test]
fn simulate_predicts_overrun_when_choices_run_out_mid_path() {
    let mut root = DataTree::default();
    record_tree(
        &mut root,
        &[bool_node(false), bool_node(true)],
        Status::Valid,
    );
    let outcome = root
        .simulate_full(&[ChoiceValue::Boolean(false)], None, 0)
        .unwrap()
        .unwrap();
    assert_eq!(outcome.status, Status::EarlyStop);
    assert_eq!(outcome.nodes.len(), 1);
    assert_eq!(outcome.origin, None);
}

#[test]
fn simulate_predicts_overrun_for_empty_choices_on_a_recorded_tree() {
    let mut root = DataTree::default();
    record_tree(&mut root, &[bool_node(false)], Status::Valid);
    let outcome = root.simulate_full(&[], None, 0).unwrap().unwrap();
    assert_eq!(outcome.status, Status::EarlyStop);
    assert!(outcome.nodes.is_empty());
}

#[test]
fn simulate_returns_interesting_conclusion() {
    let mut root = DataTree::default();
    record_tree(&mut root, &[int_node(0, 100, 7)], Status::Interesting);
    assert_eq!(
        simulate(&root, &[ChoiceValue::Integer(BigInt::from(7))]),
        Some(Status::Interesting)
    );
}

#[test]
fn simulate_follows_forced_value_ignoring_prefix() {
    let forced_true = ChoiceNode::boolean(BooleanChoice { p: 0.5 }, true, true);
    let mut root = DataTree::default();
    record_tree(&mut root, &[forced_true], Status::Valid);

    assert_eq!(
        simulate(&root, &[ChoiceValue::Boolean(false)]),
        Some(Status::Valid)
    );
}

#[test]
fn simulate_puns_out_of_range_prefix_to_unit() {
    let mut root = DataTree::default();
    record_tree(&mut root, &[int_node(0, 10, 1)], Status::Valid);

    assert_eq!(
        simulate(&root, &[ChoiceValue::Integer(BigInt::from(999))]),
        Some(Status::Valid)
    );
    assert_eq!(
        simulate(&root, &[ChoiceValue::Integer(BigInt::from(7))]),
        None
    );
}

#[test]
fn simulate_full_puns_original_simplest_to_new_simplest_with_prefix_nodes() {
    let mut root = DataTree::default();
    record_tree(&mut root, &[int_node(0, 10, 0)], Status::Valid);
    record_tree(&mut root, &[int_node(0, 10, 1)], Status::Interesting);

    let choices = vec![ChoiceValue::Integer(BigInt::from(100))];
    let prefix_nodes = vec![int_node(100, 200, 100)];

    let with_nodes = root
        .simulate_full(&choices, Some(&prefix_nodes), 0)
        .unwrap()
        .unwrap();
    assert_eq!(
        with_nodes.status,
        Status::Valid,
        "a stale value equal to its original kind's simplest puns to the new kind's simplest"
    );

    let bare = root.simulate_full(&choices, None, 0).unwrap().unwrap();
    assert_eq!(
        bare.status,
        Status::Interesting,
        "a bare replay has no original-kind information and puns to unit"
    );
}

fn realized_clone_node(children: Vec<ChoiceNode>) -> ChoiceNode {
    ChoiceNode::clone_stream(Arc::new(RealizedStream::new(children, Vec::new())), false)
}

fn clone_prefix_value(values: Vec<ChoiceValue>) -> ChoiceValue {
    ChoiceValue::Clone(Arc::new(CloneRecord::from_values(values)))
}

#[test]
fn record_and_simulate_roundtrip_with_clone_nodes() {
    let nodes = vec![
        int_node(0, 10, 3),
        realized_clone_node(vec![bool_node(true), int_node(0, 5, 2)]),
        bool_node(false),
    ];
    let mut root = DataTree::default();
    record_tree(&mut root, &nodes, Status::Interesting);

    let values: Vec<ChoiceValue> = nodes.iter().map(|n| n.value()).collect();
    let outcome = root.simulate_full(&values, None, 0).unwrap().unwrap();
    assert_eq!(outcome.status, Status::Interesting);
    assert_eq!(outcome.nodes.len(), 3);
    let ChoiceValue::Clone(record) = &outcome.nodes[1].value() else {
        panic!("simulated clone node lost its record");
    };
    let realized = record.realized_nodes().unwrap();
    assert_eq!(realized.len(), 2);
    assert_eq!(
        realized[0].kind(),
        ChoiceKind::Boolean(BooleanChoice { p: 0.5 })
    );
    assert_eq!(realized[1].value(), ChoiceValue::Integer(BigInt::from(2)));

    let values_only: Vec<ChoiceValue> = vec![
        ChoiceValue::Integer(BigInt::from(3)),
        clone_prefix_value(vec![
            ChoiceValue::Boolean(true),
            ChoiceValue::Integer(BigInt::from(2)),
        ]),
        ChoiceValue::Boolean(false),
    ];
    assert_eq!(simulate(&root, &values_only), Some(Status::Interesting));
}

#[test]
fn simulate_puns_invalid_values_inside_clone_streams() {
    let nodes = vec![realized_clone_node(vec![int_node(0, 10, 1)])];
    let mut root = DataTree::default();
    record_tree(&mut root, &nodes, Status::Valid);

    let punned = vec![clone_prefix_value(vec![ChoiceValue::Integer(
        BigInt::from(999),
    )])];
    assert_eq!(simulate(&root, &punned), Some(Status::Valid));

    let divergent = vec![clone_prefix_value(vec![ChoiceValue::Integer(
        BigInt::from(7),
    )])];
    assert_eq!(simulate(&root, &divergent), None);
}

#[test]
fn simulate_ignores_trailing_unread_child_values() {
    let nodes = vec![realized_clone_node(vec![bool_node(false)])];
    let mut root = DataTree::default();
    record_tree(&mut root, &nodes, Status::Valid);

    let longer = vec![clone_prefix_value(vec![
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(true),
        ChoiceValue::Boolean(true),
    ])];
    let outcome = root.simulate_full(&longer, None, 0).unwrap().unwrap();
    assert_eq!(outcome.status, Status::Valid);
    let ChoiceValue::Clone(record) = &outcome.nodes[0].value() else {
        panic!("expected a clone node");
    };
    assert_eq!(record.len(), 1);
}

#[test]
fn simulate_unseen_when_child_values_run_out_mid_stream() {
    let nodes = vec![realized_clone_node(vec![bool_node(false), bool_node(true)])];
    let mut root = DataTree::default();
    record_tree(&mut root, &nodes, Status::Valid);

    let shorter = vec![clone_prefix_value(vec![ChoiceValue::Boolean(false)])];
    assert_eq!(simulate(&root, &shorter), None);
}

#[test]
fn simulate_puns_non_clone_candidates_to_the_empty_clone() {
    let empty_child = vec![realized_clone_node(Vec::new()), bool_node(true)];
    let mut root = DataTree::default();
    record_tree(&mut root, &empty_child, Status::Valid);
    assert_eq!(
        simulate(
            &root,
            &[
                ChoiceValue::Integer(BigInt::from(5)),
                ChoiceValue::Boolean(true),
            ]
        ),
        Some(Status::Valid)
    );

    let nonempty_child = vec![realized_clone_node(vec![bool_node(false)])];
    let mut root = DataTree::default();
    record_tree(&mut root, &nonempty_child, Status::Valid);
    assert_eq!(
        simulate(&root, &[ChoiceValue::Integer(BigInt::from(5))]),
        None
    );
}

#[test]
fn clone_streams_with_context_dependent_children_disable_prediction_quietly() {
    let run1 = vec![
        realized_clone_node(vec![bool_node(true)]),
        int_node(0, 10, 1),
    ];
    let run2 = vec![
        realized_clone_node(vec![int_node(0, 5, 2)]),
        int_node(0, 10, 1),
    ];
    let mut root = DataTree::default();
    record_tree(&mut root, &run1, Status::Valid);
    record_tree(&mut root, &run2, Status::Valid);

    let exact: Vec<ChoiceValue> = run1.iter().map(|n| n.value()).collect();
    assert_eq!(simulate(&root, &exact), Some(Status::Valid));

    let punnable = vec![
        clone_prefix_value(vec![ChoiceValue::Boolean(true)]),
        ChoiceValue::Integer(BigInt::from(999)),
    ];
    assert_eq!(simulate(&root, &punnable), Some(Status::Valid));

    let punned_inside = vec![
        clone_prefix_value(vec![ChoiceValue::Integer(BigInt::from(999))]),
        ChoiceValue::Integer(BigInt::from(1)),
    ];
    assert_eq!(simulate(&root, &punned_inside), None);
}

#[test]
fn a_stream_that_previously_ended_but_now_continues_disables_prediction() {
    let mut root = DataTree::default();
    record_tree(
        &mut root,
        &[realized_clone_node(Vec::new()), bool_node(true)],
        Status::Valid,
    );
    record_tree(
        &mut root,
        &[realized_clone_node(vec![bool_node(false)]), bool_node(true)],
        Status::Valid,
    );
    let exact = vec![
        clone_prefix_value(vec![ChoiceValue::Boolean(false)]),
        ChoiceValue::Boolean(true),
    ];
    assert_eq!(simulate(&root, &exact), Some(Status::Valid));
    let punned_inside = vec![
        clone_prefix_value(vec![ChoiceValue::Integer(BigInt::from(999))]),
        ChoiceValue::Boolean(true),
    ];
    assert_eq!(simulate(&root, &punned_inside), None);
}

#[test]
fn forced_nodes_inside_clone_streams_replay_their_recorded_value() {
    let mut root = DataTree::default();
    record_tree(
        &mut root,
        &[realized_clone_node(vec![forced_bool_node(true)])],
        Status::Valid,
    );
    let outcome = root
        .simulate_full(
            &[clone_prefix_value(vec![ChoiceValue::Boolean(false)])],
            None,
            0,
        )
        .unwrap()
        .unwrap();
    assert_eq!(outcome.status, Status::Valid);
    let Some(stream) = outcome.nodes[0].data.as_clone() else {
        panic!("expected a clone node");
    };
    assert!(stream.nodes()[0].value() == ChoiceValue::Boolean(true));
}

#[test]
fn nested_clones_inside_clone_streams_simulate_recursively() {
    let mut root = DataTree::default();
    record_tree(
        &mut root,
        &[realized_clone_node(vec![realized_clone_node(vec![
            bool_node(false),
        ])])],
        Status::Valid,
    );
    let candidate = clone_prefix_value(vec![clone_prefix_value(vec![
        ChoiceValue::Boolean(false),
        ChoiceValue::Boolean(true),
    ])]);
    let outcome = root.simulate_full(&[candidate], None, 0).unwrap().unwrap();
    assert_eq!(outcome.status, Status::Valid);
    let Some(stream) = outcome.nodes[0].data.as_clone() else {
        panic!("expected a clone node");
    };
    let Some(inner) = stream.nodes()[0].data.as_clone() else {
        panic!("expected a nested clone value");
    };
    assert_eq!(inner.len(), 1);
}

#[test]
fn spans_inside_clone_streams_are_preserved() {
    use crate::native::core::Span;
    let mut child_stream = RealizedStream::new(
        vec![bool_node(true)],
        vec![Span {
            start: 0,
            end: 1,
            label: 9,
            depth: 0,
            parent: None,
            discarded: true,
        }],
    );
    child_stream.span_events = vec![SpanBoundary::Open(0), SpanBoundary::Close(0)];
    let node = ChoiceNode::clone_stream(Arc::new(child_stream), false);
    let mut root = DataTree::default();
    record_tree(&mut root, &[node], Status::Valid);
    let outcome = root
        .simulate_full(
            &[clone_prefix_value(vec![ChoiceValue::Boolean(true)])],
            None,
            0,
        )
        .unwrap()
        .unwrap();
    let Some(stream) = outcome.nodes[0].data.as_clone() else {
        panic!("expected a clone node");
    };
    assert_eq!(stream.spans().len(), 1);
    assert!(stream.spans()[0].discarded);
    assert_eq!(stream.spans()[0].label, 9);
    assert_eq!(stream.spans()[0].start, 0);
    assert_eq!(stream.spans()[0].end, 1);
}

#[test]
fn a_conflicting_draw_disables_predictions_at_that_prefix() {
    let mut root = DataTree::default();
    record_tree(&mut root, &[int_node(0, 10, 0)], Status::Valid);
    record_tree(&mut root, &[bool_node(false)], Status::Valid);
    record_tree(&mut root, &[bool_node(true)], Status::Valid);
    assert_eq!(simulate(&root, &[ChoiceValue::Boolean(true)]), None);
    assert_eq!(simulate(&root, &[]), None);
}

#[test]
fn clone_punning_uses_the_proposals_original_constraints() {
    let mut root = DataTree::default();
    record_tree(
        &mut root,
        &[realized_clone_node(vec![int_node(0, 10, 0)])],
        Status::Interesting,
    );
    let candidate = realized_clone_node(vec![int_node(100, 200, 100)]);
    assert_eq!(
        simulate(&root, &[candidate.value()]),
        Some(Status::Interesting)
    );
}

#[test]
fn overrun_closes_open_spans_and_omits_later_spans() {
    use crate::native::core::Span;
    let mut root = DataTree::default();
    let outer = Span {
        start: 0,
        end: 3,
        label: 1,
        depth: 0,
        parent: None,
        discarded: true,
    };
    let inner = Span {
        start: 2,
        end: 3,
        label: 2,
        depth: 1,
        parent: Some(0),
        discarded: false,
    };
    root.record_path(
        &[bool_node(false), bool_node(false), bool_node(false)],
        &[outer.clone(), inner],
        &[
            SpanBoundary::Open(0),
            SpanBoundary::Open(1),
            SpanBoundary::Close(1),
            SpanBoundary::Close(0),
        ],
        Some(Conclusion {
            discarded_spans: Box::new([0]),
            status: Status::Interesting,
            origin: Some("failure".into()),
            target_observations: HashMap::default(),
        }),
    );
    let short = root
        .simulate_full(&[ChoiceValue::Boolean(false)], None, 0)
        .unwrap()
        .unwrap();
    assert_eq!(short.status, Status::EarlyStop);
    assert_eq!(short.origin, None);
    assert_eq!(
        short.spans,
        vec![Span {
            end: 1,
            discarded: false,
            ..outer
        }]
    );
}

#[test]
fn a_shorter_clone_stream_disables_prediction_but_preserves_exact_replays() {
    let mut root = DataTree::default();
    record_tree(
        &mut root,
        &[realized_clone_node(vec![bool_node(true)])],
        Status::Valid,
    );
    record_tree(
        &mut root,
        &[realized_clone_node(Vec::new())],
        Status::Invalid,
    );
    assert_eq!(
        simulate(&root, &[clone_prefix_value(Vec::new())]),
        Some(Status::Invalid)
    );
    assert_eq!(
        simulate(
            &root,
            &[clone_prefix_value(vec![ChoiceValue::Boolean(false)])]
        ),
        None
    );
}

#[test]
fn predicting_an_overrun_does_not_overwrite_recorded_spans() {
    let mut root = DataTree::default();
    let nodes = [bool_node(true)];
    let spans = [Span {
        start: 0,
        end: 1,
        label: 7,
        depth: 0,
        parent: None,
        discarded: false,
    }];
    root.record_path(
        &nodes,
        &spans,
        &[SpanBoundary::Open(0), SpanBoundary::Close(0)],
        Some(Conclusion {
            discarded_spans: Box::default(),
            status: Status::Valid,
            origin: None,
            target_observations: HashMap::default(),
        }),
    );
    root.record_path(&[], &[], &[], None);
    let hit = root
        .simulate_full(&[ChoiceValue::Boolean(true)], None, 0)
        .unwrap()
        .unwrap();
    assert_eq!(hit.spans, spans);
}

#[test]
fn a_later_choice_can_discard_a_span_closed_in_the_shared_prefix() {
    let mut tree = DataTree::default();
    for discarded in [false, true] {
        let run = RunResult {
            nodes: vec![bool_node(true), bool_node(false), bool_node(discarded)],
            spans: vec![Span {
                start: 0,
                end: 1,
                label: 7,
                depth: 0,
                parent: None,
                discarded,
            }],
            status: Status::Valid,
            origin: None,
            target_observations: HashMap::default(),
            divergence: None,
            settled: Vec::new(),
            ended: false,
        };
        tree.record_tree_full(&run, &[SpanBoundary::Open(0), SpanBoundary::Close(0)]);
    }
    for discarded in [false, true] {
        let choices = [true, false, discarded].map(ChoiceValue::Boolean);
        let hit = tree.simulate_full(&choices, None, 0).unwrap().unwrap();
        assert_eq!(hit.spans[0].discarded, discarded);
    }
    let prefix = [true, false].map(ChoiceValue::Boolean);
    let short = tree.simulate_full(&prefix, None, 0).unwrap().unwrap();
    assert_eq!(short.status, Status::EarlyStop);
    assert!(!short.spans[0].discarded);
}

#[test]
fn a_missing_discarded_span_requires_execution() {
    let mut tree = DataTree::default();
    let spans = [Span {
        start: 0,
        end: 1,
        label: 7,
        depth: 0,
        parent: None,
        discarded: true,
    }];
    tree.record_path(
        &[bool_node(true), bool_node(false)],
        &spans,
        &[SpanBoundary::Open(0), SpanBoundary::Close(0)],
        Some(Conclusion {
            status: Status::Valid,
            discarded_spans: discarded_spans(&spans),
            origin: None,
            target_observations: HashMap::default(),
        }),
    );
    record_tree(
        &mut tree,
        &[bool_node(true), bool_node(true)],
        Status::Valid,
    );
    assert_eq!(
        simulate(&tree, &[true, false].map(ChoiceValue::Boolean)),
        None
    );
}

#[test]
fn splitting_a_path_preserves_spans_and_both_conclusions() {
    let mut tree = DataTree::default();
    let spans: Vec<_> = (0..=4)
        .map(|pos| Span {
            start: pos,
            end: pos,
            label: u64::MAX,
            depth: 0,
            parent: None,
            discarded: true,
        })
        .collect();
    let events: Vec<_> = (0..=4)
        .flat_map(|i| [SpanBoundary::Open(i), SpanBoundary::Close(i)])
        .collect();
    for (value, status) in [(1, Status::Valid), (2, Status::Interesting)] {
        let nodes = [0, 1, value, 3].map(|v| int_node(0, 3, v));
        tree.record_path(
            &nodes,
            &spans,
            &events,
            Some(Conclusion {
                discarded_spans: discarded_spans(&spans),
                status,
                origin: None,
                target_observations: HashMap::default(),
            }),
        );
        if value == 1 {
            let path = &tree.root.path;
            assert_eq!(path.len(), 4);
            assert!(Arc::ptr_eq(&path[0].kind, &path[1].kind));
            assert!(Arc::ptr_eq(&path[0].events, &path[1].events));
            assert!(Arc::ptr_eq(&path[1], &path[2]));
        }
    }
    assert_eq!(tree.root.path.len(), 2);
    assert_eq!(tree.root.children.len(), 2);
    for (value, status) in [(1, Status::Valid), (2, Status::Interesting)] {
        let choices = [0, 1, value, 3].map(|v| int_node(0, 3, v).value());
        let run = tree.simulate_full(&choices, None, 0).unwrap().unwrap();
        assert_eq!(run.status, status);
        assert_eq!(run.spans, spans);
    }
}

#[test]
fn a_conflict_inside_a_path_keeps_earlier_overruns() {
    let mut tree = DataTree::default();
    for v in [true, false] {
        record_tree(
            &mut tree,
            &[bool_node(false), bool_node(true), forced_bool_node(v)],
            Status::Valid,
        );
    }
    assert_eq!(
        simulate(&tree, &[ChoiceValue::Boolean(false)]),
        Some(Status::EarlyStop)
    );
    assert_eq!(
        simulate(
            &tree,
            &[ChoiceValue::Boolean(false), ChoiceValue::Boolean(true)]
        ),
        None
    );
}

#[test]
fn interned_constraints_preserve_signed_zero_and_alphabet_equality() {
    use crate::native::core::choices::{FloatChoice, StringChoice};
    use crate::native::intervalsets::IntervalSet;
    let float = |min_value| {
        ChoiceNode::float(
            FloatChoice {
                min_value,
                max_value: 1.0,
                allow_nan: false,
                allow_infinity: false,
                smallest_nonzero_magnitude: f64::from_bits(1),
            },
            0.5,
            false,
        )
    };
    let string = || {
        ChoiceNode::string(
            StringChoice {
                intervals: Arc::new(IntervalSet::new(vec![(65, 90)]).unwrap()),
                min_size: 0,
                max_size: 1,
                constraint: None,
            },
            vec![65],
            false,
        )
    };
    let nodes = [float(-0.0), float(0.0), string(), string()];
    let mut tree = DataTree::default();
    record_tree(&mut tree, &nodes, Status::Valid);
    let path = &tree.root.path;
    assert!(!Arc::ptr_eq(&path[0].kind, &path[1].kind));
    assert!(Arc::ptr_eq(&path[2].kind, &path[3].kind));
    let choices: Vec<_> = nodes.iter().map(ChoiceNode::value).collect();
    assert_eq!(
        tree.simulate_full(&choices, None, 0)
            .unwrap()
            .unwrap()
            .nodes,
        nodes
    );
}

#[test]
fn clearing_the_intern_pool_keeps_old_steps_replayable() {
    let mut tree = DataTree::default();
    let nodes: Vec<_> = (0..=5000).map(|v| int_node(0, 5000, v)).collect();
    record_tree(&mut tree, &nodes, Status::Valid);
    assert!(tree.pool.steps.len() < nodes.len());
    let choices: Vec<_> = nodes.iter().map(ChoiceNode::value).collect();
    assert_eq!(
        tree.simulate_full(&choices, None, 0)
            .unwrap()
            .unwrap()
            .nodes,
        nodes
    );
}

#[test]
fn an_unseen_branch_requires_execution() {
    let mut tree = DataTree::default();
    for v in [0, 1] {
        record_tree(&mut tree, &[int_node(0, 2, v)], Status::Valid);
    }
    assert_eq!(simulate(&tree, &[int_node(0, 2, 2).value()]), None);
}

#[test]
fn a_forced_clone_cannot_be_resolved_as_a_primitive() {
    let mut tree = DataTree::default();
    let mut node = realized_clone_node(vec![bool_node(true)]);
    node.was_forced = true;
    record_tree(&mut tree, core::slice::from_ref(&node), Status::Valid);
    assert_eq!(simulate(&tree, &[node.value()]), None);
}

#[test]
fn updating_shared_events_only_changes_the_recorded_position() {
    let mut tree = DataTree::default();
    let nodes = [bool_node(true), bool_node(true)];
    record_tree(&mut tree, &nodes, Status::Valid);
    let span = Span {
        start: 1,
        end: 2,
        label: 10,
        depth: 0,
        parent: None,
        discarded: false,
    };
    tree.record_path(
        &nodes,
        core::slice::from_ref(&span),
        &[SpanBoundary::Open(0), SpanBoundary::Close(0)],
        Some(Conclusion {
            discarded_spans: Box::default(),
            status: Status::Valid,
            origin: None,
            target_observations: HashMap::default(),
        }),
    );
    let run = tree
        .simulate_full(
            &[ChoiceValue::Boolean(true), ChoiceValue::Boolean(true)],
            None,
            0,
        )
        .unwrap()
        .unwrap();
    assert_eq!(run.spans, [span]);
}
