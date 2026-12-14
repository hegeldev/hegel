"""Stateful testing: state machines driven by the engine, sequentially or
concurrently, and pools of values shared between their rules."""

from __future__ import annotations

import inspect
import math
import queue
import threading
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any, Generic, TypeVar, overload

from hegel import _native
from hegel._labels import combine_labels, label_from_name
from hegel._observability import non_gc_time
from hegel.errors import (
    AssumeFailed,
    InternalError,
    InvalidArgument,
    LoopDone,
    StopTest,
)
from hegel.generators.base import FILTER_ATTEMPT_LABEL, FILTER_LABEL, Generator, _name, _PrintsValue

if TYPE_CHECKING:
    from hegel._native import StateMachine as NativeMachine
    from hegel.test_case import TestCase

__all__ = [
    "ConcurrentPool",
    "Invariant",
    "Machine",
    "Pool",
    "Rule",
    "StateMachine",
    "invariant",
    "rule",
    "run_state_machine",
    "state_machine_test",
]

T = TypeVar("T")
F = TypeVar("F", bound=Callable[..., Any])

RULE_LABEL = label_from_name("hegel.stateful.rule")
VALUES_REUSABLE_LABEL = label_from_name("hegel.pool.values_reusable")
VALUES_CONSUMED_LABEL = label_from_name("hegel.pool.values_consumed")
DEFAULT_STEP_COUNT = 50
ANONYMOUS_GROUP = "<anonymous>"


@dataclass(frozen=True)
class Rule:
    """A rule of a state machine: ``apply(tc)`` performs one step.
    ``groups`` names the concurrency groups it belongs to; it runs in the
    rounds of each of them."""

    name: str
    apply: Callable[[TestCase], Any]
    groups: tuple[str, ...] = (ANONYMOUS_GROUP,)
    weight: float = 1.0


@dataclass(frozen=True)
class Invariant:
    """An invariant of a state machine: ``apply(tc)`` checks it. An
    always-run invariant is checked after every step; otherwise the engine
    samples when to check it (it always runs on the initial and final
    state). With ``pause_faults`` set, fault injection is paused around
    each check: inside `Antithesis <https://antithesis.com/>`_ the fuzzer
    stops injecting faults while the invariant runs; elsewhere the flag
    has no effect."""

    name: str
    apply: Callable[[TestCase], Any]
    always_run: bool = False
    pause_faults: bool = False


def _check_groups(name: str, groups: Iterable[str]) -> tuple[str, ...]:
    if isinstance(groups, (str, bytes)):
        raise InvalidArgument(
            f"rule {name!r}: groups={groups!r} must be a list of group names, not a string"
        )
    return tuple(str(g) for g in groups)


def _check_weight(name: str, weight: Any) -> float:
    try:
        value = float(weight)
    except (TypeError, ValueError):
        raise InvalidArgument(
            f"rule {name!r}: weight={weight!r} must be a positive number"
        ) from None
    if not (math.isfinite(value) and value > 0):
        raise InvalidArgument(f"rule {name!r}: weight={weight!r} must be finite and positive")
    return value


