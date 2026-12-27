/**
 * Stateful (model-based) testing.
 *
 * A stateful test applies a random sequence of *rules* to a piece of state
 * and checks *invariants* along the way. A rule is a function that takes the
 * {@link TestCase} and the state, draws whatever data it needs, and updates
 * the state (and the system under test) in place. An invariant is a property
 * of the state that must hold after every step.
 *
 * Describe the machine as a plain object — a {@link StateMachine} — mapping
 * rule names to rule functions and invariant names to invariant functions,
 * then call {@link run} (or {@link runAsync}, for asynchronous rules) inside a
 * Hegel test:
 *
 * ```ts
 * import { test } from "vitest";
 * import * as hegel from "@hegeldev/hegel";
 * import * as gs from "@hegeldev/hegel/generators";
 *
 * interface Stack {
 *   items: number[];
 * }
 *
 * const stackMachine: hegel.stateful.StateMachine<Stack> = {
 *   rules: {
 *     push: (tc, stack) => {
 *       stack.items.push(tc.draw(gs.integers()));
 *     },
 *     pop: (tc, stack) => {
 *       tc.assume(stack.items.length > 0);
 *       stack.items.pop();
 *     },
 *   },
 *   invariants: {
 *     nonNegativeLength: (_tc, stack) => {
 *       if (stack.items.length < 0) throw new Error("negative length");
 *     },
 *   },
 * };
 *
 * test("stack", () =>
 *   hegel.test((tc) => {
 *     hegel.stateful.run(tc, stackMachine, { items: [] });
 *   }));
 * ```
 *
 * The engine owns the run: it decides how many steps to take (at most
 * {@link RunOptions.stepCount}, 50 by default), which rule runs at each step
 * — applying *swarm testing*, where each test case enables a random subset of
 * the rules — and which sampled invariants to check after which steps. On
 * failure it shrinks the sequence of steps like any other input, and the
 * failure report shows each step as `Step N: <rule> {`, with the draws the
 * rule made indented beneath it.
 *
 * A rule that should run more often than the others can be given a weight,
 * `{ weight: 5, apply: (tc, state) => ... }`: the engine then offers it about
 * five times as often as a plain rule. Weights are a hint for advanced use,
 * not a distributional guarantee; see {@link RuleOptions.weight}.
 *
 * # Concurrency
 *
 * Rules run one at a time by default. With `{ minConcurrency: 2 }`,
 * {@link runAsync} runs two workers on the same event loop. Rules can
 * overlap at an `await`, for example when two clients read the same balance
 * before either writes an update. Each worker draws from its own clone of
 * the test case. All workers share the state.
 *
 * A step is then a round. The engine chooses a group and which workers
 * run rules in it. A worker can run zero or more rules, so a rule should
 * never wait for another rule to start. All workers finish before the
 * invariants run or a failure is reported.
 *
 * Every invariant is checked on the initial and final state. Hegel samples
 * invariants at intermediate steps. Mark an invariant
 * `{ check, alwaysCheck: true }` to check it after every step. Use this for
 * invariants that must observe every intermediate state or that mutate the
 * state when checked.
 *
 * An invariant marked `{ check, pauseFaults: true }` asks the engine to pause
 * fault injection while it runs: inside [Antithesis](https://antithesis.com/),
 * no fault lands in the middle of the check, so the invariant observes the
 * system under test as it is rather than as a fault left it. Faults resume
 * as soon as the check returns or throws. The option is accepted on every
 * host; outside Antithesis it has no effect.
 *
 * # Assumptions in rules
 *
 * A rule may reject its current attempt with {@link TestCase.assume}.
 * With one active worker the step does not count toward the step budget.
 * With several active workers only the rejecting worker retries its slot.
 * Rejection is not transactional — anything the
 * rule did before the assumption failed has already happened — so place
 * assumptions at the start of the rule, before mutating the state or the
 * system under test. A {@link PrintableGenerator.filter | filtered} generator that
 * runs out of retries rejects the step the same way.
 *
 * # Pools
 *
 * Rules often need to act on values that earlier rules produced — a handle
 * that was allocated, a key that was inserted. A {@link Pool} holds such
 * values: rules {@link Pool.add | add} to it and draw from the generators it
 * hands out, so which value a rule picks is a recorded, shrinkable choice
 * like any other draw.
 *
 * @packageDocumentation
 */

