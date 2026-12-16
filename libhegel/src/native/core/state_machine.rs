use crate::native::HashSet;
use alloc::format;
use alloc::string::ToString;
use alloc::vec;
use alloc::vec::Vec;

use super::choices::EngineError;
use super::state::NativeTestCase;
use crate::control::hegel_internal_assert;
use crate::native::bignum::{BigInt, ToPrimitive};
use crate::native::draws;

/// Probability that the per-round continue decision in
/// [`NativeStateMachine::next_group`] keeps a stateful test case running,
/// when the engine is free to choose (1 - 2^-32). Drawn as a *continue*
/// probability so that the simplest boolean stops the machine: the
/// simplest test case runs a single round, and the shrinker truncates the
/// round sequence at any boundary by simplifying that boundary's draw.
/// The draw exists for that truncation, not to control length — the step
/// count does that — so the stop side is made rare enough (one round in
/// four billion) never to end a case that a large step count allows.
const P_CONTINUE: f64 = 1.0 - 1.0 / 4_294_967_296.0;

/// Multiplier bounding attempts against successful work: on rounds
/// (relative to the machine's step count) so a sequential machine whose rules
/// mostly fail their assumptions cannot retry indefinitely, and on each
/// worker's per-round rule attempts (relative to [`MAX_ROUND_RULES`]) so a
/// worker whose rules keep rejecting cannot stall its round forever.
const ATTEMPT_MULTIPLIER: i64 = 10;

/// Minimum round-attempt budget for a machine that has not completed a
/// single rule yet, so machines with very selective assumptions still get a
/// real chance to make progress under a small step count.
const MIN_ATTEMPTS_WITHOUT_SUCCESS: i64 = 1000;

/// Upper bound on the rules each worker runs per round at concurrency > 1.
/// The count is uniform in `[0, MAX_ROUND_RULES]`, decided one boolean draw
/// at a time (see [`NativeStateMachine::next_rule`]).
const MAX_ROUND_RULES: i64 = 5;

/// Probability that [`NativeStateMachine::next_group`] redraws the swarm
/// settings at the start of each round: the concurrency level and active
/// workers, every worker's [`FeatureFlags`], and the value weights
/// ([`NativeTestCase::redraw_generation_parameters`]). Without this a long
/// run, such as a `#[hegel::main]` binary, keeps the settings drawn at its
/// start. The simplest value of the draw keeps the settings, so the shrinker
/// can remove a re-randomization. The first round draws it too, although
/// `start` has only just drawn the settings, so that every round has the
/// same shape and deleting the first round's choices leaves the next round
/// aligned.
const P_RERANDOMIZE: f64 = 1.0 / 50.0;

/// Probability of the same redraw on the first round after Antithesis
/// starts a new rollout (branches the timeline). The fuzzer, which supplies
/// the draw, then decides whether the branch keeps the swarm settings that
/// led to its starting state or explores new ones.
const P_RERANDOMIZE_AFTER_ROLLOUT: f64 = 0.5;

/// The hooks a state machine may declare callbacks for, by name.
pub const HOOK_NAMES: [&str; 2] = [Hook::RunSetup.name(), Hook::TimelineSetup.name()];

/// A point in a state machine's lifecycle at which its declared callbacks
/// run, in declaration order, before the machine starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hook {
    /// Run setup: before Antithesis snapshots the system. Hegel reports
    /// setup complete to Antithesis once these have run.
    RunSetup,
    /// Timeline setup: once Antithesis has started the first rollout, so
    /// every timeline runs these afresh. They run with faults paused.
    TimelineSetup,
}

impl Hook {
    const fn name(self) -> &'static str {
        match self {
            Hook::RunSetup => "antithesis:run:setup",
            Hook::TimelineSetup => "antithesis:timeline:setup",
        }
    }

    fn parse(name: &str) -> Option<Hook> {
        [Hook::RunSetup, Hook::TimelineSetup]
            .into_iter()
            .find(|hook| hook.name() == name)
    }
}

/// How far [`NativeStateMachine::next_hook`] has got through the declared
/// hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HookPhase {
    /// No hook handed out yet.
    Pending,
    /// Handing out run setup hooks; the next candidate index.
    RunSetup(usize),
    /// Handing out timeline setup hooks; the next candidate index.
    TimelineSetup(usize),
    /// Every hook handed out.
    Done,
}

/// Probability that [`draw_concurrency`] draws `max_value` outright rather
/// than a uniform level in `[min_value, max_value]`.
const P_MAX_CONCURRENCY: f64 = 0.75;

