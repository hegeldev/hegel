"""Python values and timings supplied to libhegel for observed cases."""

from __future__ import annotations

import dataclasses
import gc
import json
import math
import sys
import threading
from collections import defaultdict
from time import perf_counter as _perf_counter
from time import time
from types import FrameType
from typing import Any

from hegel import _native
from hegel.observability import PredicateCounts, _predicates_to_json
from hegel.pretty import pretty_repr

_imported_at = time()
_gc_start = 0.0
_gc_cumulative_time = 0.0
_gc_lock = threading.Lock()


def _gc_callback(phase: str, info: dict[str, int]) -> None:
    global _gc_start, _gc_cumulative_time
    try:
        now = _perf_counter()
        if phase == "start":
            _gc_start = now
        elif phase == "stop" and _gc_start > 0:
            _gc_cumulative_time += now - _gc_start
    except RecursionError:
        _gc_start = 0.0


def gc_cumulative_time() -> float:
    return _gc_cumulative_time


def non_gc_time() -> float:
    return _perf_counter() - gc_cumulative_time()


def _utf8(text: str) -> str:
    return text.encode("utf-8", "backslashreplace").decode()


def _to_jsonable(value: Any, seen: frozenset[int]) -> Any:
    if isinstance(value, str):
        return _utf8(value)
    if isinstance(value, int) and abs(value) >= 2**63:
        limit = sys.float_info.max
        return float(max(-limit, min(value, limit)))
    if isinstance(value, float) and not math.isfinite(value):
        return repr(value)
    if value is None or isinstance(value, (bool, int, float)):
        return value
    if id(value) in seen:
        return "{...}" if isinstance(value, dict) else "[...]"

    ancestors = seen | {id(value)}

    def convert(item: Any) -> Any:
        return _to_jsonable(item, ancestors)

    if isinstance(value, tuple) and hasattr(value, "_asdict"):
        return convert(value._asdict())
    if isinstance(value, (list, tuple, set, frozenset)):
        return [convert(item) for item in value]
    if isinstance(value, dict):
        return {
            _utf8(key) if isinstance(key, str) else pretty_repr(key): convert(item)
            for key, item in value.items()
        }
    try:
        return convert(value.to_json())
    except Exception:
        pass
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        return {
            field.name: convert(getattr(value, field.name)) for field in dataclasses.fields(value)
        }
    if hasattr(type(value), "__attrs_attrs__"):
        return {
            field.name: convert(getattr(value, field.name)) for field in type(value).__attrs_attrs__
        }
    if (pydantic := sys.modules.get("pydantic")) and isinstance(value, pydantic.BaseModel):
        return convert(value.model_dump())
    return pretty_repr(value)


class _Observation:
    def __init__(self, *, record_case: bool) -> None:
        self.record_case = record_case
        with _gc_lock:
            if _gc_callback not in gc.callbacks:
                gc.callbacks.insert(0, _gc_callback)
        self.gc_start_time = gc_cumulative_time()
        self.arguments: dict[str, Any] = {}
        self.timing: dict[str, float] = {}
        self.counts: dict[str, int] = {}
        self.argument_keys: set[str] = set()
        self.lock = threading.Lock()
        self.predicates: defaultdict[str, PredicateCounts] = defaultdict(PredicateCounts)
        self.metadata: dict[str, Any] = {}

    def record_predicate(self, method: str, caller: FrameType, satisfied: bool) -> None:
        label = f"{method}() in {caller.f_code.co_name} (line {caller.f_lineno})"
        with self.lock:
            self.predicates[label].update_count(condition=satisfied)

    def add_time(self, key: str, seconds: float) -> None:
        with self.lock:
            self.timing[key] = self.timing.get(key, 0.0) + seconds

    def argument_key(self, name: str) -> str:
        with self.lock:
            suffix = self.counts.get(name, 0) + 1
            key = f"generate:{name}" if suffix == 1 else f"generate:{name}_{suffix}"
            while key in self.argument_keys:
                suffix += 1
                key = f"generate:{name}_{suffix}"
            self.counts[name] = suffix
            self.argument_keys.add(key)
            return key

    def record(self, key: str, value: Any) -> None:
        if self.record_case:
            self.arguments[key] = _to_jsonable(value, frozenset())

    def submit(self, handle: _native.TestCase) -> None:
        if not self.record_case:
            handle.set_observation_data("{}", json.dumps({"timing": self.timing}, allow_nan=False))
            return
        self.timing["overall:gc"] = gc_cumulative_time() - self.gc_start_time
        argv = [_utf8(arg) for arg in sys.argv]
        metadata = {
            "sys.argv": argv,
            "imported_at": _imported_at,
            "timing": self.timing,
            "predicates": _predicates_to_json(self.predicates),
            **self.metadata,
        }
        handle.set_observation_data(
            json.dumps(self.arguments, allow_nan=False), json.dumps(metadata)
        )
