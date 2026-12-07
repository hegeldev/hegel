"""Static typing checks for the public Hegel API.

Verified by mypy (``just python::check-types``) and also executed by pytest
to confirm that every typed pattern runs cleanly at runtime.
"""

from __future__ import annotations

import enum
import ipaddress
import re
from dataclasses import dataclass
from typing import Any, Literal, Never, assert_type

import hegel
from hegel import generators as gs


class _Color(enum.Enum):
    RED = 1
    BLUE = 2


class _Perm(enum.Flag):
    READ = 1
    WRITE = 2


@dataclass
class _Point:
    x: int
    y: int


def _accept_int_or_str(gen: gs.Generator[int | str]) -> gs.Generator[int | str]:
    return gen


def _accept_int(gen: gs.Generator[int]) -> gs.Generator[int]:
    return gen


def test_generator_covariance_and_combinators() -> None:
    int_gen: gs.Generator[int] = gs.integers(0, 10)
    widened = _accept_int_or_str(int_gen)
    assert_type(widened, gs.Generator[int | str])

    nothing_gen = gs.nothing()
    assert_type(nothing_gen, gs.Generator[Never])
    nothing_as_int = _accept_int(nothing_gen)
    assert_type(nothing_as_int, gs.Generator[int])

    pipe_gen = gs.none() | gs.text()
    assert_type(pipe_gen, gs.Generator[str | None])

    one_of_1 = gs.one_of(gs.integers())
    assert_type(one_of_1, gs.Generator[int])

    one_of_2 = gs.one_of(gs.none(), gs.integers())
    assert_type(one_of_2, gs.Generator[int | None])

    one_of_3 = gs.one_of(gs.none(), gs.integers(), gs.text())
    assert_type(one_of_3, gs.Generator[int | str | None])

    one_of_4 = gs.one_of(gs.none(), gs.integers(), gs.text(), gs.booleans())
    assert_type(one_of_4, gs.Generator[int | str | bool | None])

    one_of_5 = gs.one_of(gs.none(), gs.integers(), gs.text(), gs.booleans(), gs.binary())
    assert_type(one_of_5, gs.Generator[int | str | bool | bytes | None])

    iter_gens: list[gs.Generator[int | str]] = [gs.integers(), gs.text()]
    one_of_iter = gs.one_of(iter_gens)
    assert_type(one_of_iter, gs.Generator[int | str])

    one_of_nothing = gs.one_of(gs.nothing(), gs.integers())
    assert_type(one_of_nothing, gs.Generator[int])

    sampled_enum = gs.sampled_from(_Color)
    assert_type(sampled_enum, gs.Generator[_Color])

    sampled_flag = gs.sampled_from(_Perm)
    assert_type(sampled_flag, gs.Generator[_Perm])

    kinds: list[Literal["a", "b"]] = ["a", "b"]
    sampled_lit = gs.sampled_from(kinds)
    assert_type(sampled_lit, gs.Generator[Literal["a", "b"]])

    filtered_truthy = gs.text(min_size=1).filter(str.strip)
    assert_type(filtered_truthy, gs.Generator[str])

    hegel.run(
        lambda tc: (
            tc.draw(widened),
            tc.draw(pipe_gen),
            tc.draw(one_of_2),
            tc.draw(sampled_enum),
            tc.draw(sampled_flag),
            tc.draw(sampled_lit),
            tc.draw(filtered_truthy),
        ),
        test_cases=5,
        database="",
    )


def test_collections_and_strings_typing() -> None:
    dict_gen = gs.dicts(gs.text(), gs.integers())
    assert_type(dict_gen, gs.Generator[dict[str, int]])

    fixed_dict_gen = gs.fixed_dicts({"a": gs.integers()}, optional={"b": gs.integers()})
    assert_type(fixed_dict_gen, gs.Generator[dict[str, int]])

    t0 = gs.tuples()
    assert_type(t0, gs.Generator[tuple[()]])

    t1 = gs.tuples(gs.integers())
    assert_type(t1, gs.Generator[tuple[int]])

    t2 = gs.tuples(gs.integers(), gs.text())
    assert_type(t2, gs.Generator[tuple[int, str]])

    t3 = gs.tuples(gs.integers(), gs.text(), gs.booleans())
    assert_type(t3, gs.Generator[tuple[int, str, bool]])

    t4 = gs.tuples(gs.integers(), gs.text(), gs.booleans(), gs.binary())
    assert_type(t4, gs.Generator[tuple[int, str, bool, bytes]])

    t5 = gs.tuples(gs.integers(), gs.text(), gs.booleans(), gs.binary(), gs.floats())
    assert_type(t5, gs.Generator[tuple[int, str, bool, bytes, float]])

    t6 = gs.tuples(gs.integers(), gs.text(), gs.booleans(), gs.binary(), gs.floats(), gs.none())
    assert_type(t6, gs.Generator[tuple[Any, ...]])

    unique_list = gs.lists(gs.tuples(gs.text(), gs.integers()), unique_by=lambda pair: pair[0])
    assert_type(unique_list, gs.Generator[list[tuple[str, int]]])

    str_re = gs.from_regex(r"[a-z]+")
    assert_type(str_re, gs.Generator[str])

    compiled_str_re = gs.from_regex(re.compile(r"[a-z]+"))
    assert_type(compiled_str_re, gs.Generator[str])

    bytes_re = gs.from_regex(b"[a-z]+")
    assert_type(bytes_re, gs.Generator[bytes])

    compiled_bytes_re = gs.from_regex(re.compile(b"[a-z]+"))
    assert_type(compiled_bytes_re, gs.Generator[bytes])

    v4 = gs.ip_addresses(v=4)
    assert_type(v4, gs.Generator[ipaddress.IPv4Address])

    v6 = gs.ip_addresses(v=6)
    assert_type(v6, gs.Generator[ipaddress.IPv6Address])

    net4 = gs.ip_addresses(network=ipaddress.IPv4Network("10.0.0.0/24"))
    assert_type(net4, gs.Generator[ipaddress.IPv4Address])

    net6 = gs.ip_addresses(network=ipaddress.IPv6Network("2001:db8::/120"))
    assert_type(net6, gs.Generator[ipaddress.IPv6Address])

    either_ip = gs.ip_addresses()
    assert_type(either_ip, gs.Generator[ipaddress.IPv4Address | ipaddress.IPv6Address])

    point_gen = gs.from_type(_Point)
    assert_type(point_gen, gs.Generator[_Point])

    built_point = gs.builds(_Point, gs.integers(0, 5), y=gs.integers(0, 5))
    assert_type(built_point, gs.Generator[_Point])

    hegel.run(
        lambda tc: (
            tc.draw(dict_gen),
            tc.draw(fixed_dict_gen),
            tc.draw(t0),
            tc.draw(t2),
            tc.draw(unique_list),
            tc.draw(str_re),
            tc.draw(bytes_re),
            tc.draw(v4),
            tc.draw(v6),
            tc.draw(net4),
            tc.draw(net6),
            tc.draw(either_ip),
            tc.draw(point_gen),
            tc.draw(built_point),
        ),
        test_cases=5,
        database="",
    )