class Machine:
    """A state machine assembled from rule and invariant callables, inside
    a test: the function-based counterpart of :class:`StateMachine`.

    ::

        @hegel.test
        def test_stack(tc):
            stack = []
            machine = hegel.Machine(tc)
            machine.rule("push", lambda tc: stack.append(tc.draw(gs.integers())))

            @machine.rule("pop")
            def pop(tc):
                tc.assume(stack)
                stack.pop()

            @machine.invariant("bounded")
            def bounded(tc):
                assert len(stack) <= 50

            machine.run()

    Each rule and invariant takes the test case for its step, and draws
    from it. :meth:`steps`, :meth:`min_concurrency` and
    :meth:`max_concurrency` return the machine, so calls chain.

    With ``max_concurrency`` above 1 the machine runs concurrently, in
    rounds, on ``max_concurrency`` worker threads. The engine draws how
    many of them run rules in ``[min_concurrency, max_concurrency]``,
    weighted toward the maximum, and may redraw it between rounds.
    Each round, it picks one group of rules, every active worker runs a short
    sequence of that group's rules against the shared model, and the
    invariants then run on the main thread. Rules in the same group may
    overlap; rules in different groups never do; a rule in several groups
    runs in the rounds of each of them, so a ``read`` rule in both a
    ``write`` and a ``flush`` group can overlap either. A concurrent run's
    failures may not reproduce exactly, so they are confirmed by replay
    and reported with a caveat; see
    :class:`~hegel.NondeterminismStrictness`.
    """

    def __init__(self, tc: TestCase) -> None:
        self._tc = tc
        self._rules: list[Rule] = []
        self._invariants: list[Invariant] = []
        self._steps = DEFAULT_STEP_COUNT
        self._min_concurrency = 1
        self._max_concurrency = 1

    @overload
    def rule(
        self,
        name: str,
        apply: None = None,
        *,
        groups: Iterable[str] | None = None,
        weight: float = 1.0,
    ) -> Callable[[F], F]: ...

    @overload
    def rule(
        self,
        name: str,
        apply: Callable[[TestCase], Any],
        *,
        groups: Iterable[str] | None = None,
        weight: float = 1.0,
    ) -> Machine: ...

    def rule(
        self,
        name: str,
        apply: Callable[[TestCase], Any] | None = None,
        *,
        groups: Iterable[str] | None = None,
        weight: float = 1.0,
    ) -> Any:
        """Add a rule called ``name`` that runs ``apply(tc)`` as one step;
        usable as a decorator when ``apply`` is omitted.

        A rule that rejects (with :meth:`TestCase.assume
        <hegel.TestCase.assume>`) stops early without failing; rules
        should reject before they change the model. ``groups`` names the
        rule's concurrency groups: rules in the same group may overlap,
        rules in different groups never do, and a rule in several groups
        runs in the rounds of each of them (rules without one share the
        anonymous group). ``weight`` is a positive hint of how often to
        choose the rule relative to the others. A duplicate name, a
        weight that is not finite and positive, or a single string in
        place of the list of ``groups`` is an
        :class:`~hegel.InvalidArgument`; so are an empty ``groups`` and
        one that repeats a group, which the engine reports when the
        machine runs.
        """

        def add(fn: Callable[[TestCase], Any]) -> Callable[[TestCase], Any]:
            if any(r.name == name for r in self._rules):
                raise InvalidArgument(f"duplicate rule name {name!r}")
            self._rules.append(
                Rule(
                    name,
                    fn,
                    (ANONYMOUS_GROUP,) if groups is None else _check_groups(name, groups),
                    _check_weight(name, weight),
                )
            )
            return fn

        if apply is None:
            return add
        add(apply)
        return self

    @overload
    def invariant(
        self,
        name: str,
        apply: None = None,
        *,
        always_run: bool = False,
        pause_faults: bool = False,
    ) -> Callable[[F], F]: ...

    @overload
    def invariant(
        self,
        name: str,
        apply: Callable[[TestCase], Any],
        *,
        always_run: bool = False,
        pause_faults: bool = False,
    ) -> Machine: ...

    def invariant(
        self,
        name: str,
        apply: Callable[[TestCase], Any] | None = None,
        *,
        always_run: bool = False,
        pause_faults: bool = False,
    ) -> Any:
        """Add an invariant called ``name``, checked by ``apply(tc)``;
        usable as a decorator when ``apply`` is omitted.

        Every invariant runs on the initial and final state. Hegel samples
        invariants at intermediate steps. Set ``always_run`` to check the
        invariant after every step. With ``pause_faults`` set, fault
        injection is paused for the duration of each check:
        inside `Antithesis <https://antithesis.com/>`_ the fuzzer stops
        injecting faults while the invariant runs, so it observes the
        system under test without a fault landing in the middle of the
        check; elsewhere the flag has no effect. A duplicate name is an
        :class:`~hegel.InvalidArgument`.
        """

        def add(fn: Callable[[TestCase], Any]) -> Callable[[TestCase], Any]:
            if any(i.name == name for i in self._invariants):
                raise InvalidArgument(f"duplicate invariant name {name!r}")
            self._invariants.append(Invariant(name, fn, bool(always_run), bool(pause_faults)))
            return fn

        if apply is None:
            return add
        add(apply)
        return self

    def steps(self, step_count: int) -> Machine:
        """Set the number of steps per test case (default 50): every test
        case runs at least one and at most ``step_count``, most run them
        all, and shrinking shortens a failing one. A step is one completed
        rule (one that rejects does not count) or, for a concurrent
        machine, one round. Returns the machine."""
        if not isinstance(step_count, int) or step_count < 1:
            raise InvalidArgument(f"steps={step_count!r} must be a positive integer")
        self._steps = step_count
        return self

    def min_concurrency(self, n: int) -> Machine:
        """Set the fewest worker threads a concurrent run uses (default 1).
        Returns the machine."""
        if not isinstance(n, int) or n < 1:
            raise InvalidArgument(f"min_concurrency={n!r} must be a positive integer")
        self._min_concurrency = n
        return self

    def max_concurrency(self, n: int) -> Machine:
        """Set the most worker threads a run uses (default 1, sequential).
        Above 1 the machine runs concurrently. Returns the machine."""
        if not isinstance(n, int) or n < 1:
            raise InvalidArgument(f"max_concurrency={n!r} must be a positive integer")
        self._max_concurrency = n
        return self

    def run(self) -> None:
        """Run the machine on this test case: invariants on the initial
        state, then steps chosen by the engine, then invariants on the
        final state. The failure report lists each step's rule and draws.
        A machine with no rules, or with ``min_concurrency`` above
        ``max_concurrency``, is an :class:`~hegel.InvalidArgument`."""
        if not self._rules:
            raise InvalidArgument("a state machine needs at least one rule")
        if self._min_concurrency > self._max_concurrency:
            raise InvalidArgument("min_concurrency must not exceed max_concurrency")
        if self._max_concurrency > 1:
            _run_concurrent(
                self._tc,
                self._rules,
                self._invariants,
                self._min_concurrency,
                self._max_concurrency,
                self._steps,
            )
        else:
            _run_sequential(self._tc, self._rules, self._invariants, self._steps)


