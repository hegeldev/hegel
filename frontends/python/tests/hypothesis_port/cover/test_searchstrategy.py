# This file is part of Hypothesis, which may be found at
# https://github.com/HypothesisWorks/hypothesis/
#
# Copyright the Hypothesis Authors.
# Individual contributors are listed in AUTHORS.rst and the git log.
#
# This Source Code Form is subject to the terms of the Mozilla Public License,
# v. 2.0. If a copy of the MPL was not distributed with this file, You can
# obtain one at https://mozilla.org/MPL/2.0/.

# Dropped from the Hypothesis original: test_just_strategy_does_not_draw,
# test_none_strategy_does_not_draw, test_deferred_strategy_draw (ConjectureData
# internals); test_use_of_global_random_is_deprecated_in_given,
# test_use_of_global_random_is_deprecated_in_interactive_draws (deprecation
# warnings).
# test_one_of_is_not_empty_when_an_operand_has_values (no is_empty).

import functools
import sys
from collections import defaultdict, namedtuple
from dataclasses import dataclass
from types import SimpleNamespace
from typing import Any

import pytest

import hegel
from hegel import generators as gs
from hegel.errors import InvalidArgument, Unsatisfiable
from tests.hypothesis_port.common.debug import assert_simple_property, check_can_generate_examples


def test_or_errors_when_given_non_generator():
    bools = gs.tuples(gs.booleans())
    with pytest.raises(InvalidArgument):
        bools | "foo"


def test_just_strategy_uses_repr():
    class WeirdRepr:
        def __repr__(self):
            return "ABCDEFG"

    assert repr(gs.just(WeirdRepr())) == f"just({WeirdRepr()!r})"


def test_can_map():
    s = gs.integers().map(lambda t: "foo")
    assert_simple_property(s, lambda v: v == "foo")


def test_example_raises_unsatisfiable_when_too_filtered():
    with pytest.raises(Unsatisfiable):
        check_can_generate_examples(gs.integers().filter(lambda x: False))


def nameless_const(x):
    def f(u, v):
        return u

    return functools.partial(f, x)


def test_can_map_nameless():
    f = nameless_const(2)
    assert repr(f) in repr(gs.integers().map(f))


def test_can_flat_map_nameless():
    f = nameless_const(gs.just(3))
    assert repr(f) in repr(gs.integers().flat_map(f))


def test_flat_map_with_invalid_expand():
    with pytest.raises(InvalidArgument):
        check_can_generate_examples(gs.just(100).flat_map(lambda n: "a"))


@hegel.test
def test_or_draws_from_either_operand(tc):
    x = tc.draw(gs.just("a") | gs.just("b"))
    assert x in ("a", "b")


def to_jsonable(obj):
    records = []
    hegel.run(lambda tc: tc.draw_silent(gs.just(obj)), test_cases=1, on_observation=records.append)
    return records[0]["arguments"]["draw_silent"]


def test_jsonable():
    assert isinstance(to_jsonable(object()), str)

    class Unprintable:
        def __repr__(self):
            raise ValueError

    records = []
    generator = gs.just([Unprintable()]).print_with(lambda xs, printer: printer.text("[custom]"))
    hegel.run(lambda tc: tc.draw(generator), test_cases=1, on_observation=records.append)
    assert records[0]["arguments"]["draw_1"] == "[custom]"


def test_jsonable_attrs(monkeypatch):
    class AttrsClass:
        __attrs_attrs__ = [SimpleNamespace(name="n")]
        n = 10

    class Model:
        def model_dump(self):
            return {"n": 10}

    monkeypatch.setitem(sys.modules, "pydantic", SimpleNamespace(BaseModel=Model))
    assert to_jsonable(AttrsClass()) == {"n": 10}
    assert to_jsonable(Model()) == {"n": 10}


@dataclass
class HasDefaultDict:
    x: defaultdict


def test_jsonable_defaultdict():
    obj = HasDefaultDict(defaultdict(list))
    obj.x["a"] = [42]
    assert to_jsonable(obj) == {"x": {"a": [42]}}


def test_jsonable_namedtuple():
    Obj = namedtuple("Obj", ("x"))
    obj = Obj(10)
    assert to_jsonable(obj) == {"x": 10}


def test_jsonable_small_ints_are_ints():
    n = 2**62
    assert isinstance(to_jsonable(n), int)
    assert to_jsonable(n) == n


def test_jsonable_large_ints_are_floats():
    n = 2**63
    assert isinstance(to_jsonable(n), float)
    assert to_jsonable(n) == float(n)


def test_jsonable_very_large_ints():
    # previously caused OverflowError when casting to float.
    n = 2**1024
    assert to_jsonable(n) == sys.float_info.max


@dataclass
class HasCustomJsonFormat:
    x: str

    def to_json(self):
        return "surprise!"


def test_jsonable_override():
    obj = HasCustomJsonFormat("expected")
    assert to_jsonable(obj) == "surprise!"


@dataclass
class Inner:
    value: int

    def to_json(self):
        return "custom"


@dataclass
class Outer:
    inner: Inner


def test_jsonable_to_json_nested():
    obj = Outer(Inner(42))
    assert to_jsonable(obj) == {"inner": "custom"}


recursive_list = []
recursive_list.append(recursive_list)

recursive_dict = {}
recursive_dict["a"] = recursive_dict

mutual1 = []
mutual2 = [mutual1]
mutual1.append(mutual2)

shared = b"shared"


@dataclass
class A:
    a: Any
    b: Any


@pytest.mark.parametrize(
    "obj, value",
    [
        (recursive_list, ["[...]"]),
        (recursive_dict, {"a": "{...}"}),
        (mutual1, [["[...]"]]),
        (mutual2, [["[...]"]]),
        # same id object in different fields. no cycle
        (A(a=shared, b=shared), {"a": "b'shared'", "b": "b'shared'"}),
        (A(a=recursive_list, b=recursive_dict), {"a": ["[...]"], "b": {"a": "{...}"}}),
    ],
)
def test_to_jsonable_handles_reference_cycles(obj, value):
    assert to_jsonable(obj) == value
