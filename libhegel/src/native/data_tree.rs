//! Replay deterministic shrink proposals by walking the choices already drawn.
use crate::control::InternalError;
use crate::native::HashMap;
use crate::native::core::state::SpanBoundary;
use crate::native::core::{
    ChoiceData, ChoiceKind, ChoiceNode, ChoiceValue, CloneRecord, RealizedStream, Span, Status,
};
use crate::native::test_runner::RunResult;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

enum SpanEvent {
    Open { label: u64 },
    Close { discarded: bool },
}

struct Conclusion {
    status: Status,
    origin: Option<String>,
    target_observations: HashMap<String, f64>,
}

#[derive(Default)]
pub(super) struct DataTree {
    kind: Option<ChoiceKind>,
    forced: bool,
    children: HashMap<ChoiceValue, Box<DataTree>>,
    span_events: Vec<SpanEvent>,
    conclusion: Option<Conclusion>,
    clone_subtree: Option<Box<DataTree>>,
    disabled: bool,
}

/// Iterative drop so a thousands-deep single-path tree doesn't blow
/// the thread's stack via the default recursive drop of
/// `Box<DataTree>`.
impl Drop for DataTree {
    fn drop(&mut self) {
        let mut stack: Vec<Box<DataTree>> = self.children.drain().map(|(_, child)| child).collect();
        stack.extend(self.clone_subtree.take());
        while let Some(mut node) = stack.pop() {
            stack.extend(node.children.drain().map(|(_, child)| child));
            stack.extend(node.clone_subtree.take());
        }
    }
}

impl DataTree {
    pub(super) fn record_tree_full(&mut self, run: &RunResult, events: &[SpanBoundary]) {
        self.record_path(
            &run.nodes,
            &run.spans,
            events,
            (run.status != Status::EarlyStop).then(|| Conclusion {
                status: run.status,
                origin: run.origin.clone(),
                target_observations: run.target_observations.clone(),
            }),
        );
    }

    fn record_path(
        &mut self,
        nodes: &[ChoiceNode],
        spans: &[Span],
        events: &[SpanBoundary],
        conclusion: Option<Conclusion>,
    ) {
        let mut current = self;
        let mut events = events
            .iter()
            .map(|ev| match *ev {
                SpanBoundary::Open(idx) => (
                    spans[idx].start,
                    SpanEvent::Open {
                        label: spans[idx].label,
                    },
                ),
                SpanBoundary::Close(idx) => (
                    spans[idx].end,
                    SpanEvent::Close {
                        discarded: spans[idx].discarded,
                    },
                ),
            })
            .peekable();
        for pos in 0..=nodes.len() {
            if current.disabled {
                return;
            }
            // An overrun describes the prefix but not what happens at
            // the next draw. Preserve any complete run's events there.
            if pos == nodes.len() && conclusion.is_none() {
                return;
            }
            current.span_events.clear();
            while let Some((_, ev)) = events.next_if(|(i, _)| *i == pos) {
                current.span_events.push(ev);
            }
            let Some(node) = nodes.get(pos) else {
                if current.kind.is_some() {
                    current.disabled = true;
                } else {
                    current.conclusion = conclusion;
                }
                return;
            };
            let kind = node.kind();
            if current.conclusion.is_some()
                || current.kind.as_ref().is_some_and(|old| {
                    *old != kind
                        || current.forced != node.was_forced
                        || (current.forced && !current.children.contains_key(&node.value()))
                })
            {
                current.disabled = true;
                return;
            }
            current.kind = Some(kind);
            current.forced = node.was_forced;
            if let Some(stream) = node.data.as_clone() {
                current
                    .clone_subtree
                    .get_or_insert_with(Box::default)
                    .record_path(
                        stream.nodes(),
                        stream.spans(),
                        &stream.span_events,
                        Some(Conclusion {
                            status: Status::Valid,
                            origin: None,
                            target_observations: HashMap::default(),
                        }),
                    );
            }
            current = current.children.entry(node.value()).or_default();
        }
    }