# -- the engine protocol ----------------------------------------------------


def _note_trailer(tc: TestCase, exception: BaseException, trailer: str) -> None:
    if not isinstance(exception, (AssumeFailed, StopTest)):
        tc.note(trailer)


def _apply_step(tc: TestCase, step: Rule | Invariant) -> None:
    child = tc._child(2)
    observation = tc._global.observation
    if observation is None:
        step.apply(child)
        return
    if isinstance(step, Rule):
        kind = "rule"
        child._draw_state.rule_timing_key = f"generate:rule:{step.name}"
    else:
        kind = "invariant"
    started = non_gc_time()
    try:
        step.apply(child)
    finally:
        elapsed = non_gc_time() - started - child._draw_state.draw_time
        observation.add_time(f"execute:{kind}:{step.name}", max(0.0, elapsed))


def _next_rule(tc: TestCase, machine: NativeMachine, worker: int, rules: list[Rule]) -> Rule | None:
    observation = tc._global.observation
    if observation is not None:
        started = non_gc_time()
    index = machine.next_rule(tc._handle, worker)
    if index is None:
        return None
    if not 0 <= index < len(rules):  # nocov
        raise InternalError(f"state_machine_next_rule returned out-of-range rule index {index}")
    rule = rules[index]
    if observation is not None:
        observation.add_time(f"generate:rule:{rule.name}", non_gc_time() - started)
    return rule


def _check_invariants(
    tc: TestCase,
    invariants: list[Invariant],
    machine: NativeMachine | None,
) -> None:
    for index, inv in enumerate(invariants):
        if machine is not None and not machine.should_check_invariant(tc._handle, index):
            continue
        try:
            _apply_invariant(tc, inv)
        except BaseException as exception:
            _note_trailer(tc, exception, f"Invariant {inv.name} failed:")
            raise


def _apply_invariant(tc: TestCase, inv: Invariant) -> None:
    if not inv.pause_faults:
        _apply_step(tc, inv)
        return
    tc._handle.pause_faults()
    try:
        _apply_step(tc, inv)
    finally:
        tc._handle.unpause_faults()


def _register_machine(
    tc: TestCase,
    rules: list[tuple[Rule, list[int]]],
    invariants: list[Invariant],
    min_concurrency: int,
    max_concurrency: int,
    step_count: int,
) -> NativeMachine:
    """Create an engine state machine and declare every rule (with its
    concurrency-group ids) and invariant in order, so the engine's indices
    are positions in ``rules`` and ``invariants``. The caller starts it."""
    machine = tc._handle.new_state_machine(min_concurrency, max_concurrency, step_count)
    for rule, groups in rules:
        machine.add_rule(tc._handle, rule.name, rule.weight, groups)
    for inv in invariants:
        machine.add_invariant(tc._handle, inv.name, inv.always_run)
    return machine


def _run_sequential(
    tc: TestCase,
    rules: list[Rule],
    invariants: list[Invariant],
    step_count: int,
) -> None:
    machine = _register_machine(tc, [(r, [0]) for r in rules], invariants, 1, 1, step_count)
    tc._generation_step("state_machine", machine.start)
    if invariants:
        tc.note("Checking invariants on the initial state.")
    _check_invariants(tc, invariants, None)
    steps_attempted = 0
    while True:
        tc.start_span(RULE_LABEL)
        if tc._generation_step("state_machine", machine.next_group) is None:
            tc.stop_span(False)
            break
        round_rejected = False
        while (current := _next_rule(tc, machine, 0, rules)) is not None:
            tc.note(f"Step {steps_attempted + 1}: {current.name} {{")
            steps_attempted += 1
            try:
                _apply_step(tc, current)
            except AssumeFailed:
                machine.rule_rejected(tc._handle, 0)
                round_rejected = True
                tc._child(2).note("Rule stopped early due to violated assumption.")
                tc.note("}")
            except BaseException as exception:
                tc.note("}")
                _note_trailer(tc, exception, f"Rule {current.name} failed:")
                tc.stop_span(False)
                raise
            else:
                tc.note("}")
        tc.stop_span(round_rejected)
        _check_invariants(tc, invariants, machine)
    if invariants:
        tc.note("Checking invariants on the final state.")
    _check_invariants(tc, invariants, None)