/// Draw the machine's concurrency level in `[min_value, max_value]`.
///
/// The distribution is weighted toward `max_value` (concurrency bugs need
/// concurrency) rather than shrink-biased toward `min_value`: with
/// probability [`P_MAX_CONCURRENCY`] the draw is `max_value` outright,
/// otherwise uniform-ish over the full range. `min_value == max_value`
/// returns the value without consuming entropy.
fn draw_concurrency(
    ntc: &mut NativeTestCase,
    min_value: i64,
    max_value: i64,
) -> Result<i64, EngineError> {
    if min_value == max_value {
        return Ok(max_value);
    }
    draws::spanned(ntc, draws::LABEL_CONCURRENCY, |ntc| {
        if ntc.weighted(P_MAX_CONCURRENCY, None)? {
            return Ok(max_value);
        }
        let v = ntc.draw_integer(BigInt::from(min_value), BigInt::from(max_value))?;
        Ok(v.to_i128().unwrap() as i64)
    })
}

/// Choose which `level` of the `max_concurrency` workers are active. Each
/// pick indexes the workers not yet picked, so the simplest picks are
/// workers `0 .. level`. A full level draws nothing.
fn draw_active_workers(
    ntc: &mut NativeTestCase,
    level: i64,
    max_concurrency: i64,
) -> Result<Vec<bool>, EngineError> {
    if level == max_concurrency {
        return Ok(vec![true; max_concurrency as usize]);
    }
    draws::spanned(ntc, draws::LABEL_ACTIVE_WORKERS, |ntc| {
        let mut active = vec![false; max_concurrency as usize];
        let mut remaining: Vec<usize> = (0..max_concurrency as usize).collect();
        for _ in 0..level {
            let pick = draw_index(ntc, remaining.len())?;
            active[remaining.remove(pick)] = true;
        }
        Ok(active)
    })
}

/// Draw a uniform index in `[0, n)`.
fn draw_index(ntc: &mut NativeTestCase, n: usize) -> Result<usize, EngineError> {
    let i = ntc.draw_integer(BigInt::from(0), BigInt::from(n as i64 - 1))?;
    Ok(i.to_i128().unwrap() as usize)
}

/// Per-worker feature flags over rule indices, deciding which rules are
/// enabled for the calling worker until the machine re-randomizes (see
/// [`P_RERANDOMIZE`]).
///
/// The disabling probability is decided up front so that any subset from
/// all-enabled down to a single surviving rule per group is reachable
/// (all-disabled is not: see `at_least_one_of`); rules are then decided
/// lazily as they are first asked about. Decided flags are re-recorded as
/// forced draws on later queries, so deleting the original deciding draw
/// during shrinking just moves the decision to the next query point.
struct FeatureFlags {
    p_disabled: f64,
    /// Decision per global rule index; `None` until first queried.
    is_disabled: Vec<Option<bool>>,
    /// Per concurrency group: the global rule indices still candidates for
    /// that group's "at least one rule enabled" guarantee. Each starts as
    /// the group's full membership and is emptied when any member is
    /// enabled. When a group's set shrinks to a single undecided candidate,
    /// that rule is forced enabled — disabling every rule of a group would
    /// leave rounds on that group unable to progress. A rule in several
    /// groups is a candidate of each, and is forced enabled as soon as it
    /// is the last candidate of any of them, whichever group's round asks.
    at_least_one_of: Vec<HashSet<usize>>,
}

impl FeatureFlags {
    fn new(
        ntc: &mut NativeTestCase,
        groups: &[Vec<usize>],
        num_rules: usize,
    ) -> Result<Self, EngineError> {
        let raw = ntc.draw_integer(BigInt::from(0), BigInt::from(254))?;
        Ok(FeatureFlags {
            p_disabled: raw.to_i128().unwrap() as f64 / 255.0,
            is_disabled: vec![None; num_rules],
            at_least_one_of: groups
                .iter()
                .map(|members| members.iter().copied().collect())
                .collect(),
        })
    }

    /// Decide (or re-record) whether rule `i` is enabled for this worker.
    /// `memberships[i]` lists the groups the rule belongs to.
    fn is_enabled(
        &mut self,
        ntc: &mut NativeTestCase,
        memberships: &[Vec<usize>],
        i: usize,
    ) -> Result<bool, EngineError> {
        ntc.start_span(draws::LABEL_FEATURE_FLAG);
        let last_candidate = memberships[i].iter().any(|&group| {
            let candidates = &self.at_least_one_of[group];
            candidates.len() == 1 && candidates.contains(&i)
        });
        let forced = if last_candidate {
            Some(false)
        } else {
            self.is_disabled[i]
        };
        let is_disabled = ntc.weighted(self.p_disabled, forced)?;
        self.is_disabled[i] = Some(is_disabled);
        for &group in &memberships[i] {
            if !is_disabled {
                self.at_least_one_of[group].clear();
            }
            self.at_least_one_of[group].remove(&i);
        }
        ntc.stop_span(false);
        Ok(!is_disabled)
    }
}