import { TestCase, AssumeError, LoopDone, StopTestError, type DataSource } from "./testCase.js";
import { FILTER_ATTEMPT, LabelNames, STATEFUL_RULE, labelSpec, type LabelSpec } from "./labels.js";
import { ValueGenerator, type PrintableGenerator } from "./generators/core.js";
import { EngineError, FILTER_ATTEMPTS } from "./engine.js";
import { describeThrown } from "./runnerCore.js";

/**
 * The body of a rule of a {@link StateMachine}: one action applied to the
 * state. It receives the test case, to draw the data it needs, and the state
 * to act on.
 *
 * Rules run by {@link run} must be synchronous; rules run by
 * {@link runAsync} may return a `Promise`, which the worker awaits before
 * running its next rule.
 */
export type RuleFn<S> = (tc: TestCase, state: S) => void | Promise<void>;

/** A rule with options; see {@link Rule}. */
export interface RuleOptions<S> {
  apply: RuleFn<S>;
  /**
   * How often the engine should pick this rule relative to the machine's
   * other rules (default `1`): a rule of weight 5 is offered about five
   * times as often as a rule of weight 1. The weight is a hint, not a
   * distributional guarantee — each test case enables a random subset of the
   * rules, and a rule's realized frequency depends on which others are
   * enabled alongside it. Must be finite and positive.
   */
  weight?: number;
  /**
   * Groups this rule belongs to. Only rules sharing a group may overlap.
   * Rules with no groups specified share the default group.
   */
  groups?: readonly string[];
}

/** Options for {@link runAsync}. */
export interface AsyncRunOptions extends RunOptions {
  /** Minimum number of active workers per round (default 1). */
  minConcurrency?: number;
  /** Maximum number of workers (defaults to the minimum). */
  maxConcurrency?: number;
}

/**
 * A rule of a {@link StateMachine}: either a bare {@link RuleFn} (at weight 1)
 * or a {@link RuleOptions} object.
 */
export type Rule<S> = RuleFn<S> | RuleOptions<S>;

/**
 * The body of an invariant: throws (or, under {@link runAsync}, rejects) when
 * the invariant is violated.
 */
export type InvariantCheck<S> = (tc: TestCase, state: S) => void | Promise<void>;

/** An invariant with options; see {@link Invariant}. */
export interface InvariantOptions<S> {
  check: InvariantCheck<S>;
  /**
   * Check after every step rather than sampling (default `false`). See the
   * module documentation for when to use this.
   */
  alwaysCheck?: boolean;
  /**
   * Pause fault injection for the duration of each check (default `false`):
   * inside Antithesis, no fault lands while this invariant runs. See the
   * module documentation.
   */
  pauseFaults?: boolean;
}

/**
 * An invariant of a {@link StateMachine}: either a bare {@link InvariantCheck}
 * (sampled between steps) or an {@link InvariantOptions} object.
 */
export type Invariant<S> = InvariantCheck<S> | InvariantOptions<S>;

/**
 * A state machine over states of type `S`: named rules and (optionally) named
 * invariants. The names appear in the failure report (`Step 3: pop {`,
 * `Invariant nonNegativeLength failed:`).
 *
 * A machine object holds no state of its own, so one machine can be run
 * against a fresh initial state in every test case.
 */
export interface StateMachine<S> {
  rules: Record<string, Rule<S>>;
  invariants?: Record<string, Invariant<S>>;
}

/** Options for {@link run} and {@link runAsync}. */
export interface RunOptions {
  /**
   * The target number of steps per test case (default
   * {@link DEFAULT_STEP_COUNT}): every test case runs at least one step and
   * at most this many; most run exactly this many, and the shrinker is free
   * to shorten a failing one. Must be at least 1.
   */
  stepCount?: number;
}

/** The step count {@link run} uses when {@link RunOptions.stepCount} is not given. */
export const DEFAULT_STEP_COUNT = 50;

// ---------------------------------------------------------------------------
// Pools
// ---------------------------------------------------------------------------