class _Event:
    __slots__ = ("exception", "kind")

    def __init__(self, kind: str, exception: BaseException | None = None) -> None:
        self.kind = kind
        self.exception = exception


def _classify(exception: BaseException) -> _Event:
    if isinstance(exception, AssumeFailed):
        return _Event("invalid")
    if isinstance(exception, StopTest):
        return _Event("overrun")
    if isinstance(exception, (InvalidArgument, InternalError, LoopDone)):
        return _Event("control", exception)
    return _Event("panicked", exception)


def _worker_round(worker: int, tc: TestCase, rules: list[Rule], machine: NativeMachine) -> _Event:
    while True:
        try:
            current = _next_rule(tc, machine, worker, rules)
        except BaseException as exception:  # nocov - the engine abandoned the case
            return _classify(exception)
        if current is None:
            return _Event("done")
        tc.note(f"Rule: {current.name} {{")
        try:
            _apply_step(tc, current)
        except BaseException as exception:
            event = _classify(exception)
            if event.kind == "invalid":
                try:
                    machine.rule_rejected(tc._handle, worker)
                except BaseException as rejected:  # nocov - the engine abandoned the case
                    tc.note("}")
                    return _classify(rejected)
                tc._child(2).note("Rule stopped early due to violated assumption.")
                tc.note("}")
                continue
            tc.note("}")
            if event.kind == "panicked":
                tc.note(f"Rule {current.name} failed:")
            return event
        tc.note("}")


def _worker_loop(
    worker: int,
    rules: list[Rule],
    machine: NativeMachine,
    rounds: queue.Queue[TestCase | None],
    events: queue.Queue[_Event],
) -> None:
    while True:
        tc = rounds.get()
        if tc is None:
            return
        try:
            event = _worker_round(worker, tc, rules, machine)
        except BaseException as exception:  # nocov
            event = _Event(
                "control", InternalError(f"worker {worker} failed unexpectedly: {exception!r}")
            )
        events.put(event)


def _resolve_round(events: list[_Event], tc: TestCase) -> None:
    control: BaseException | None = None
    saw_overrun = False
    saw_invalid = False
    panics: list[tuple[int, BaseException]] = []
    for worker, event in enumerate(events):
        if event.kind == "invalid":
            saw_invalid = True
        elif event.kind == "overrun":
            saw_overrun = True
        elif event.kind == "control":
            if control is None:
                control = event.exception
        elif event.kind == "panicked":
            panics.append((worker, event.exception))  # type: ignore[arg-type]
        elif event.kind == "died":
            if control is None:
                control = InternalError(
                    f"Internal error in hegel: concurrent stateful worker {worker} exited "
                    "without reporting an outcome. This is a bug in hegel itself; please "
                    "report it at https://github.com/hegeldev/hegel/issues"
                )

    def note_dropped(dropped: list[tuple[int, BaseException]]) -> None:
        for worker, exception in dropped:
            tc.note(
                f"Dropped concurrent exception from worker {worker}: "
                f"{type(exception).__name__}: {exception}"
            )

    if control is not None:
        raise control
    if saw_overrun or saw_invalid:
        note_dropped(panics)
        if saw_overrun:
            raise StopTest()
        raise AssumeFailed()
    if panics:
        note_dropped(panics[1:])
        raise panics[0][1]