def test_composite_and_decorators_typing() -> None:
    @hegel.composite
    def pairs(tc: hegel.TestCase, limit: int, *, offset: int = 0) -> tuple[int, int]:
        a = tc.draw(gs.integers(offset, limit))
        b = tc.draw(gs.integers(a, limit))
        return (a, b)

    pair_gen = pairs(10, offset=1)
    assert_type(pair_gen, gs.Generator[tuple[int, int]])

    @hegel.test
    def check_plain(tc: hegel.TestCase, limit: int) -> None:
        a, b = tc.draw(pairs(limit))
        assert_type(a, int)
        assert a <= b

    @hegel.test(test_cases=5, database="")
    def check_configured(tc: hegel.TestCase, limit: int) -> None:
        val = tc.draw(gs.none() | gs.integers(0, limit))
        if val is None:
            tc.reject()
        assert_type(val, int)
        assert val <= limit

    class _Suite:
        @hegel.test
        def method_plain(self, tc: hegel.TestCase, limit: int) -> None:
            assert tc.draw(gs.integers(0, limit)) <= limit

        @hegel.test(test_cases=5, database="")
        def method_configured(self, tc: hegel.TestCase, limit: int) -> None:
            assert tc.draw(gs.integers(0, limit)) <= limit

    @hegel.main(database="")
    def workload(tc: hegel.TestCase) -> None:
        assert tc.draw(gs.integers(0, 5)) >= 0

    check_plain(5)
    check_configured(5)
    suite = _Suite()
    suite.method_plain(5)
    suite.method_configured(5)
    workload([])


def test_stateful_and_pool_typing() -> None:
    class _CounterMachine(hegel.StateMachine):
        steps = 5

        def __init__(self, tc: hegel.TestCase) -> None:
            self.pool: hegel.Pool[int] = hegel.Pool(tc)
            self.concurrent: hegel.ConcurrentPool[str] = hegel.ConcurrentPool(tc)
            self.total = 0

        @hegel.rule
        def add(self, tc: hegel.TestCase) -> None:
            n = tc.draw(gs.integers(1, 5))
            self.pool.add(n)
            self.total += n

        @hegel.rule(weight=0.5)
        def reuse(self, tc: hegel.TestCase) -> None:
            n = tc.draw(self.pool.values_reusable())
            assert_type(n, int)
            assert n >= 1

        @hegel.rule()
        def consume_even(self, tc: hegel.TestCase) -> None:
            n = tc.draw(self.pool.values_consumed().filter(lambda x: x % 2 == 0))
            assert_type(n, int)
            assert n % 2 == 0

        @hegel.invariant
        def non_negative(self, tc: hegel.TestCase) -> None:
            assert self.total >= 0

        @hegel.invariant(always_run=True)
        def concurrent_reusable(self, tc: hegel.TestCase) -> None:
            gen = self.concurrent.values_reusable()
            assert_type(gen, gs.Generator[str])

    def run_builder(tc: hegel.TestCase) -> None:
        machine = hegel.Machine(tc)
        chained = machine.rule("noop", lambda step_tc: None).invariant("ok", lambda step_tc: None)
        assert_type(chained, hegel.Machine)

        @machine.rule("dec")
        def dec(step_tc: hegel.TestCase) -> None:
            pass

        @machine.invariant("inv_dec")
        def inv_dec(step_tc: hegel.TestCase) -> None:
            pass

        machine.steps(3).run()

    hegel.state_machine_test(
        _CounterMachine, test_cases=5, database="", suppress_health_check=hegel.HealthCheck.all()
    )()
    hegel.run(run_builder, test_cases=5, database="")