/**
 * A pool of previously generated values, for stateful tests.
 *
 * Create one per test case with `new Pool(tc)` (typically in the test body,
 * alongside the initial state) and populate it with {@link add}. To draw from
 * the pool, pass the generators it hands out to {@link TestCase.draw}:
 *
 * - {@link valuesReusable} yields a value in the pool without removing it.
 * - {@link valuesConsumed} removes the value it yields from the pool. Its
 *   `filter` consumes only the value it yields: each value a filter attempt
 *   rejects is put back once the attempts are over.
 *
 * Drawing from an empty pool rejects the current step, as if by
 * `tc.assume(false)`.
 *
 * @example
 * ```ts
 * interface Allocator {
 *   live: Set<number>;
 *   handles: hegel.stateful.Pool<number>;
 * }
 *
 * const allocator: hegel.stateful.StateMachine<Allocator> = {
 *   rules: {
 *     alloc: (_tc, state) => {
 *       const handle = allocate();
 *       state.live.add(handle);
 *       state.handles.add(handle);
 *     },
 *     free: (tc, state) => {
 *       // Draws a handle that a previous `alloc` step put in the pool.
 *       const handle = tc.draw(state.handles.valuesConsumed());
 *       release(handle);
 *       state.live.delete(handle);
 *     },
 *   },
 * };
 *
 * hegel.test((tc) => {
 *   const state = { live: new Set<number>(), handles: new hegel.stateful.Pool<number>(tc) };
 *   hegel.stateful.run(tc, allocator, state);
 * });
 * ```
 */
export class Pool<T> {
  private readonly dataSource: DataSource;
  private readonly poolId: number;
  private readonly values = new Map<bigint, T>();

  /** Create an empty pool tied to the test case `tc`. */
  constructor(tc: TestCase) {
    this.dataSource = tc.dataSource();
    this.poolId = this.dataSource.newPool();
  }

  /** The number of values currently in the pool. */
  get size(): number {
    return this.values.size;
  }

  /** Add a value to the pool. */
  add(value: T): void {
    const id = this.dataSource.poolAdd(this.poolId);
    this.values.set(id, value);
  }

  /** A generator over the values in the pool; drawing does not remove them. */
  valuesReusable(): PrintableGenerator<T> {
    return new PoolValues(this, false);
  }

  /** A generator that removes each value it yields from the pool. */
  valuesConsumed(): PrintableGenerator<T> {
    return new PoolValues(this, true);
  }

  private sourceFor(tc: TestCase): DataSource {
    const dataSource = tc.dataSource();
    if (dataSource.family !== this.dataSource.family) {
      throw new Error(
        "this Pool belongs to a different test case; create a new Pool in each test case",
      );
    }
    return dataSource;
  }

  /** @internal */
  take(tc: TestCase, consume: boolean): T {
    const id = this.sourceFor(tc).poolGenerate(this.poolId, consume);
    // The engine only ever hands back ids it issued through `add`.
    const value = this.values.get(id) as T;
    if (consume) {
      this.values.delete(id);
    }
    return value;
  }

  /**
   * A consuming draw of a value `accepts` accepts. Each attempt consumes an
   * engine-chosen value; a rejected one stays consumed until the attempts are
   * over, so no attempt draws it again, and is then put back. The attempts stop
   * early once every value left has been rejected, and the draw then rejects
   * the test case, as a filter whose attempts run out does.
   *
   * @internal
   */
  takeFiltered(tc: TestCase, accepts: (value: T) => boolean): T {
    const dataSource = this.sourceFor(tc);
    const rejected: bigint[] = [];
    try {
      for (let i = 0; i < FILTER_ATTEMPTS && rejected.length < this.values.size; i++) {
        tc.startSpan(FILTER_ATTEMPT);
        tc.startSpan(VALUES_CONSUMED);
        const id = dataSource.poolGenerate(this.poolId, true);
        tc.stopSpan();
        rejected.push(id);
        const value = this.values.get(id) as T;
        if (accepts(value)) {
          rejected.pop();
          tc.stopSpan();
          this.values.delete(id);
          return value;
        }
        tc.stopSpan(true);
      }
    } finally {
      for (const id of rejected) dataSource.poolRestore(this.poolId, id);
    }
    return tc.reject();
  }
}