def _run_concurrent(
    tc: TestCase,
    rules: list[Rule],
    invariants: list[Invariant],
    min_concurrency: int,
    max_concurrency: int,
    step_count: int,
) -> None:
    group_names: list[str] = []
    rule_specs: list[tuple[Rule, list[int]]] = []
    for r in rules:
        for g in r.groups:
            if g not in group_names:
                group_names.append(g)
        rule_specs.append((r, [group_names.index(g) for g in r.groups]))
    machine = _register_machine(
        tc, rule_specs, invariants, min_concurrency, max_concurrency, step_count
    )
    concurrency = tc._generation_step("state_machine", machine.start)
    if invariants:
        tc.note("Checking invariants on the initial state.")
    _check_invariants(tc, invariants, None)

    round_queues: list[queue.Queue[TestCase | None]] = []
    event_queues: list[queue.Queue[_Event]] = []
    threads: list[threading.Thread] = []
    for worker in range(concurrency):
        rounds: queue.Queue[TestCase | None] = queue.Queue()
        outcomes: queue.Queue[_Event] = queue.Queue()
        round_queues.append(rounds)
        event_queues.append(outcomes)
        thread = threading.Thread(
            target=_worker_loop,
            args=(worker, rules, machine, rounds, outcomes),
            name=f"hegel-worker-{worker}",
            daemon=True,
        )
        threads.append(thread)
        thread.start()
    try:
        round_number = 0
        noted_level = None
        while (round_ := tc._generation_step("state_machine", machine.next_group)) is not None:
            group, level = round_
            if not 0 <= group < len(group_names):  # nocov
                raise InternalError(f"state_machine_next_group returned unknown group id {group}")
            round_number += 1
            if level != noted_level:
                tc.note(f"Concurrency level: {level}")
                noted_level = level
            name = group_names[group]
            tc.note(f'---------------- Round {round_number}: group "{name}" ----------------')
            for worker, rounds in enumerate(round_queues):
                worker_tc = tc.clone()
                worker_tc.set_worker(worker)
                rounds.put(worker_tc)
            events: list[_Event] = []
            for worker, event_queue in enumerate(event_queues):
                if not threads[worker].is_alive() and event_queue.empty():  # nocov
                    events.append(_Event("died"))
                else:
                    events.append(event_queue.get())
            _resolve_round(events, tc)
            _check_invariants(tc, invariants, machine)
        if invariants:
            tc.note("Checking invariants on the final state.")
        _check_invariants(tc, invariants, None)
    finally:
        for rounds in round_queues:
            rounds.put(None)
        for thread in threads:
            thread.join()


# -- class-based machines ---------------------------------------------------


def _check_step_method(kind: str, method: Callable[..., Any]) -> None:
    """A rule or invariant method must be synchronous and take the
    instance and the test case."""
    if not callable(method):
        raise InvalidArgument(f"@hegel.{kind} must decorate a method, not {method!r}")
    name = getattr(method, "__name__", repr(method))
    if inspect.iscoroutinefunction(method):
        raise InvalidArgument(f"{kind} {name} is async, and Hegel does not run async steps")
    try:
        inspect.signature(method).bind(None, None)
    except TypeError:
        raise InvalidArgument(
            f"{kind} {name} must take the instance and the test case: def {name}(self, tc)"
        ) from None
    except ValueError:  # nocov - a builtin without a signature
        pass


@overload
def rule(
    fn: F,
    *,
    groups: Iterable[str] | None = None,
    weight: float = 1.0,
    name: str | None = None,
) -> F: ...


@overload
def rule(
    fn: None = None,
    *,
    groups: Iterable[str] | None = None,
    weight: float = 1.0,
    name: str | None = None,
) -> Callable[[F], F]: ...


def rule(
    fn: Callable[..., Any] | None = None,
    *,
    groups: Iterable[str] | None = None,
    weight: float = 1.0,
    name: str | None = None,
) -> Any:
    """Mark a :class:`StateMachine` method as a rule: one step the engine
    may choose to run. The method takes the test case and draws whatever
    the step needs::

        @hegel.rule()
        def push(self, tc):
            self.stack.append(tc.draw(gs.integers()))

    Usable as ``@hegel.rule`` or ``@hegel.rule(...)``. ``name`` replaces
    the method name in the failure report; ``groups`` and ``weight`` are
    as for :meth:`Machine.rule`. A rule's precondition is a
    :meth:`TestCase.assume <hegel.TestCase.assume>` at its top.
    """

    def decorate(method: Callable[..., Any]) -> Callable[..., Any]:
        _check_step_method("rule", method)
        rule_name = name or method.__name__
        method._hegel_rule = {  # type: ignore[attr-defined]
            "groups": None if groups is None else _check_groups(rule_name, groups),
            "weight": _check_weight(rule_name, weight),
            "name": rule_name,
        }
        return method

    return decorate if fn is None else decorate(fn)


@overload
def invariant(
    fn: F,
    *,
    always_run: bool = False,
    pause_faults: bool = False,
    name: str | None = None,
) -> F: ...


@overload
def invariant(
    fn: None = None,
    *,
    always_run: bool = False,
    pause_faults: bool = False,
    name: str | None = None,
) -> Callable[[F], F]: ...


def invariant(
    fn: Callable[..., Any] | None = None,
    *,
    always_run: bool = False,
    pause_faults: bool = False,
    name: str | None = None,
) -> Any:
    """Mark a :class:`StateMachine` method as an invariant: a check of the
    machine's state that fails by raising. The method takes the test case:
    ``def valid(self, tc)``.

    Every invariant runs on the initial and final state. Hegel samples
    invariants at intermediate steps. Set ``always_run=True`` to check the
    invariant after every step. With ``pause_faults=True``, fault
    injection is paused for the duration of each check: inside
    `Antithesis <https://antithesis.com/>`_ the fuzzer
    stops injecting faults while the invariant runs; elsewhere the flag
    has no effect. Usable as ``@hegel.invariant`` or
    ``@hegel.invariant(...)``; ``name`` replaces the method name in the
    failure report.
    """

    def decorate(method: Callable[..., Any]) -> Callable[..., Any]:
        _check_step_method("invariant", method)
        method._hegel_invariant = {  # type: ignore[attr-defined]
            "always_run": bool(always_run),
            "pause_faults": bool(pause_faults),
            "name": name or method.__name__,
        }
        return method

    return decorate if fn is None else decorate(fn)