/// Per-worker state, fully constructed when the machine starts and
/// refreshed in place at every join point — so `next_rule` only ever reads
/// state that already exists.
///
/// The flags' disabling probability is drawn from the *starting* handle's
/// stream (a quiescent moment), so draws on one worker never affect draws
/// on another; the per-rule enable decisions inside [`FeatureFlags`] and
/// the per-round continue/stop decisions stay lazy and are drawn from the
/// querying worker's own stream.
struct WorkerState {
    /// Swarm feature flags, kept until the machine re-randomizes.
    flags: FeatureFlags,
    /// Whether this worker is handed rules; redrawn with the concurrency
    /// level.
    active: bool,
    /// Rules handed to this worker so far this round, including rejected
    /// ones; reset by `next_group`.
    steps_drawn: i64,
    /// Handed-out rules reported back as rejected this round via
    /// [`NativeStateMachine::rule_rejected`]; reset by `next_group`.
    steps_rejected: i64,
    /// Whether this worker has a handed-out rule that has been neither
    /// implicitly completed (by the worker's next `next_rule` call) nor
    /// reported as rejected. Cleared at every join point.
    rule_outstanding: bool,
    /// Whether this worker's most recent hand-out was rejected, so the next
    /// `next_rule` call is a retry: it skips the continue/stop decision
    /// (recording a forced continue) rather than re-drawing it, keeping
    /// exactly one random stop decision per rule slot. Cleared on the
    /// next hand-out and at every join point.
    retry_pending: bool,
}

/// Engine-side driver for a single stateful (rule-based) test case,
/// sequential or concurrent.
///
/// The test body builds the machine in three steps: [`Self::new`] fixes the
/// concurrency bounds and the step count, [`Self::add_rule`] and
/// [`Self::add_invariant`] declare the rules (each a member of one or more
/// concurrency groups, with a selection weight) and the invariants, and
/// [`Self::start`] seals that declaration and draws the concurrency level
/// and each worker's swarm parameters. It then drives execution in rounds:
/// the root handle asks [`Self::next_group`] whether to run another round
/// (and which group is current), then each worker pulls rules for that
/// round via [`Self::next_rule`] until it returns `None`. Rules in the same
/// group may run concurrently; rules that share no group never overlap,
/// because only the current group's rules are handed out and the group
/// changes only at the join points between rounds. A sequential machine is
/// the special case of one group and concurrency 1, where each round hands
/// out exactly one rule.
pub struct NativeStateMachine {
    /// Per group: the global indices of its member rules, in registration
    /// order. Selection draws range over the current group's list only, so
    /// every selection is in-group by construction. Groups are indexed by
    /// order of first appearance across the `add_rule` calls; the
    /// caller-supplied identifiers live in `group_ids`, parallel to this.
    groups: Vec<Vec<usize>>,
    /// Per group: the caller-supplied identifier, as first passed to
    /// `add_rule`. `next_group` reports the current group by this id.
    group_ids: Vec<i64>,
    /// Per rule: the indices (into `groups`) of the groups it belongs to,
    /// in the order its `add_rule` call listed them.
    memberships: Vec<Vec<usize>>,
    /// Per rule: its selection weight relative to the other rules of
    /// whichever group is current. Every weight is finite and strictly
    /// positive. See [`Self::select_rule`] for how the weights combine
    /// with swarm testing.
    rule_weights: Vec<f64>,
    /// Per registered invariant: whether [`Self::should_check_invariant`]
    /// answers `true` unconditionally instead of sampling. The length is the
    /// number of registered invariants, bounding the indices that method
    /// accepts.
    invariant_always_check: Vec<bool>,
    min_concurrency: i64,
    max_concurrency: i64,
    /// Target number of counted rounds this machine runs, supplied at
    /// creation. Bounds the per-round stop decision in [`Self::next_group`]
    /// and sets the sampling rate of [`Self::should_check_invariant`].
    step_count: i64,
    /// Whether [`Self::start`] has run: the rule set is sealed and the
    /// per-worker state below exists.
    started: bool,
    /// The concurrency level: how many workers are active. Drawn by `start`
    /// and redrawn when `next_group` re-randomizes; 0 until `start`.
    concurrency: i64,
    /// The group whose rules are handed out this round, written by every
    /// `next_group` call. Meaningful only once `rounds_started > 0`;
    /// `next_rule` rejects calls made before the first round.
    current_group: usize,
    /// Number of rounds started so far, including rejected ones.
    rounds_started: i64,
    /// Rounds whose rule was reported as rejected via
    /// [`Self::rule_rejected`]. Only tracked at concurrency 1 — where each
    /// round is exactly one rule, so a rejected rule is a rejected round —
    /// to preserve the sequential budget semantics: rejected rules do not
    /// count toward the step count. At concurrency > 1 every started
    /// round counts and rejections refund only the worker's within-round
    /// budget.
    rounds_rejected: i64,
    workers: Vec<WorkerState>,
    /// Per declared hook, in declaration order: which hook it is for.
    hooks: Vec<Hook>,
    hook_phase: HookPhase,
    /// Whether fault injection is paused for the timeline setup hooks.
    faults_paused: bool,
    /// The Antithesis side of the hooks and of re-randomizing on new
    /// rollouts.
    lifecycle: crate::antithesis::Lifecycle,
    /// The rollouts the lifecycle had seen at the previous round.
    rollouts_seen: u64,
}