const VALUES_REUSABLE = labelSpec(LabelNames.POOL_VALUES_REUSABLE);
const VALUES_CONSUMED = labelSpec(LabelNames.POOL_VALUES_CONSUMED);

class PoolValues<T> extends ValueGenerator<T> {
  constructor(
    private readonly pool: Pool<T>,
    private readonly consume: boolean,
  ) {
    super();
  }

  doDraw(tc: TestCase): T {
    return this.pool.take(tc, this.consume);
  }

  override filter(predicate: (value: T) => boolean): PrintableGenerator<T> {
    return this.consume ? new FilteredPoolValues(this.pool, [predicate]) : super.filter(predicate);
  }

  /** @internal */
  protected override makeLabel(): LabelSpec {
    return this.consume ? VALUES_CONSUMED : VALUES_REUSABLE;
  }
}

class FilteredPoolValues<T> extends ValueGenerator<T> {
  constructor(
    private readonly pool: Pool<T>,
    private readonly predicates: readonly ((value: T) => boolean)[],
  ) {
    super();
  }

  doDraw(tc: TestCase): T {
    return this.pool.takeFiltered(tc, (value) => this.predicates.every((p) => p(value)));
  }

  override filter(predicate: (value: T) => boolean): PrintableGenerator<T> {
    return new FilteredPoolValues(this.pool, [...this.predicates, predicate]);
  }

  /** @internal */
  protected override makeLabel(): LabelSpec {
    return labelSpec(LabelNames.FILTER, VALUES_CONSUMED);
  }
}

// ---------------------------------------------------------------------------
// Running a machine
// ---------------------------------------------------------------------------

/** What running a rule or invariant produced, reported back into the step loop. */
type Outcome = { ok: true } | { ok: false; error: unknown };

/** A rule or invariant invocation for the driver to run. */
type Action = () => void | Promise<void>;

interface NamedRule<S> {
  name: string;
  apply: RuleFn<S>;
  weight: number;
  groups: readonly string[];
}

interface NamedInvariant<S> {
  name: string;
  check: InvariantCheck<S>;
  alwaysCheck: boolean;
  pauseFaults: boolean;
}

function namedRules<S>(rules: Record<string, Rule<S>>): NamedRule<S>[] {
  return Object.entries(rules).map(([name, rule]) => {
    const {
      apply,
      weight = 1,
      groups = ["<anonymous>"],
    } = typeof rule === "function" ? { apply: rule } : rule;
    if (!Number.isFinite(weight) || weight <= 0) {
      throw new Error(
        `the weight of rule ${name} must be finite and positive, got ${String(weight)}`,
      );
    }
    if (
      !Array.isArray(groups) ||
      groups.length === 0 ||
      groups.some((g) => typeof g !== "string") ||
      new Set(groups).size !== groups.length
    ) {
      throw new Error(`rule ${name} needs a non-empty list of distinct groups`);
    }
    return { name, apply, weight, groups };
  });
}

function namedInvariants<S>(
  invariants: Record<string, Invariant<S>> | undefined,
): NamedInvariant<S>[] {
  return Object.entries(invariants ?? {}).map(([name, invariant]) =>
    typeof invariant === "function"
      ? { name, check: invariant, alwaysCheck: false, pauseFaults: false }
      : {
          name,
          check: invariant.check,
          alwaysCheck: invariant.alwaysCheck ?? false,
          pauseFaults: invariant.pauseFaults ?? false,
        },
  );
}

/**
 * The step loop shared by {@link run} and {@link runAsync}: drives the
 * engine's state-machine protocol and yields each rule / invariant invocation
 * as an {@link Action} for the driver to run (synchronously or awaited),
 * resuming with its {@link Outcome}. Errors from the engine calls and
 * failures the loop decides to surface propagate out of `next()`.
 */