class StateMachine:
    """Base class for class-based state machines.

    A state machine test checks a system through sequences of operations:
    each test case runs a sequence of rules chosen by the engine, checking
    the invariants along the way, and a failure is shrunk to a short
    sequence of steps. Rules and invariants are methods decorated with
    :func:`rule` and :func:`invariant`; each takes the test case for its
    step. The class attributes ``steps``, ``min_concurrency`` and
    ``max_concurrency`` configure the run, as the :class:`Machine`
    methods of the same names do; with ``max_concurrency > 1`` the rules
    run on worker threads against the shared instance. A fresh instance is
    made for every test case: ``__init__`` takes either no arguments or
    just the test case, to draw the initial state from.

    ::

        class Counter(hegel.StateMachine):
            def __init__(self):
                self.count = 0

            @hegel.rule()
            def incr(self, tc):
                n = tc.draw(gs.integers(min_value=1, max_value=10))
                self.count += n

            @hegel.invariant()
            def non_negative(self, tc):
                assert self.count >= 0

        test_counter = hegel.state_machine_test(Counter)
    """

    steps: int = DEFAULT_STEP_COUNT
    min_concurrency: int = 1
    max_concurrency: int = 1

    @classmethod
    def _rules(cls) -> list[tuple[str, dict[str, Any]]]:
        found: dict[str, dict[str, Any]] = {}
        for klass in reversed(cls.__mro__):
            for attr, value in vars(klass).items():
                spec = getattr(value, "_hegel_rule", None)
                if spec is not None:
                    found[attr] = spec
        return list(found.items())

    @classmethod
    def _invariants(cls) -> list[tuple[str, dict[str, Any]]]:
        found: dict[str, dict[str, Any]] = {}
        for klass in reversed(cls.__mro__):
            for attr, value in vars(klass).items():
                spec = getattr(value, "_hegel_invariant", None)
                if spec is not None:
                    found[attr] = spec
        return list(found.items())

    def build_machine(self, tc: TestCase) -> Machine:
        """The :class:`Machine` this instance runs as, with its rules,
        invariants and class settings."""
        machine = Machine(tc)
        for attr, spec in self._rules():
            machine.rule(
                spec["name"], getattr(self, attr), groups=spec["groups"], weight=spec["weight"]
            )
        for attr, spec in self._invariants():
            machine.invariant(
                spec["name"],
                getattr(self, attr),
                always_run=spec["always_run"],
                pause_faults=spec["pause_faults"],
            )
        machine.steps(self.steps)
        machine.min_concurrency(self.min_concurrency)
        machine.max_concurrency(self.max_concurrency)
        return machine


def run_state_machine(
    tc: TestCase, machine: type[StateMachine] | StateMachine | Machine, **overrides: Any
) -> None:
    """Run a state machine on ``tc``: a :class:`Machine`, a
    :class:`StateMachine` instance, or a class to instantiate (with ``tc``
    if its constructor accepts one). ``steps``, ``min_concurrency`` and
    ``max_concurrency`` may be overridden; any other keyword is an
    :class:`~hegel.InvalidArgument`. Use it to run a machine from inside a
    :func:`~hegel.test`, after other setup::

        @hegel.test
        def test_counter(tc):
            hegel.run_state_machine(tc, Counter, steps=100)
    """
    if isinstance(machine, Machine):
        built = machine
    else:
        instance = _instantiate(machine, tc) if isinstance(machine, type) else machine
        if not isinstance(instance, StateMachine):
            raise InvalidArgument(f"{machine!r} is not a StateMachine")
        built = instance.build_machine(tc)
    _apply_overrides(built, overrides)
    built.run()


def _apply_overrides(machine: Machine, overrides: dict[str, Any]) -> None:
    for key, value in overrides.items():
        if key == "steps":
            machine.steps(value)
        elif key == "min_concurrency":
            machine.min_concurrency(value)
        elif key == "max_concurrency":
            machine.max_concurrency(value)
        else:
            raise InvalidArgument(f"unknown state machine option {key!r}")