impl NativeStateMachine {
    /// Create an empty machine with its concurrency bounds and step count.
    /// Nothing is drawn: rules and invariants are declared with
    /// [`Self::add_rule`] and [`Self::add_invariant`], and [`Self::start`]
    /// seals them and makes the machine's creation-time draws. `step_count`
    /// is the target number of counted rounds the machine runs; see
    /// [`Self::next_group`].
    pub fn new(
        min_concurrency: i64,
        max_concurrency: i64,
        step_count: i64,
    ) -> Result<Self, EngineError> {
        hegel_internal_assert!(
            min_concurrency >= 1 && min_concurrency <= max_concurrency,
            "Stateful testing: concurrency bounds must satisfy 1 <= min <= max"
        );
        hegel_internal_assert!(
            step_count >= 1,
            "Stateful testing: step count must be at least 1"
        );
        Ok(NativeStateMachine {
            groups: Vec::new(),
            group_ids: Vec::new(),
            memberships: Vec::new(),
            rule_weights: Vec::new(),
            invariant_always_check: Vec::new(),
            min_concurrency,
            max_concurrency,
            step_count,
            started: false,
            concurrency: 0,
            current_group: 0,
            rounds_started: 0,
            rounds_rejected: 0,
            workers: Vec::new(),
            hooks: Vec::new(),
            hook_phase: HookPhase::Pending,
            faults_paused: false,
            lifecycle: crate::antithesis::Lifecycle::from_process(),
            rollouts_seen: 0,
        })
    }

    /// Replace the Antithesis lifecycle read from the process, for tests.
    #[cfg(test)]
    pub(crate) fn set_lifecycle(&mut self, lifecycle: crate::antithesis::Lifecycle) {
        self.lifecycle = lifecycle;
    }

    /// Declare a callback for the hook `name` (one of [`HOOK_NAMES`]): its
    /// index is the number of hooks declared before it.
    /// [`Self::next_hook`] hands the callbacks out.
    ///
    /// Errors with `InvalidArgument` for an unknown hook name, or once
    /// [`Self::next_hook`] or [`Self::start`] has run.
    pub fn add_hook(&mut self, name: &str) -> Result<(), EngineError> {
        if self.started || self.hook_phase != HookPhase::Pending {
            return Err(EngineError::InvalidArgument(format!(
                "state machine hook {name:?} added after the machine's hooks began to run"
            )));
        }
        let Some(hook) = Hook::parse(name) else {
            return Err(EngineError::InvalidArgument(format!(
                "unknown state machine hook {name:?}; the hooks are {}",
                HOOK_NAMES.join(", ")
            )));
        };
        self.hooks.push(hook);
        Ok(())
    }