function* machineSteps<S>(
  tc: TestCase,
  machine: StateMachine<S>,
  state: S,
  options: RunOptions | undefined,
  minConcurrency = 1,
  maxConcurrency = minConcurrency,
): IterableIterator<Action, void, Outcome> {
  const rules = namedRules(machine.rules);
  if (rules.length === 0) {
    throw new Error("cannot run a state machine with no rules");
  }
  const stepCount = options?.stepCount ?? DEFAULT_STEP_COUNT;
  if (!Number.isInteger(stepCount) || stepCount < 1) {
    throw new Error(`stepCount must be a positive integer, got ${String(stepCount)}`);
  }
  const invariants = namedInvariants(machine.invariants);
  if (
    !Number.isSafeInteger(minConcurrency) ||
    !Number.isSafeInteger(maxConcurrency) ||
    minConcurrency < 1 ||
    maxConcurrency < minConcurrency ||
    maxConcurrency > 0xffffffff
  ) {
    throw new Error(
      "concurrency bounds must be integers with 1 <= minConcurrency <= maxConcurrency <= 4294967295",
    );
  }
  const concurrent = maxConcurrency > 1;
  const groups = [...new Set(rules.flatMap((rule) => rule.groups))];

  const dataSource = tc.dataSource();
  const machineId = dataSource.newStateMachine({
    minConcurrency,
    maxConcurrency,
    ruleGroups: rules.map((rule) =>
      concurrent ? rule.groups.map((group) => groups.indexOf(group)) : [0],
    ),
    ruleNames: rules.map((rule) => rule.name),
    ruleWeights: rules.map((rule) => rule.weight),
    invariantNames: invariants.map((invariant) => invariant.name),
    invariantAlwaysCheck: invariants.map((invariant) => invariant.alwaysCheck),
    stepCount,
  });

  // Run the invariants at a join point: all of them for the guaranteed checks
  // of the initial and final state, otherwise the ones the engine samples.
  function* checkInvariants(sample: boolean): IterableIterator<Action, void, Outcome> {
    for (let i = 0; i < invariants.length; i++) {
      if (sample && !dataSource.stateMachineShouldCheckInvariant(machineId, i)) {
        continue;
      }
      const { name, check, pauseFaults } = invariants[i];
      const invariantTc = tc.child(2);
      let outcome: Outcome;
      if (pauseFaults) dataSource.pauseFaults();
      try {
        outcome = yield () => check(invariantTc, state);
      } finally {
        if (pauseFaults) dataSource.unpauseFaults();
      }
      if (!outcome.ok) {
        noteFailure(tc, outcome.error, `Invariant ${name} failed:`);
        throw outcome.error;
      }
    }
  }

  function noteFailure(tc: TestCase, error: unknown, trailer: string): void {
    if (!(error instanceof AssumeError || error instanceof StopTestError)) tc.note(trailer);
  }

  if (invariants.length > 0) tc.note("Checking invariants on the initial state.");
  yield* checkInvariants(false);

  let step = 0;
  let rejected: boolean;
  function* runRules(tc: TestCase, worker: number): IterableIterator<Action, void, Outcome> {
    const source = tc.dataSource();
    for (;;) {
      const ruleIndex = source.stateMachineNextRule(machineId, worker);
      if (ruleIndex === null) {
        break;
      }
      const { name, apply } = rules[ruleIndex];
      tc.note(concurrent ? `Rule: ${name} {` : `Step ${++step}: ${name} {`);
      const ruleTc = tc.child(2);
      const outcome = yield () => apply(ruleTc, state);
      if (outcome.ok) {
        tc.note("}");
        continue;
      }
      if (outcome.error instanceof AssumeError) {
        source.stateMachineRuleRejected(machineId, worker);
        if (!concurrent) rejected = true;
        tc.child(2).note("Rule stopped early due to violated assumption.");
        tc.note("}");
        continue;
      }
      tc.note("}");
      noteFailure(tc, outcome.error, `Rule ${name} failed:`);
      throw outcome.error;
    }
  }

  let level = 0;
  for (;;) {
    rejected = false;
    dataSource.startSpan(dataSource.label(STATEFUL_RULE));
    try {
      const round = dataSource.stateMachineNextRound(machineId);
      if (round === null) break;
      if (concurrent) {
        if (level !== round.concurrency) {
          level = round.concurrency;
          tc.note(`Concurrency level: ${level}`);
        }
        tc.note(
          `---------------- Round ${++step}: group ${JSON.stringify(groups[round.group])} ----------------`,
        );
        const workers = Array.from({ length: maxConcurrency }, (_, i) => {
          const worker = tc.clone();
          worker.setWorker(i);
          return worker;
        });
        const outcome = yield () =>
          joinWorkers(
            tc,
            workers.map((worker, i) => driveAsync(runRules(worker, i))),
          );
        if (!outcome.ok) throw outcome.error;
      } else {
        yield* runRules(tc, 0);
      }
    } finally {
      dataSource.stopSpan(rejected);
    }

    yield* checkInvariants(true);
  }

  if (invariants.length > 0) tc.note("Checking invariants on the final state.");
  yield* checkInvariants(false);
}