def _instantiate(cls: type[StateMachine], tc: TestCase) -> StateMachine:
    try:
        signature = inspect.signature(cls)
    except (TypeError, ValueError):  # nocov
        return cls()
    if not signature.parameters:
        return cls()
    try:
        signature.bind(tc)
    except TypeError:
        raise InvalidArgument(
            f"{cls.__name__}.__init__ must take no arguments, or only the test case"
        ) from None
    return cls(tc)  # type: ignore[call-arg]


def state_machine_test(machine: type[StateMachine], **settings: Any) -> Callable[..., None]:
    """A test function that runs ``machine``, a :class:`StateMachine`
    subclass, for pytest to collect when assigned to a ``test_`` name::

        test_counter = hegel.state_machine_test(Counter, test_cases=200)

    Keyword arguments are settings, as for :func:`~hegel.test`. A failure
    report says how to replay the failure by wrapping this call in
    :func:`~hegel.reproduce_failure`.
    """
    from hegel.runner import test

    def run_machine(tc: TestCase) -> None:
        run_state_machine(tc, machine)

    run_machine.__name__ = f"test_{machine.__name__}"
    run_machine.__qualname__ = run_machine.__name__
    run_machine.__module__ = machine.__module__
    run_machine.hegel_reproducer = lambda blob: (  # type: ignore[attr-defined]
        "To reproduce this failure, wrap the state machine test:\n"
        f'    hegel.reproduce_failure("{blob}")(hegel.state_machine_test({machine.__name__}))'
    )
    return test(**settings)(run_machine) if settings else test(run_machine)


# -- pools ------------------------------------------------------------------


class _PoolValues(_PrintsValue[T]):
    def __init__(self, pool: Pool[T], consume: bool) -> None:
        self.pool = pool
        self.consume = consume
        self.label = VALUES_CONSUMED_LABEL if consume else VALUES_REUSABLE_LABEL

    def do_draw(self, tc: TestCase) -> T:
        return self.pool._draw(tc, self.consume)

    def filter(self, predicate: Callable[[T], Any]) -> Generator[T]:
        """A filtered consuming draw consumes only the value it yields;
        see :class:`_FilteredPoolValues`. A reusable draw has nothing to
        undo, so it filters like any other generator."""
        if not self.consume:
            return super().filter(predicate)
        return _FilteredPoolValues(self.pool, [predicate])

    def __repr__(self) -> str:
        return f"{self.pool!r}.{'values_consumed' if self.consume else 'values_reusable'}()"


FILTER_ATTEMPTS = _native.FILTER_ATTEMPTS


class _FilteredPoolValues(_PrintsValue[T]):
    """``values_consumed().filter(...)``: each attempt consumes an
    engine-chosen value and tests it while it is still in the pool, so a
    rejected value never leaves the pool's map. Rejected values stay
    consumed until the attempts are over, so no attempt draws the same
    value twice, and are then all put back; only the accepted value is
    consumed. The attempts stop early once every value left has been
    rejected, and the draw then rejects the test case as a filter whose
    attempts run out does."""

    def __init__(self, pool: Pool[T], predicates: list[Callable[[T], Any]]) -> None:
        self.pool = pool
        self.predicates = predicates
        self.label = combine_labels([FILTER_LABEL, VALUES_CONSUMED_LABEL])

    def filter(self, predicate: Callable[[T], Any]) -> Generator[T]:
        return _FilteredPoolValues(self.pool, [*self.predicates, predicate])

    def _accepts(self, value: T) -> bool:
        return all(p(value) for p in self.predicates)

    def do_draw(self, tc: TestCase) -> T:
        return self.pool._draw_filtered(tc, self._accepts)

    def __repr__(self) -> str:
        return f"{self.pool!r}.values_consumed()" + "".join(
            f".filter({_name(p)})" for p in self.predicates
        )


_REJECTED = object()
_EXHAUSTED = object()


