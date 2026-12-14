"""Collect observations from Hegel runs in Python."""

from __future__ import annotations

import json
import threading
from collections.abc import Callable, Iterator
from contextlib import AbstractContextManager, contextmanager
from dataclasses import dataclass, fields
from typing import Any, Literal, cast, overload

from hegel import _native
from hegel.errors import InvalidArgument


@dataclass(slots=True, frozen=False)
class PredicateCounts:
    """Evaluations of one assumption or rejection site in a single test case."""

    satisfied: int = 0
    unsatisfied: int = 0

    def update_count(self, *, condition: bool) -> None:
        if condition:
            self.satisfied += 1
        else:
            self.unsatisfied += 1


def _predicates_to_json(predicates: dict[str, PredicateCounts]) -> dict[str, dict[str, int]]:
    return {
        label: {"satisfied": counts.satisfied, "unsatisfied": counts.unsatisfied}
        for label, counts in predicates.items()
    }


@dataclass(frozen=True, slots=True)
class ObservationMetadata:
    """Details of a test case, including its notes, phase and optional shrink step."""

    traceback: str | None
    reproduction_blob: str | None
    notes: list[str]
    predicates: dict[str, PredicateCounts]
    backend: dict[str, Any]
    sys_argv: list[str]
    os_getpid: int
    imported_at: float
    data_status: int
    phase: str | None
    interesting_origin: str | None
    status_reason_location: str | None
    choice_nodes: list[dict[str, Any]] | None
    choice_spans: list[list[Any]] | None
    shrink: dict[str, Any] | None = None

    def to_json(self) -> dict[str, Any]:
        """Return the metadata with the field names used in JSON Lines files."""
        data = {field.name: getattr(self, field.name) for field in fields(self)}
        data["predicates"] = _predicates_to_json(self.predicates)
        data["sys.argv"] = data.pop("sys_argv")
        data["os.getpid()"] = data.pop("os_getpid")
        if self.shrink is None:
            del data["shrink"]
        return data


@dataclass(frozen=True, slots=True)
class _BaseObservation:
    type: Literal["test_case", "info"]
    property: str
    run_start: float


@dataclass(frozen=True, slots=True)
class InfoObservation(_BaseObservation):
    """A run summary with a title and statistics in ``content``."""

    type: Literal["info"]
    title: str
    content: str


@dataclass(frozen=True, slots=True)
class TestCaseObservation(_BaseObservation):
    """One generated, reused, targeted or shrunk test case."""

    __test__ = False
    type: Literal["test_case"]
    status: Literal["gave_up", "passed", "failed"]
    status_reason: str
    representation: str
    arguments: dict[str, Any]
    how_generated: str
    features: dict[str, Any]
    coverage: dict[str, list[int]] | None
    timing: dict[str, float]
    metadata: ObservationMetadata


Observation = TestCaseObservation | InfoObservation
_Callback = Callable[[Observation], None]
_AllThreadsCallback = Callable[[Observation, int], None]
_listeners: list[
    tuple[_Callback | _AllThreadsCallback, int | None, _native.ObservationListener]
] = []
_lock = threading.RLock()


def _decode(line: str) -> Observation:
    data = json.loads(line)
    if data["type"] == "info":
        return InfoObservation(**data)
    metadata = data["metadata"]
    metadata["sys_argv"] = metadata.pop("sys.argv")
    metadata["os_getpid"] = metadata.pop("os.getpid()")
    metadata["predicates"] = {
        label: PredicateCounts(**counts) for label, counts in metadata["predicates"].items()
    }
    data["metadata"] = ObservationMetadata(**metadata)
    return TestCaseObservation(**data)


def add_observability_callback(
    callback: _Callback | _AllThreadsCallback, /, *, all_threads: bool = False
) -> None:
    """Register a callback until :func:`remove_observability_callback` removes it.

    The callback takes the same arguments as for :func:`observe`.
    """
    if not callable(callback):
        raise InvalidArgument("An observation callback must be callable")

    def deliver(line: str) -> None:
        observation = _decode(line)
        if all_threads:
            cast(_AllThreadsCallback, callback)(observation, threading.get_ident())
        else:
            cast(_Callback, callback)(observation)

    with _lock:
        listener = _native.ObservationListener(deliver, all_threads)
        _listeners.append((callback, None if all_threads else threading.get_ident(), listener))


def remove_observability_callback(callback: _Callback | _AllThreadsCallback, /) -> None:
    """Remove one registration each for the current thread and for all threads.

    Removing an unregistered callback has no effect.
    """
    with _lock:
        for scope in (None, threading.get_ident()):
            for index, (registered, thread, listener) in enumerate(_listeners):
                if thread == scope and registered == callback:
                    listener.remove()
                    _listeners.pop(index)
                    break


def observability_enabled() -> bool:
    """Return whether any Python observation callback is registered on any thread."""
    with _lock:
        return bool(_listeners)


@overload
def observe(
    callback: _Callback, *, all_threads: Literal[False] = False
) -> AbstractContextManager[None]: ...


@overload
def observe(
    callback: _AllThreadsCallback, *, all_threads: Literal[True]
) -> AbstractContextManager[None]: ...


@contextmanager
def observe(
    callback: _Callback | _AllThreadsCallback, *, all_threads: bool = False
) -> Iterator[None]:
    """Receive observations from runs inside the context, independently of file output.

    On the current thread, ``callback(observation)`` receives a frozen
    :class:`TestCaseObservation` for each observed case and an
    :class:`InfoObservation` for the run summary. With ``all_threads=True``,
    Hegel calls ``callback(observation, thread_id)`` on the producing thread,
    passing its :func:`threading.get_ident` value. Callbacks may then run
    concurrently and an in-flight callback may finish after the context
    exits. Exceptions are reported through :func:`sys.unraisablehook`.
    """
    add_observability_callback(callback, all_threads=all_threads)
    try:
        yield
    finally:
        remove_observability_callback(callback)