    /// The index of the next declared callback to run, or `None` once every
    /// one has run and the machine may [`Self::start`]. Draws nothing.
    ///
    /// The run setup callbacks come first, in declaration order. Inside
    /// Antithesis the first call starts watching for rollouts (and fails
    /// when timeline setup callbacks are declared but this Antithesis does
    /// not provide rollouts), and once the run setup callbacks have run
    /// Hegel reports setup complete and blocks until Antithesis starts the
    /// first rollout. The timeline setup callbacks follow, in declaration
    /// order, with fault injection paused from before the first until the
    /// call after the last. Outside Antithesis the callbacks run back to back. A machine
    /// that declares no hooks does nothing here.
    pub fn next_hook(&mut self) -> Result<Option<i64>, EngineError> {
        if self.started {
            return Err(EngineError::InvalidArgument(
                "state machine hooks requested after the machine was started".to_string(),
            ));
        }
        loop {
            match self.hook_phase {
                HookPhase::Pending if self.hooks.is_empty() => self.hook_phase = HookPhase::Done,
                HookPhase::Pending => {
                    let timeline_hooks = self.hooks.contains(&Hook::TimelineSetup);
                    self.lifecycle
                        .prepare(timeline_hooks)
                        .map_err(EngineError::InvalidArgument)?;
                    self.hook_phase = HookPhase::RunSetup(0);
                }
                HookPhase::RunSetup(from) => match self.next_declared(Hook::RunSetup, from) {
                    Some(index) => {
                        self.hook_phase = HookPhase::RunSetup(index + 1);
                        return Ok(Some(index as i64));
                    }
                    None => {
                        self.lifecycle
                            .setup_complete()
                            .map_err(EngineError::InvalidArgument)?;
                        self.lifecycle
                            .wait_for_first_rollout()
                            .map_err(EngineError::InvalidArgument)?;
                        if self.hooks.contains(&Hook::TimelineSetup) {
                            self.lifecycle
                                .pause_faults()
                                .map_err(EngineError::InvalidArgument)?;
                            self.faults_paused = true;
                        }
                        self.hook_phase = HookPhase::TimelineSetup(0);
                    }
                },
                HookPhase::TimelineSetup(from) => {
                    match self.next_declared(Hook::TimelineSetup, from) {
                        Some(index) => {
                            self.hook_phase = HookPhase::TimelineSetup(index + 1);
                            return Ok(Some(index as i64));
                        }
                        None => {
                            if self.faults_paused {
                                self.faults_paused = false;
                                self.lifecycle
                                    .unpause_faults()
                                    .map_err(EngineError::InvalidArgument)?;
                            }
                            self.hook_phase = HookPhase::Done;
                        }
                    }
                }
                HookPhase::Done => return Ok(None),
            }
        }
    }

    /// The index of the first callback for `hook` declared at `from` or
    /// later.
    fn next_declared(&self, hook: Hook, from: usize) -> Option<usize> {
        (from..self.hooks.len()).find(|&index| self.hooks[index] == hook)
    }

    /// Declare the next rule: its index is the number of rules declared
    /// before it. `weight` is its selection weight relative to the other
    /// rules of whichever group is current (finite and strictly positive);
    /// `groups` lists the ids of the concurrency groups it belongs to (at
    /// least one, no duplicates). Group ids are arbitrary: the machine has
    /// one group per distinct id across every `add_rule` call.
    ///
    /// Errors with `InvalidArgument` once the machine has started.
    pub fn add_rule(&mut self, weight: f64, groups: &[i64]) -> Result<(), EngineError> {
        if self.started {
            return Err(EngineError::InvalidArgument(
                "state machine rule added after the machine was started".to_string(),
            ));
        }
        hegel_internal_assert!(
            weight.is_finite() && weight > 0.0,
            "Stateful testing: rule weights must be finite and positive"
        );
        hegel_internal_assert!(
            !groups.is_empty(),
            "Stateful testing: a rule must belong to at least one group"
        );
        hegel_internal_assert!(
            groups
                .iter()
                .enumerate()
                .all(|(i, id)| !groups[..i].contains(id)),
            "Stateful testing: a rule's groups must be distinct"
        );
        let rule = self.rule_weights.len();
        let mut membership = Vec::with_capacity(groups.len());
        for &id in groups {
            let group = self
                .group_ids
                .iter()
                .position(|&g| g == id)
                .unwrap_or_else(|| {
                    self.group_ids.push(id);
                    self.groups.push(Vec::new());
                    self.groups.len() - 1
                });
            self.groups[group].push(rule);
            membership.push(group);
        }
        self.memberships.push(membership);
        self.rule_weights.push(weight);
        Ok(())
    }

    /// Declare the next invariant: its index is the number of invariants
    /// declared before it. With `always_check`,
    /// [`Self::should_check_invariant`] answers `true` for it
    /// unconditionally instead of sampling.
    ///
    /// Errors with `InvalidArgument` once the machine has started.
    pub fn add_invariant(&mut self, always_check: bool) -> Result<(), EngineError> {
        if self.started {
            return Err(EngineError::InvalidArgument(
                "state machine invariant added after the machine was started".to_string(),
            ));
        }
        self.invariant_always_check.push(always_check);
        Ok(())
    }

