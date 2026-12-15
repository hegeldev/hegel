//! Replay deterministic shrink proposals by walking the choices already drawn.
use crate::control::InternalError;
use crate::native::core::state::SpanBoundary;
use crate::native::core::{
    ChoiceData, ChoiceKind, ChoiceNode, ChoiceValue, CloneRecord, RealizedStream, Span, Status,
};
use crate::native::test_runner::RunResult;
use crate::native::{HashMap, HashSet};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

#[derive(Clone, PartialEq, Eq, Hash)]
enum SpanEvent {
    Open { label: u64 },
    Close,
}

struct Conclusion {
    status: Status,
    origin: Option<String>,
    target_observations: HashMap<String, f64>,
    discarded_spans: Box<[usize]>,
}

fn discarded_spans(spans: &[Span]) -> Box<[usize]> {
    spans
        .iter()
        .enumerate()
        .filter_map(|(i, span)| span.discarded.then_some(i))
        .collect()
}

#[derive(Default)]
pub(super) struct DataTree {
    root: TreeNode,
    pool: Pool,
}

#[derive(Default)]
struct Pool {
    kinds: HashSet<Arc<ChoiceKind>>,
    steps: HashSet<Arc<Step>>,
    events: HashSet<Arc<[SpanEvent]>>,
}

