# This file is part of Hypothesis, which may be found at
# https://github.com/HypothesisWorks/hypothesis/
#
# Copyright the Hypothesis Authors.
# Individual contributors are listed in AUTHORS.rst and the git log.
#
# This Source Code Form is subject to the terms of the Mozilla Public License,
# v. 2.0. If a copy of the MPL was not distributed with this file, You can
# obtain one at https://mozilla.org/MPL/2.0/.

"""Ported from Hypothesis v6.168.5. See the port README for API differences."""

import json
import os
import subprocess
import sys
import threading
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import FrozenInstanceError
from functools import partial

import pytest

import hegel
from hegel import generators as gs
from hegel._observability import _to_jsonable


def cases(records):
    return [row for row in records if row.type == "test_case"]


def assert_saved_records(directory, kind, rows):
    saved = [
        json.loads(line)
        for path in sorted(directory.glob(f"*_{kind}.jsonl"))
        for line in path.read_text(encoding="utf-8").splitlines()
    ]
    assert saved == [_to_jsonable(row, frozenset()) for row in rows]


def test_observability(tmp_path):
    @hegel.test(
        seed=42,
        test_cases=100,
        database=tmp_path / "examples",
        observability=tmp_path,
        stop_on_first_failure=False,
        observability_phases=[hegel.Phase.generate, hegel.Phase.reuse, hegel.Phase.target],
    )
    def do_it_all(tc):
        xs = tc.draw(gs.lists(gs.integers()))
        a = tc.draw(gs.integers())
        x = tc.draw(gs.integers())
        tc.event(f"{x%2=}")
        tc.target(x % 5, label="x%5")
        tc.assume(a % 9)
        tc.assume(len(xs) > 0)
        tc.draw(gs.text("abcdef", min_size=a % 3), name="interactive")
        1 / ((x or 1) % 7)

    records = []
    with hegel.observe(records.append):
        for _ in range(2):
            with pytest.raises(ZeroDivisionError):
                do_it_all()
    testcases = cases(records)
    infos = [r for r in records if r.type == "info"]
    assert len(infos) == 2
    assert isinstance(infos[0], hegel.InfoObservation)
    assert isinstance(testcases[0], hegel.TestCaseObservation)
    assert isinstance(testcases[0].metadata, hegel.ObservationMetadata)
    with pytest.raises(FrozenInstanceError):
        testcases[0].status = "failed"
    with pytest.raises(FrozenInstanceError):
        testcases[0].metadata.phase = "shrink"
    assert {r.title for r in infos} == {"Hegel Statistics"}
    assert len(testcases) > 50
    assert {r.property for r in testcases} == {do_it_all.__name__}
    assert len({r.run_start for r in testcases}) == 2
    assert {r.status for r in testcases} == {"gave_up", "passed", "failed"}
    for row in testcases:
        if row.status != "gave_up":
            assert row.timing
            assert ("interactive_1" in row.arguments) == ("generate:interactive_1" in row.timing)
    for kind, rows in [("testcases", testcases), ("info", infos)]:
        assert_saved_records(tmp_path, kind, rows)


def test_capture_unnamed_arguments():
    records = []

    @hegel.test
    def f(tc):
        tc.draw(gs.integers())
        tc.draw(gs.floats())
        tc.draw_silent(gs.booleans())
        tc.draw_silent(gs.booleans())

    with hegel.observe(records.append):
        f()
    assert cases(records)
    for row in cases(records):
        assert set(row.arguments) == {"draw_1", "draw_2", "draw_silent", "draw_silent_2"}


def test_capture_named_arguments():
    records = []

    class Boolean(gs.Generator):
        def do_draw(self, tc):
            return tc.draw_silent(gs.booleans())

    @hegel.test
    def f(tc):
        named1 = tc.draw(gs.integers())
        named2 = tc.draw_silent(gs.floats())
        draw_silent_2 = tc.draw(gs.booleans())
        tc.draw_silent(Boolean())
        tc.draw_silent(Boolean())
        assert isinstance(draw_silent_2, bool)
        assert isinstance(named1, int) and isinstance(named2, float)

    with hegel.observe(records.append):
        f()
    for row in cases(records):
        assert set(row.arguments) == {
            "named1",
            "named2",
            "draw_silent",
            "draw_silent_2",
            "draw_silent_3",
        }