    /// Seal the declared rules and invariants and make the machine's
    /// creation-time draws, from the calling handle's stream: the
    /// concurrency level (in `[min_concurrency, max_concurrency]`, weighted
    /// toward the maximum — see [`draw_concurrency`]), which workers are
    /// active, and every worker's swarm disabling probability, so no
    /// per-worker state is ever pending once rules are requested. Returns
    /// `max_concurrency`, the number of workers the caller runs.
    ///
    /// Errors with `InvalidArgument` when called twice. At least one rule
    /// must have been declared.
    pub fn start(&mut self, ntc: &mut NativeTestCase) -> Result<i64, EngineError> {
        if self.started {
            return Err(EngineError::InvalidArgument(
                "state machine started twice".to_string(),
            ));
        }
        hegel_internal_assert!(
            !self.rule_weights.is_empty(),
            "Stateful testing: there must be at least one rule"
        );
        if !self.hooks.is_empty() && self.hook_phase != HookPhase::Done {
            return Err(EngineError::InvalidArgument(
                "state machine started before its hooks ran: call next_hook until it reports \
                 that every hook has run"
                    .to_string(),
            ));
        }
        let concurrency = draw_concurrency(ntc, self.min_concurrency, self.max_concurrency)?;
        let active = draw_active_workers(ntc, concurrency, self.max_concurrency)?;
        let num_rules = self.rule_weights.len();
        let workers = active
            .into_iter()
            .map(|active| {
                Ok(WorkerState {
                    flags: FeatureFlags::new(ntc, &self.groups, num_rules)?,
                    active,
                    steps_drawn: 0,
                    steps_rejected: 0,
                    rule_outstanding: false,
                    retry_pending: false,
                })
            })
            .collect::<Result<Vec<WorkerState>, EngineError>>()?;
        self.workers = workers;
        self.concurrency = concurrency;
        self.started = true;
        self.rollouts_seen = self.lifecycle.rollouts_seen();
        Ok(self.max_concurrency)
    }

    /// The concurrency level: how many workers [`Self::next_rule`] hands
    /// rules to this round.
    pub fn concurrency(&self) -> i64 {
        self.concurrency
    }

    /// Redraw the swarm settings described at [`P_RERANDOMIZE`].
    fn rerandomize(&mut self, ntc: &mut NativeTestCase) -> Result<(), EngineError> {
        self.concurrency = draw_concurrency(ntc, self.min_concurrency, self.max_concurrency)?;
        let active = draw_active_workers(ntc, self.concurrency, self.max_concurrency)?;
        let num_rules = self.rule_weights.len();
        for (worker, active) in self.workers.iter_mut().zip(active) {
            worker.flags = FeatureFlags::new(ntc, &self.groups, num_rules)?;
            worker.active = active;
        }
        ntc.redraw_generation_parameters()?;
        Ok(())
    }

    /// The number of rules declared so far.
    pub fn rule_count(&self) -> usize {
        self.rule_weights.len()
    }

    /// Reject a call that needs the machine started.
    fn checked_started(&self) -> Result<(), EngineError> {
        if self.started {
            Ok(())
        } else {
            Err(EngineError::InvalidArgument(
                "state machine used before it was started".to_string(),
            ))
        }
    }

    /// Start the next round: draw whether another round should run at all
    /// and, if so, which concurrency group is current for it. Returns the
    /// current group's caller-supplied id, or `None` once the test case has
    /// run enough rounds.
    ///
    /// Each call first makes a per-round continue decision: a boolean draw
    /// with probability [`P_CONTINUE`] of running another round, recorded
    /// in the choice sequence so the shrinker can truncate the round
    /// sequence at any boundary. The simplest value stops, so the simplest
    /// test case runs exactly one round however large the step count.
    /// Every test case runs at least one round and at most `step_count`
    /// counted rounds — at concurrency 1 a round
    /// whose rule was rejected ([`Self::rule_rejected`]) does not count,
    /// and total rounds including rejected ones are then bounded by
    /// [`ATTEMPT_MULTIPLIER`] times the step count, or
    /// [`MIN_ATTEMPTS_WITHOUT_SUCCESS`] while no rule has succeeded.
    ///
    /// Each round then re-randomizes with probability [`P_RERANDOMIZE`].
    ///
    /// Must be called from the root handle at each join point, including
    /// before the first `next_rule` call. Errors with `InvalidArgument`
    /// before [`Self::start`].
    pub fn next_group(&mut self, ntc: &mut NativeTestCase) -> Result<Option<i64>, EngineError> {
        self.checked_started()?;
        let counted_rounds = self.rounds_started - self.rounds_rejected;
        let step_count = self.step_count;
        let attempt_cap = if counted_rounds == 0 {
            step_count
                .saturating_mul(ATTEMPT_MULTIPLIER)
                .max(MIN_ATTEMPTS_WITHOUT_SUCCESS)
        } else {
            step_count.saturating_mul(ATTEMPT_MULTIPLIER)
        };
        let forced = if counted_rounds >= step_count || self.rounds_started >= attempt_cap {
            Some(false)
        } else if self.rounds_started == 0 {
            Some(true)
        } else {
            None
        };
        if !ntc.weighted_precise(P_CONTINUE, forced)? {
            return Ok(None);
        }
        let rollouts_seen = self.lifecycle.rollouts_seen();
        let p_rerandomize = if rollouts_seen == self.rollouts_seen {
            P_RERANDOMIZE
        } else {
            P_RERANDOMIZE_AFTER_ROLLOUT
        };
        self.rollouts_seen = rollouts_seen;
        draws::spanned(ntc, draws::LABEL_RERANDOMIZE, |ntc| {
            if ntc.weighted(p_rerandomize, None)? {
                self.rerandomize(ntc)?;
            }
            Ok(())
        })?;
        let group = if self.groups.len() == 1 {
            0
        } else {
            draw_index(ntc, self.groups.len())?
        };
        for worker in &mut self.workers {
            worker.steps_drawn = 0;
            worker.steps_rejected = 0;
            worker.rule_outstanding = false;
            worker.retry_pending = false;
        }
        self.current_group = group;
        self.rounds_started += 1;
        Ok(Some(self.group_ids[group]))
    }