/**
 * Run a stateful test: apply randomly chosen rules of `machine` to `state`,
 * checking its invariants along the way, as described in the module
 * documentation. Call it inside a {@link test} body; the initial `state` is
 * constructed there, so every test case starts afresh.
 *
 * Rules and invariants must be synchronous — one that returns a `Promise`
 * fails the test with a `TypeError`. Use {@link runAsync} (inside
 * {@link testAsync}) for asynchronous machines.
 *
 * Throws an `Error` if `machine` has no rules or `options.stepCount` is below 1.
 *
 * @example
 * ```ts
 * hegel.test((tc) => {
 *   hegel.stateful.run(tc, stackMachine, { items: [] }, { stepCount: 200 });
 * });
 * ```
 */
export function run<S>(
  tc: TestCase,
  machine: StateMachine<S>,
  state: S,
  options?: RunOptions,
): void {
  const steps = machineSteps(tc, machine, state, options);
  let next = steps.next();
  while (!next.done) {
    let outcome: Outcome;
    try {
      const result = next.value();
      if (result instanceof Promise) {
        // The action is still running detached; the TypeError below is the
        // reported failure, so its own eventual rejection must not surface
        // as an unhandled one on top.
        result.catch(() => undefined);
        throw new TypeError(
          "a rule or invariant returned a Promise. Use stateful.runAsync (inside hegel.testAsync) for asynchronous state machines.",
        );
      }
      outcome = { ok: true };
    } catch (error: unknown) {
      outcome = { ok: false, error };
    }
    next = steps.next(outcome);
  }
}

/**
 * {@link run} for asynchronous machines. Call it inside a {@link testAsync} body.
 * Set {@link AsyncRunOptions.maxConcurrency} above 1 to allow overlapping
 * rules. Each round counts as one step, regardless of the number of rules.
 *
 * @example
 * ```ts
 * hegel.testAsync(async (tc) => {
 *   await hegel.stateful.runAsync(tc, clientMachine, { client: await connect() });
 * });
 * ```
 */
export async function runAsync<S>(
  tc: TestCase,
  machine: StateMachine<S>,
  state: S,
  options?: AsyncRunOptions,
): Promise<void> {
  await driveAsync(
    machineSteps(tc, machine, state, options, options?.minConcurrency, options?.maxConcurrency),
  );
}

async function joinWorkers(tc: TestCase, workers: Promise<void>[]): Promise<void> {
  const results = await Promise.allSettled(workers);
  const failures = results.filter((result) => result.status === "rejected");
  const failure =
    failures.find((f) => f.reason instanceof EngineError || f.reason instanceof LoopDone) ??
    failures.find((f) => f.reason instanceof StopTestError) ??
    failures.find((f) => f.reason instanceof AssumeError) ??
    failures[0];
  if (failure) {
    for (const other of failures) {
      if (other !== failure) {
        tc.note(
          `Dropped concurrent exception from worker ${results.indexOf(other)}: ${describeThrown(other.reason)}`,
        );
      }
    }
    throw failure.reason;
  }
}

async function driveAsync(steps: IterableIterator<Action, void, Outcome>): Promise<void> {
  let next = steps.next();
  while (!next.done) {
    let outcome: Outcome;
    try {
      await next.value();
      outcome = { ok: true };
    } catch (error: unknown) {
      outcome = { ok: false, error };
    }
    next = steps.next(outcome);
  }
}
