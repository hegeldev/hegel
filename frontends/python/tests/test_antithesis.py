from __future__ import annotations

import json
import os
import sys
from pathlib import Path

import pytest

import hegel
from hegel import generators as gs
from hegel.antithesis import setup_complete, with_faults_paused
from hegel.errors import InvalidArgument, Unsatisfiable
from tests.helpers import failing, run_test

SCRIPT = """#!/bin/sh
echo "$1" >> "$0.log"
[ "$1" = "$REJECT_FAULT_CONTROL" ] && exit 3
exit 0
"""


@pytest.fixture
def fault_flags(tmp_path: Path, monkeypatch: pytest.MonkeyPatch):
    """Points ``ANTITHESIS_FAULT_CONTROL`` at a program that logs each flag
    it is run with, and exits with status 3 for ``$REJECT_FAULT_CONTROL``;
    returns a function reading the log."""
    if sys.platform == "win32":
        pytest.skip("Antithesis fault control runs only on Unix")
    program = tmp_path / "fault-control"
    program.write_text(SCRIPT)
    program.chmod(0o755)
    monkeypatch.setenv("ANTITHESIS_FAULT_CONTROL", str(program))
    log = tmp_path / "fault-control.log"
    return lambda: log.read_text().split() if log.exists() else []


def test_setup_complete_returns_outside_antithesis():
    assert "ANTITHESIS_OUTPUT_DIR" not in os.environ
    assert hegel.antithesis.setup_complete() is None


@pytest.mark.skipif(
    sys.platform == "win32"
    or os.path.exists("/usr/lib/libvoidstar.so")
    or os.path.exists("/opt/antithesis/rollouts/new"),
    reason="needs a Unix machine outside Antithesis",
)
def test_setup_complete_reports_to_the_output_directory(tmp_path, monkeypatch):
    monkeypatch.setenv("ANTITHESIS_OUTPUT_DIR", str(tmp_path))
    setup_complete()
    event = json.loads((tmp_path / "sdk.jsonl").read_text())
    assert event["antithesis_setup"]["status"] == "complete"


def test_with_faults_paused_just_runs_f_outside_antithesis():
    assert "ANTITHESIS_FAULT_CONTROL" not in os.environ
    results = []
    run_test(lambda tc: results.append(hegel.antithesis.with_faults_paused(tc, lambda tc: 7)))
    assert results and set(results) == {7}


def test_with_faults_paused_runs_f_between_pause_and_unpause(fault_flags):
    seen = []

    def inside(tc):
        seen.append(fault_flags())
        return tc.draw(gs.integers(0, 10))

    run_test(lambda tc: seen.append(with_faults_paused(tc, inside)), test_cases=1)
    assert seen[0] == ["--pause"]
    assert 0 <= seen[1] <= 10
    assert fault_flags() == ["--pause", "--unpause"]


def test_failing_pause_is_a_usage_error_and_skips_f(fault_flags, monkeypatch):
    monkeypatch.setenv("REJECT_FAULT_CONTROL", "--pause")
    ran = []
    error = failing(lambda tc: with_faults_paused(tc, ran.append), InvalidArgument, test_cases=1)
    assert "--pause exited with status 3" in str(error)
    assert ran == []
    assert fault_flags() == ["--pause"]


def test_failing_unpause_is_a_usage_error_after_f_returns(fault_flags, monkeypatch):
    monkeypatch.setenv("REJECT_FAULT_CONTROL", "--unpause")
    ran = []
    error = failing(lambda tc: with_faults_paused(tc, ran.append), InvalidArgument, test_cases=1)
    assert "--unpause exited with status 3" in str(error)
    assert len(ran) == 1
    assert fault_flags() == ["--pause", "--unpause"]


def test_exception_in_f_wins_over_failing_unpause(fault_flags, monkeypatch):
    monkeypatch.setenv("REJECT_FAULT_CONTROL", "--unpause")

    def broken(tc):
        raise KeyError("broken")

    failing(lambda tc: with_faults_paused(tc, broken), KeyError, test_cases=1)
    assert fault_flags()[:2] == ["--pause", "--unpause"]


def test_explicit_test_case_cannot_pause_faults():
    ran = []

    @hegel.explicit_test_case()
    @hegel.test(test_cases=1)
    def test_it(tc):
        with_faults_paused(tc, ran.append)

    with pytest.raises(InvalidArgument, match="not supported in explicit test cases"):
        test_it()
    assert ran == []


def test_aborting_the_test_case_in_f_still_unpauses(fault_flags):
    def reject(tc):
        tc.assume(False)

    failing(lambda tc: with_faults_paused(tc, reject), Unsatisfiable, test_cases=1)
    assert fault_flags()[:2] == ["--pause", "--unpause"]
    assert fault_flags() == ["--pause", "--unpause"] * (len(fault_flags()) // 2)


def test_failing_paused_invariant_wins_over_failing_unpause(fault_flags, monkeypatch):
    monkeypatch.setenv("REJECT_FAULT_CONTROL", "--unpause")

    class Broken(hegel.StateMachine):
        @hegel.rule()
        def step(self, tc):
            pass

        @hegel.invariant(pause_faults=True)
        def broken(self, tc):
            raise AssertionError("broken")

    with pytest.raises(AssertionError, match="broken"):
        hegel.state_machine_test(Broken, test_cases=1)()
    assert fault_flags()[:2] == ["--pause", "--unpause"]