    /// Draw the index of the next rule for `worker_index` to run this round
    /// — always a rule belonging to the current group, in `[0, num_rules)`
    /// — or `None` once the worker's round is over and it should wait for
    /// the next join point.
    ///
    /// At concurrency 1 every round is exactly one rule, so a join point
    /// follows each rule and the per-round continue decision in
    /// [`Self::next_group`] carries the whole step budget. At higher
    /// concurrency each worker runs between zero and [`MAX_ROUND_RULES`]
    /// rules per round, distributed uniformly: every call makes a
    /// continue/stop decision as a boolean draw from the worker's own
    /// stream, drawn as a *continue* probability
    /// (`(MAX_ROUND_RULES - completed) / (MAX_ROUND_RULES - completed + 1)`)
    /// so that the simplest value stops the round — the shrinker shortens a
    /// worker's round by simplifying any boundary's draw, and the forced
    /// simplest test case runs no rules at all. Rules reported as rejected
    /// ([`Self::rule_rejected`]) do not advance that decision, and total
    /// hand-outs per worker per round are bounded by
    /// [`ATTEMPT_MULTIPLIER`] times [`MAX_ROUND_RULES`].
    ///
    /// An inactive worker gets `None` without drawing anything.
    ///
    /// Consults only per-worker state (plus the machine's current group), so
    /// draws on one worker never affect draws on another.
    pub fn next_rule(
        &mut self,
        ntc: &mut NativeTestCase,
        worker_index: i64,
    ) -> Result<Option<i64>, EngineError> {
        self.checked_started()?;
        let worker_idx = self.checked_worker(worker_index)?;
        if self.rounds_started == 0 {
            return Err(EngineError::InvalidArgument(
                "state machine rule requested before the first next_group call".to_string(),
            ));
        }
        if !self.workers[worker_idx].active {
            return Ok(None);
        }

        if self.concurrency == 1 {
            if self.workers[worker_idx].steps_drawn >= 1 {
                return Ok(None);
            }
        } else {
            let worker = &self.workers[worker_idx];
            let completed = worker.steps_drawn - worker.steps_rejected;
            let attempt_cap = MAX_ROUND_RULES.saturating_mul(ATTEMPT_MULTIPLIER);
            let p_continue = if worker.steps_drawn >= attempt_cap || completed >= MAX_ROUND_RULES {
                0.0
            } else if worker.retry_pending {
                1.0
            } else {
                (MAX_ROUND_RULES - completed) as f64 / (MAX_ROUND_RULES - completed + 1) as f64
            };
            if !ntc.weighted(p_continue, None)? {
                return Ok(None);
            }
        }
        let index = self.select_rule(ntc, worker_idx, self.current_group)?;
        self.workers[worker_idx].steps_drawn += 1;
        self.workers[worker_idx].rule_outstanding = true;
        self.workers[worker_idx].retry_pending = false;
        Ok(Some(index))
    }

    /// Record that `worker_index`'s most recently handed-out rule was
    /// rejected before it completed (a violated assumption), so it does not
    /// count toward the test case's budget: at concurrency 1 the round does
    /// not count toward the step count, and at concurrency > 1 the
    /// rule does not advance the worker's per-round continue/stop decision.
    ///
    /// Errors with `InvalidArgument` when the worker has no outstanding
    /// rule: no rule has been handed to it this round, its current rule was
    /// already rejected, or it has already pulled another rule (implicitly
    /// completing the previous one).
    pub fn rule_rejected(&mut self, worker_index: i64) -> Result<(), EngineError> {
        self.checked_started()?;
        let worker_idx = self.checked_worker(worker_index)?;
        let worker = &mut self.workers[worker_idx];
        if !worker.rule_outstanding {
            return Err(EngineError::InvalidArgument(
                "rule_rejected called with no outstanding rule".to_string(),
            ));
        }
        worker.rule_outstanding = false;
        worker.steps_rejected += 1;
        worker.retry_pending = true;
        if self.concurrency == 1 {
            self.rounds_rejected += 1;
        }
        Ok(())
    }