def test_failure_includes_notes():
    @hegel.test
    def test_fails_with_note(tc):
        tc.note("first")
        tc.draw(gs.booleans())
        tc.note("second")
        raise AssertionError

    records = []
    with hegel.observe(records.append), pytest.raises(AssertionError):
        test_fails_with_note()
    case = cases(records)[0]
    assert case.representation == f"first\ndraw_1 = {case.arguments['draw_1']}\nsecond"
    assert case.metadata.notes == ["first", "second"]


def test_notes_recorded_for_every_observation():
    records = []

    @hegel.test
    def f(tc):
        x = tc.draw(gs.integers(0, 100))
        tc.note(f"noted {x}")
        tc.note([x])

    with hegel.observe(records.append):
        f()
    assert cases(records)
    for row in cases(records):
        x = row.arguments["x"]
        assert row.metadata.notes == [f"noted {x}", f"[{x}]"]


def test_notes_recorded_for_minimal_failing_example(tmp_path):
    records = []

    @hegel.test(seed=42, observability=tmp_path, observability_phases=["generate", "shrink"])
    def f(tc):
        x = tc.draw(gs.integers(0, 100))
        tc.note(f"noted {x}")
        assert x < 10

    with hegel.observe(records.append), pytest.raises(AssertionError):
        f()
    assert_saved_records(tmp_path, "testcases", cases(records))
    assert records[-1].content.count("in data generation") == 2
    shrinks = [r for r in cases(records) if r.metadata.shrink]
    assert all(isinstance(r.metadata.shrink["misaligned"], bool) for r in shrinks)
    final = [r for r in shrinks if r.metadata.shrink["accepted"]][-1]
    assert final.arguments == {"x": 10}
    assert final.metadata.notes == ["noted 10"]
    assert final.metadata.shrink["pass"]
    assert final.metadata.to_json()["shrink"] == final.metadata.shrink
    assert set(final.timing) == {"shrink"}


def test_normal_representation_includes_draws():
    records = []

    @hegel.test(seed=42, test_cases=1)
    def f(tc):
        b1 = tc.draw(gs.booleans())
        tc.note("a note")
        b2 = tc.draw(gs.booleans(), name="second")
        tc.assume(b1 and b2)

    with hegel.observe(records.append):
        f()
    passed = [r for r in cases(records) if r.status == "passed"]
    assert all(r.metadata.notes == ["a note"] for r in passed)
    assert {r.representation for r in passed} == {"b1 = True\na note\nsecond_1 = True"}


def test_assume_has_status_reason():
    records = []

    @hegel.test
    def f(tc):
        tc.assume(tc.draw(gs.booleans()))

    with hegel.observe(records.append):
        f()
    rejected = [r for r in cases(records) if r.status == "gave_up"]
    assert rejected
    for row in rejected:
        assert row.status_reason.startswith("failed to satisfy")
        filename, lineno = row.metadata.status_reason_location.rsplit(":", 1)
        assert filename == __file__
        assert int(lineno) > 0


def _get_filter_gave_ups(generator):
    records = []

    @hegel.test(test_cases=10, suppress_health_check=list(hegel.HealthCheck))
    def f(tc):
        tc.draw(generator)
        raise NotImplementedError("unreachable")

    with hegel.observe(records.append), pytest.raises(hegel.Unsatisfiable):
        f()
    rejected = [r for r in cases(records) if r.status == "gave_up"]
    assert rejected
    return rejected


@pytest.mark.parametrize(
    "generator",
    [
        gs.integers().filter(lambda x: len(str(x)) < 0),
        gs.integers().filter(lambda x: len(str(x)) >= 0).filter(lambda x: len(str(x)) < 0),
        gs.integers().filter(partial(lambda x, s: len(str(x)) < s, s=0)),
        gs.sampled_from(range(10)).map(lambda x: x).filter(lambda x: len(str(x)) < 0),
    ],
)
def test_filter_has_status_reason_location(generator):
    for row in _get_filter_gave_ups(generator):
        assert row.metadata.status_reason_location.startswith(__file__ + ":")
        assert row.arguments == {}