class Pool(Generic[T]):
    """A pool of values a stateful test accumulates, with generators that
    draw from it: :meth:`values_reusable` leaves the value in the pool,
    :meth:`values_consumed` removes it. Drawing from an empty pool rejects
    the test case (so the rule stops early).

    The engine tracks which value is drawn, so shrinking keeps the values
    a failure depends on and drops the rest; it shrinks toward values
    added earlier. Create the pool from the test case, typically in the
    machine's ``__init__``::

        class Files(hegel.StateMachine):
            def __init__(self, tc):
                self.handles = hegel.Pool(tc)

            @hegel.rule()
            def open(self, tc):
                self.handles.add(open_file(tc.draw(gs.text(min_size=1))))

            @hegel.rule()
            def close(self, tc):
                tc.draw(self.handles.values_consumed()).close()

    ``len(pool)`` is the number of values in it.
    """

    def __init__(self, tc: TestCase) -> None:
        self._tc = tc
        self._handle = tc._handle.new_pool()
        self._values: dict[int, T] = {}

    def __len__(self) -> int:
        return len(self._values)

    @property
    def is_empty(self) -> bool:
        """Whether the pool has no values."""
        return not self._values

    def add(self, value: T, tc: TestCase | None = None) -> None:
        """Add ``value`` to the pool. ``tc`` is the test case of the step
        adding it, by default the one the pool was created with."""
        handle = (tc or self._tc)._handle
        variable_id = self._handle.add(handle)
        if variable_id in self._values:  # nocov
            raise InternalError("unexpected variable id in pool")
        self._values[variable_id] = value

    def values_reusable(self) -> Generator[T]:
        """A generator of the pool's values that leaves the drawn value in
        the pool."""
        return _PoolValues(self, False)

    def values_consumed(self) -> Generator[T]:
        """A generator of the pool's values that removes the drawn value
        from the pool, for values a step uses up (a handle it closes, say).
        The value is removed as soon as it is drawn, even if the step then
        rejects. Filtering it removes only the value that passes."""
        return _PoolValues(self, True)

    def _draw(self, tc: TestCase, consume: bool) -> T:
        tc.assume(self._values)
        variable_id = self._handle.generate(tc._handle, consume)
        if consume:
            return self._values.pop(variable_id)
        return self._values[variable_id]

    def _draw_filtered(self, tc: TestCase, accepts: Callable[[T], bool]) -> T:
        """A consuming draw of a value ``accepts``; see :class:`_FilteredPoolValues`.
        The ids the attempts rejected are put back however the attempts end,
        including by an error from the engine or the predicate."""
        rejected: list[int] = []
        try:
            for _ in range(FILTER_ATTEMPTS):
                outcome = self._filtered_attempt(tc, accepts, rejected)
                if outcome is _EXHAUSTED:
                    break
                if outcome is not _REJECTED:
                    return outcome
        finally:
            for variable_id in rejected:
                self._handle.restore(tc._handle, variable_id)
        tc._reject()

    def _filtered_attempt(
        self, tc: TestCase, accepts: Callable[[T], bool], rejected: list[int]
    ) -> Any:
        """One attempt: the accepted value, removed from the pool, or
        ``_REJECTED`` (its id left in ``rejected``), or ``_EXHAUSTED``
        when every value left has already been rejected. The attempt is a
        span of its own, closed as discarded on rejection."""
        if len(self._values) == len(rejected):
            return _EXHAUSTED
        tc.start_span(FILTER_ATTEMPT_LABEL)
        tc.start_span(VALUES_CONSUMED_LABEL)
        variable_id = self._handle.generate(tc._handle, True)
        tc.stop_span(False)
        # Counted as rejected until the predicate accepts it, so a predicate
        # that raises (``tc.reject()``, say) leaves the value to be restored.
        rejected.append(variable_id)
        if accepts(self._values[variable_id]):
            rejected.pop()
            tc.stop_span(False)
            return self._values.pop(variable_id)
        tc.stop_span(True)
        return _REJECTED

    def __repr__(self) -> str:
        return f"Pool({len(self._values)} values)"


class ConcurrentPool(Pool[T]):
    """A :class:`Pool` safe to share between the worker threads of a
    concurrent state machine. :meth:`add` must be given the worker's test
    case (the one the rule received), or it is an
    :class:`~hegel.InvalidArgument`."""

    def __init__(self, tc: TestCase) -> None:
        super().__init__(tc)
        self._lock = threading.Lock()

    def __len__(self) -> int:
        with self._lock:
            return len(self._values)

    @property
    def is_empty(self) -> bool:
        with self._lock:
            return not self._values

    def add(self, value: T, tc: TestCase | None = None) -> None:
        if tc is None:
            raise InvalidArgument("ConcurrentPool.add needs the worker's test case: add(value, tc)")
        with self._lock:
            variable_id = self._handle.add(tc._handle)
            if variable_id in self._values:  # nocov
                raise InternalError("unexpected variable id in pool")
            self._values[variable_id] = value

    def _draw(self, tc: TestCase, consume: bool) -> T:
        with self._lock:
            if not self._values:
                tc.reject()
            variable_id = self._handle.generate(tc._handle, consume)
            if consume:
                return self._values.pop(variable_id)
            return self._values[variable_id]

    def _filtered_attempt(
        self, tc: TestCase, accepts: Callable[[T], bool], rejected: list[int]
    ) -> Any:
        """Holds the lock from the engine draw to the map lookup, as
        ``_draw`` does, so the predicate runs under it. Other workers'
        attempts may hold rejected values in the map, so the engine's pool
        can be empty when the map is not; that rejects the test case the
        way an empty pool does."""
        with self._lock:
            return super()._filtered_attempt(tc, accepts, rejected)

    def __repr__(self) -> str:
        return f"ConcurrentPool({len(self)} values)"