fn intern<T: ?Sized + Eq + core::hash::Hash>(
    pool: &mut HashSet<Arc<T>>,
    key: impl core::borrow::Borrow<T> + Into<Arc<T>>,
) -> Arc<T> {
    if let Some(shared) = pool.get(key.borrow()) {
        return Arc::clone(shared);
    }
    if pool.len() >= 4096 {
        pool.clear();
    }
    let shared = key.into();
    pool.insert(Arc::clone(&shared));
    shared
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Step {
    kind: Arc<ChoiceKind>,
    value: ChoiceValue,
    forced: bool,
    events: Arc<[SpanEvent]>,
}

#[derive(Default)]
struct TreeNode {
    path: Vec<Arc<Step>>,
    kind: Option<Arc<ChoiceKind>>,
    forced: bool,
    children: HashMap<ChoiceValue, Box<TreeNode>>,
    span_events: Arc<[SpanEvent]>,
    conclusion: Option<Conclusion>,
    clone_subtree: Option<Box<TreeNode>>,
    disabled: bool,
}

/// Iterative drop so a thousands-deep single-path tree doesn't blow
/// the thread's stack via the default recursive drop of
/// `Box<TreeNode>`.
impl Drop for TreeNode {
    fn drop(&mut self) {
        let mut stack: Vec<Box<TreeNode>> = self.children.drain().map(|(_, child)| child).collect();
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
                discarded_spans: discarded_spans(&run.spans),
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
        self.root
            .record_path(nodes, spans, events, conclusion, &mut self.pool);
    }

    pub(super) fn simulate_full(
        &self,
        choices: &[ChoiceValue],
        prefix_nodes: Option<&[ChoiceNode]>,
        extend: usize,
    ) -> Result<Option<RunResult>, InternalError> {
        self.root.simulate_full(choices, prefix_nodes, extend)
    }
}

impl TreeNode {
    fn split_at(&mut self, offset: usize) {
        let mut child = core::mem::take(self);
        let tail = child.path.split_off(offset + 1);
        let branch = child.path.swap_remove(offset);
        self.path = core::mem::replace(&mut child.path, tail);
        self.path.shrink_to_fit();
        self.kind = Some(Arc::clone(&branch.kind));
        self.forced = branch.forced;
        self.children.insert(branch.value.clone(), Box::new(child));
    }

    fn record_path(
        &mut self,
        nodes: &[ChoiceNode],
        spans: &[Span],
        events: &[SpanBoundary],
        conclusion: Option<Conclusion>,
        pool: &mut Pool,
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
                SpanBoundary::Close(idx) => (spans[idx].end, SpanEvent::Close),
            })
            .peekable();
        let mut offset = 0;
        let mut pending = Vec::new();
        for pos in 0..=nodes.len() {
            // An overrun describes the prefix but not what happens at
            // the next draw. Preserve any complete run's events there.
            if pos == nodes.len() && conclusion.is_none() {
                return;
            }
            pending.clear();
            while let Some((_, ev)) = events.next_if(|(i, _)| *i == pos) {
                pending.push(ev);
            }
            let span_events = intern(&mut pool.events, pending.as_slice());
            let kind = nodes.get(pos).map(ChoiceNode::kind);
            if let Some(step) = current.path.get_mut(offset) {
                if nodes.get(pos).is_some_and(|node| {
                    kind.as_ref() == Some(step.kind.as_ref())
                        && step.forced == node.was_forced
                        && node.data.value_ref() == step.value
                }) {
                    if !Arc::ptr_eq(&step.events, &span_events) && step.events != span_events {
                        Arc::make_mut(step).events = span_events;
                    }
                    offset += 1;
                    continue;
                }
                current.split_at(offset);
            }
            if current.disabled {
                return;
            }
            let (Some(node), Some(kind)) = (nodes.get(pos), kind) else {
                current.span_events = span_events;
                if current.kind.is_some() {
                    current.disabled = true;
                } else {
                    current.conclusion = conclusion;
                }
                return;
            };

            if current.conclusion.is_some()
                || current.kind.as_deref().is_some_and(|old| {
                    *old != kind
                        || current.forced != node.was_forced
                        || (current.forced && !current.children.contains_key(&node.value()))
                })
            {
                current.disabled = true;
                return;
            }
            let kind = intern(&mut pool.kinds, kind);
            if current.kind.is_none() && node.data.as_clone().is_none() {
                if current.path.is_empty() {
                    let len = nodes[pos..]
                        .iter()
                        .take_while(|n| n.data.as_clone().is_none())
                        .count();
                    current.path.reserve_exact(len);
                }
                current.path.push(intern(
                    &mut pool.steps,
                    Step {
                        kind,
                        value: node.value(),
                        forced: node.was_forced,
                        events: span_events,
                    },
                ));
                offset += 1;
                continue;
            }
            current.span_events = span_events;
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
                            discarded_spans: discarded_spans(stream.spans()),
                            origin: None,
                            target_observations: HashMap::default(),
                        }),
                        pool,
                    );
            }
            current = current.children.entry(node.value()).or_default();
            offset = 0;
        }
    }

    fn simulate_full(
        &self,
        choices: &[ChoiceValue],
        prefix_nodes: Option<&[ChoiceNode]>,
        extend: usize,
    ) -> Result<Option<RunResult>, InternalError> {
        let mut current = self;
        let mut nodes = Vec::new();
        let mut spans = Vec::new();
        let mut span_stack = Vec::new();
        let mut offset = 0;
        loop {
            let step = current.path.get(offset);
            if step.is_none() && current.disabled {
                return Ok(None);
            }
            let pos = nodes.len();
            let events = step.map_or(&current.span_events, |s| &s.events);
            replay_span_events(events, pos, &mut spans, &mut span_stack);
            let conclusion = current.conclusion.as_ref().filter(|_| step.is_none());
            let kind = step.map(|s| s.kind.as_ref()).or(current.kind.as_deref());
            if conclusion.is_some() || pos == choices.len() {
                let (status, origin, target_observations) = match conclusion {
                    Some(end) => {
                        for &idx in &end.discarded_spans {
                            let Some(span) = spans.get_mut(idx) else {
                                return Ok(None);
                            };
                            span.discarded = true;
                        }
                        (
                            end.status,
                            end.origin.clone(),
                            end.target_observations.clone(),
                        )
                    }
                    None if kind.is_some() && extend == 0 => {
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
            let Some(kind) = kind else {
                return Ok(None);
            };
            let forced = step.map_or(current.forced, |s| s.forced);
            if matches!(kind, ChoiceKind::Clone) && !forced {
                let Some((stream, next)) = current.resolve_clone_position(&choices[pos])? else {
                    return Ok(None);
                };
                nodes.push(ChoiceNode::new(ChoiceData::Clone(stream), false));
                current = next;
                offset = 0;
                continue;
            }
            let realised = if forced {
                step.map(|s| &s.value)
                    .or_else(|| current.children.keys().next())
                    .and_then(|value| kind.resolve(value))
            } else {
                let candidate = &choices[pos];
                match kind.resolve(candidate) {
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
                }
            };
            let Some(realised) = realised else {
                return Ok(None);
            };
            if let Some(step) = step {
                if realised.value_ref() != step.value {
                    return Ok(None);
                }
                offset += 1;
            } else {
                let Some(next) = current.children.get(&realised.value()) else {
                    return Ok(None);
                };
                current = next;
                offset = 0;
            }
            nodes.push(ChoiceNode::new(realised, forced));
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
            SpanEvent::Close => {
                if let Some(idx) = span_stack.pop() {
                    spans[idx].end = pos;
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