def test_assume_in_map_has_status_reason_location():
    def unsatisfiable(x):
        raise hegel.AssumeFailed()

    for row in _get_filter_gave_ups(gs.integers().map(unsatisfiable)):
        assert (
            row.metadata.status_reason_location
            == f"{__file__}:{unsatisfiable.__code__.co_firstlineno + 1}"
        )


def test_filtered_search_only_times_draws_for_the_final_failure():
    records = []

    @hegel.test(seed=42, observability_phases=[])
    def fails(tc):
        x = tc.draw(gs.integers(0, 100))
        assert x < 10

    with hegel.observe(records.append), pytest.raises(AssertionError):
        fails()
    final, info = records
    assert final.how_generated == "minimal failing test case"
    assert final.metadata.phase is None
    assert final.arguments == {"x": 10}
    assert final.timing["generate:x"] >= 0
    assert "during generate phase" in info.content
    assert "during shrink phase" in info.content
    assert "in data generation" not in info.content


def test_minimal_failing_observation():
    records = []

    @hegel.test(seed=42, observability_phases=["generate", "shrink"])
    def test_fails(tc):
        x = tc.draw(gs.integers())
        y = tc.draw(gs.integers())
        if x:
            raise AssertionError(y)

    with hegel.observe(records.append), pytest.raises(AssertionError):
        test_fails()
    failures = [r for r in cases(records) if r.status == "failed"]
    row = next(r for r in failures if r.arguments == {"x": 1, "y": 0})
    assert row.property.endswith("test_fails")
    assert "AssertionError" in row.status_reason
    assert row.coverage is None
    assert row.features == {}
    assert "AssertionError" in row.metadata.traceback
    assert "test_fails" in row.metadata.traceback
    assert row.metadata.reproduction_blob
    assert row.representation == "x = 1\ny = 0"
    assert set(failures[0].timing) == {"execute:test", "overall:gc", "generate:x", "generate:y"}


def test_all_failing_observations_have_reproduction_decorator():
    records = []

    @hegel.test
    def test_fails(tc):
        tc.draw(gs.integers())
        raise AssertionError

    with hegel.observe(records.append), pytest.raises(AssertionError):
        test_fails()
    for row in cases(records):
        assert row.metadata.reproduction_blob


class UltraSimpleMachine(hegel.StateMachine):
    steps = 5
    value = 0

    @hegel.rule()
    def inc(self, tc):
        amount = tc.draw(gs.integers(1, 5))
        self.value += amount

    @hegel.rule()
    def dec(self, tc):
        amount = tc.draw_silent(gs.integers(1, 5))
        self.value -= amount

    @hegel.invariant()
    def limits(self, tc):
        assert abs(self.value) <= 100


def test_observability_captures_stateful_reprs(output):
    records = []
    with hegel.observe(records.append):
        hegel.state_machine_test(UltraSimpleMachine, test_cases=20, verbosity="verbose")()
    for row in cases(records):
        if row.status == "gave_up":
            continue
        text = row.representation
        assert text.startswith("Checking invariants on the initial state.")
        assert "Step 1: inc {" in text or "Step 1: dec {" in text
        assert text in output.text
        timing = row.timing
        assert "execute:invariant:limits" in timing
        has_inc = "generate:rule:inc" in timing and "execute:rule:inc" in timing
        has_dec = "generate:rule:dec" in timing and "execute:rule:dec" in timing
        assert has_inc or has_dec
        assert "amount" in row.arguments
        assert "generate:state_machine" in timing
        assert all(
            key.startswith("generate:rule:") or key == "generate:state_machine"
            for key in timing
            if key.startswith("generate:")
        )


@pytest.fixture(scope="module")
def choice_record():
    script = """
import json
import hegel
from hegel import generators as gs
from hegel._observability import _to_jsonable

records = []
@hegel.test(test_cases=1)
def f(tc):
    tc.draw(gs.integers(2**63 + 1, 2**63 + 1))
    tc.draw(gs.booleans())
    tc.draw(gs.floats(1.0, 1.0))
    tc.draw(gs.binary(min_size=1, max_size=1))
with hegel.observe(records.append):
    f()
print(json.dumps(_to_jsonable(records[0], frozenset())))
"""
    env = dict(os.environ, HEGEL_EXPERIMENTAL_OBSERVABILITY_CHOICES="1")
    return json.loads(subprocess.check_output([sys.executable, "-c", script], env=env))