    pub(super) fn simulate_full(
        &self,
        choices: &[ChoiceValue],
        prefix_nodes: Option<&[ChoiceNode]>,
        extend: usize,
    ) -> Result<Option<RunResult>, InternalError> {
        let mut current = self;
        let mut nodes = Vec::new();
        let mut spans = Vec::new();
        let mut span_stack = Vec::new();
        loop {
            if current.disabled {
                return Ok(None);
            }
            let pos = nodes.len();
            replay_span_events(&current.span_events, pos, &mut spans, &mut span_stack);
            if current.conclusion.is_some() || pos == choices.len() {
                let (status, origin, target_observations) = match &current.conclusion {
                    Some(end) => (
                        end.status,
                        end.origin.clone(),
                        end.target_observations.clone(),
                    ),
                    None if current.kind.is_some() && extend == 0 => {
                        (Status::EarlyStop, None, HashMap::default())
                    }
                    None => return Ok(None),
                };
                close_open_spans(pos, &mut spans, &mut span_stack);
                return Ok(Some(RunResult {
                    status,
                    nodes,
                    spans,
                    origin,
                    target_observations,
                    divergence: None,
                    settled: Vec::new(),
                    ended: false,
                }));
            }
            let Some(kind) = &current.kind else {
                return Ok(None);
            };
            let step = if current.forced {
                current.children.iter().next().and_then(|(key, next)| {
                    kind.resolve(key).map(|realised| (realised, next.as_ref()))
                })
            } else if matches!(kind, ChoiceKind::Clone) {
                current
                    .resolve_clone_position(&choices[pos])?
                    .map(|(stream, next)| (ChoiceData::Clone(stream), next))
            } else {
                let candidate = &choices[pos];
                let realised = match kind.resolve(candidate) {
                    Some(r) => Some(r),
                    None => {
                        let is_simplest = match prefix_nodes.and_then(|pn| pn.get(pos)) {
                            Some(pn) => *candidate == pn.data.simplest_value()?,
                            None => false,
                        };
                        let punned = if is_simplest {
                            kind.simplest()?
                        } else {
                            kind.unit()?
                        };
                        kind.resolve(&punned)
                    }
                };
                realised.and_then(|realised| {
                    current
                        .children
                        .get(&realised.value())
                        .map(|next| (realised, next.as_ref()))
                })
            };
            let Some((realised, next)) = step else {
                return Ok(None);
            };
            nodes.push(ChoiceNode::new(realised, current.forced));
            current = next;
        }
    }

    fn resolve_clone_position(
        &self,
        candidate: &ChoiceValue,
    ) -> Result<Option<(Arc<RealizedStream>, &Self)>, InternalError> {
        let (values, original) = match candidate {
            ChoiceValue::Clone(record) => (record.owned_values(), record.realized_nodes()),
            _ => (Vec::new(), None),
        };
        // A child can depend on other streams. Where its own prefix is
        // ambiguous, only an exact match of the entire child is safe.
        let record = match &self.clone_subtree {
            Some(subtree) if !subtree.disabled => {
                let Some(run) = subtree.simulate_full(&values, original, 0)? else {
                    return Ok(None);
                };
                if run.status == Status::EarlyStop {
                    return Ok(None);
                }
                CloneRecord::from_run(run.nodes, run.spans)
            }
            _ => CloneRecord::from_values(values),
        };
        let key = ChoiceValue::Clone(Arc::new(record));
        let Some((ChoiceValue::Clone(stored), next)) = self.children.get_key_value(&key) else {
            return Ok(None);
        };
        Ok(stored
            .realized()
            .map(|stream| (Arc::clone(stream), next.as_ref())))
    }
}

/// Apply one node's recorded span events at draw position `pos`, exactly as
/// `start_span` / `stop_span` would have live.
fn replay_span_events(
    events: &[SpanEvent],
    pos: usize,
    spans: &mut Vec<Span>,
    span_stack: &mut Vec<usize>,
) {
    for ev in events {
        match ev {
            SpanEvent::Open { label } => {
                let parent = span_stack.last().copied();
                let depth = span_stack.len() as u32;
                let idx = spans.len();
                spans.push(Span {
                    start: pos,
                    end: pos,
                    label: *label,
                    depth,
                    parent,
                    discarded: false,
                });
                span_stack.push(idx);
            }
            SpanEvent::Close { discarded } => {
                if let Some(idx) = span_stack.pop() {
                    spans[idx].end = pos;
                    spans[idx].discarded = *discarded;
                }
            }
        }
    }
}

/// Close every still-open span at position `pos`, exactly as `freeze` does
/// at the end of a stream.
fn close_open_spans(pos: usize, spans: &mut [Span], span_stack: &mut Vec<usize>) {
    while let Some(idx) = span_stack.pop() {
        spans[idx].end = pos;
    }
}

#[cfg(test)]
#[path = "../../tests/embedded/native/data_tree_tests.rs"]
mod tests;