    /// Decide whether the caller should run invariant `invariant_index` at
    /// the current join point. For an invariant registered with its
    /// always-check flag set, the answer is `true` without consuming
    /// entropy; otherwise it is a recorded boolean draw that is `true` with
    /// probability `max(0.01, 1 / step_count)`, so over a full-length test
    /// case each sampled invariant's expected number of sampled runs is
    /// one, regardless of the step count. The caller owns the machine's
    /// guaranteed checks — its initial state and the final state after the
    /// last round — and runs those without consulting this draw.
    ///
    /// Errors with `InvalidArgument` when `invariant_index` is outside the
    /// registered invariants, or before [`Self::start`].
    pub fn should_check_invariant(
        &mut self,
        ntc: &mut NativeTestCase,
        invariant_index: i64,
    ) -> Result<bool, EngineError> {
        self.checked_started()?;
        let always = usize::try_from(invariant_index)
            .ok()
            .and_then(|i| self.invariant_always_check.get(i).copied());
        let Some(always) = always else {
            return Err(EngineError::InvalidArgument(format!(
                "invariant_index must be in [0, {}), got {invariant_index}",
                self.invariant_always_check.len()
            )));
        };
        if always {
            return Ok(true);
        }
        let p = 0.01_f64.max(1.0 / self.step_count as f64);
        ntc.weighted_precise(p, None)
    }

    /// Validate a caller-supplied worker index against the number of
    /// workers.
    fn checked_worker(&self, worker_index: i64) -> Result<usize, EngineError> {
        usize::try_from(worker_index)
            .ok()
            .filter(|&w| w < self.workers.len())
            .ok_or_else(|| {
                EngineError::InvalidArgument(format!(
                    "worker_index must be in [0, {}), got {worker_index}",
                    self.workers.len()
                ))
            })
    }

    /// Select the next rule's global index from the current group's member
    /// list, weighted by the rules' weights among the rules the
    /// worker's swarm flags enable.
    ///
    /// Every selection draw is an index in `[0, group_size)` mapped back to
    /// the global rule index, so each selection is in-group by construction.
    /// Up to three rejection-sampling tries draw an index with probability
    /// proportional to the candidate rules' weights and check the drawn
    /// rule's swarm flag; a rule found disabled drops out of the candidates
    /// for the remaining tries. The fallback decides the flag of every
    /// remaining candidate and draws among the enabled ones, again by
    /// weight, recording the chosen index as a forced draw in the same
    /// `[0, group_size)` domain as the tries so it shrinks like one.
    ///
    /// Rejecting disabled rules and redrawing is what conditions the
    /// weights on the enabled subset: the realized frequency of a rule is
    /// its weight over the total weight of the rules its worker has
    /// enabled, so relative frequencies between two rules shift with which
    /// other rules the swarm disabled. The registered weights are a guide,
    /// not a guarantee.
    fn select_rule(
        &mut self,
        ntc: &mut NativeTestCase,
        worker_idx: usize,
        group: usize,
    ) -> Result<i64, EngineError> {
        let members = &self.groups[group];
        let memberships = &self.memberships;
        let n = members.len();
        let flags = &mut self.workers[worker_idx].flags;
        let mut candidate_weights: Vec<f64> = members
            .iter()
            .map(|&rule| self.rule_weights[rule])
            .collect();

        for _ in 0..3 {
            let k = ntc.draw_index_weighted(&candidate_weights)?;
            if candidate_weights[k] > 0.0 {
                if flags.is_enabled(ntc, memberships, members[k])? {
                    return Ok(members[k] as i64);
                }
                // exclude rule from later tries
                candidate_weights[k] = 0.0;
            }
        }

        let mut allowed: Vec<usize> = Vec::new();
        let mut allowed_weights: Vec<f64> = Vec::new();
        for (k, &rule) in members.iter().enumerate() {
            if candidate_weights[k] > 0.0 && flags.is_enabled(ntc, memberships, rule)? {
                allowed.push(k);
                allowed_weights.push(candidate_weights[k]);
            }
        }
        hegel_internal_assert!(!allowed.is_empty());
        let j = ntc.draw_index_weighted(&allowed_weights)?;
        let k = allowed[j];
        ntc.draw_integer_forced(
            BigInt::from(0),
            BigInt::from(n as i64 - 1),
            BigInt::from(k as i64),
        )?;
        Ok(members[k] as i64)
    }
}

impl Drop for NativeStateMachine {
    /// Resume fault injection when the machine goes away in the middle of a
    /// timeline setup callback, such as one that failed.
    fn drop(&mut self) {
        if self.faults_paused {
            let _ = self.lifecycle.unpause_faults();
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/embedded/native/state_machine_tests.rs"]
mod tests;