def test_metadata_to_json(choice_record):
    metadata = choice_record["metadata"]
    assert set(metadata) == {
        "traceback",
        "reproduction_blob",
        "notes",
        "predicates",
        "backend",
        "sys.argv",
        "os.getpid()",
        "imported_at",
        "data_status",
        "phase",
        "interesting_origin",
        "status_reason_location",
        "choice_nodes",
        "choice_spans",
    }
    assert metadata["sys.argv"] == ["-c"]
    assert metadata["choice_spans"]
    for _, start, end, _ in metadata["choice_spans"]:
        assert 0 <= start <= end <= len(metadata["choice_nodes"])


def test_choice_nodes_to_json_explicit(choice_record):
    big = ["integer", str(2**63 + 1)]
    assert choice_record["metadata"]["choice_nodes"][0] == {
        "type": "integer",
        "value": big,
        "was_forced": False,
        "constraints": {"min_value": big, "max_value": big, "shrink_towards": 0, "weights": None},
    }


def test_choices_to_json_explicit(choice_record):
    import ast
    import base64

    values = [node["value"] for node in choice_record["metadata"]["choice_nodes"]]
    assert values[0] == ["integer", str(2**63 + 1)]
    assert values[1] is choice_record["arguments"]["draw_2"]
    assert values[2] == 1.0
    assert values[3][0] == "bytes"
    assert base64.b64decode(values[3][1]) == ast.literal_eval(choice_record["arguments"]["draw_4"])


def test_observability_callbacks():
    events = []

    def f(row):
        events.append(("f", row.type))

    def g(row):
        events.append(("g", row.type))

    @hegel.main()
    def check(tc):
        tc.draw(gs.integers())

    assert not hegel.observability_enabled()
    hegel.add_observability_callback(f)
    try:
        assert hegel.observability_enabled()
        with hegel.observe(g):
            check([])
        hegel.remove_observability_callback(g)
        check([])
    finally:
        hegel.remove_observability_callback(f)
    assert not hegel.observability_enabled()
    check([])
    assert events == [
        ("f", "test_case"),
        ("g", "test_case"),
        ("f", "info"),
        ("g", "info"),
        ("f", "test_case"),
        ("f", "info"),
    ]
    with hegel.observe(f):
        hegel.remove_observability_callback(f)
        assert not hegel.observability_enabled()
    with pytest.raises(hegel.InvalidArgument), hegel.observe(None):
        pass


def test_observability_callbacks_all_threads():
    records = []

    def f(row, thread_id):
        records.append((row.type, thread_id))

    hegel.add_observability_callback(f, all_threads=True)
    try:
        hegel.run(lambda tc: tc.draw(gs.booleans()), test_cases=1)
    finally:
        hegel.remove_observability_callback(f)
    assert records == [("test_case", threading.get_ident()), ("info", threading.get_ident())]
    assert not hegel.observability_enabled()


def test_only_receives_callbacks_from_this_thread():
    barrier = threading.Barrier(5)

    @hegel.test
    def g(tc):
        tc.draw(gs.integers())

    def test():
        records = []
        with hegel.observe(records.append):
            barrier.wait(timeout=10)
            g()
        assert len(records) == hegel.Settings().test_cases + 1

    with ThreadPoolExecutor(5) as pool:
        futures = [pool.submit(test) for _ in range(5)]
        for future in futures:
            future.result()


def test_all_threads_callback():
    calls = Counter()
    lock = threading.Lock()
    barrier = threading.Barrier(5)

    def global_callback(row, thread_id):
        assert thread_id == threading.get_ident()
        with lock:
            calls[thread_id] += 1

    def run():
        barrier.wait(timeout=10)
        hegel.run(lambda tc: tc.draw(gs.integers()))

    with hegel.observe(global_callback, all_threads=True), ThreadPoolExecutor(5) as pool:
        futures = [pool.submit(run) for _ in range(5)]
        for future in futures:
            future.result()
    assert len(calls) == 5
    assert set(calls.values()) == {hegel.Settings().test_cases + 1}
