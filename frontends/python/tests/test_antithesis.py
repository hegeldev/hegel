from __future__ import annotations

import os
import sys
from pathlib import Path

import pytest

import hegel
from hegel import generators as gs
from hegel.antithesis import setup_complete, with_faults_paused
from hegel.errors import InvalidArgument
from tests.helpers import failing, run_test

SCRIPT = """#!/bin/sh
echo "$1" >> "$(dirname "$0")/log"
[ "$1" = "$(cat "$(dirname "$0")/rejected")" ] && exit 3
exit 0
"""


class FaultControl:
    """The program ``ANTITHESIS_FAULT_CONTROL`` names: it logs each flag it
    is run with, and exits with status 3 for the flag passed to
    :meth:`reject`."""

    def __init__(self, directory: Path) -> None:
        self.directory = directory
        self.program = directory / "fault-control"
        self.program.write_text(SCRIPT)
        self.program.chmod(0o755)
        self.reject("")

    def reject(self, flag: str) -> None:
        (self.directory / "rejected").write_text(flag)

    def flags(self) -> list[str]:
        log = self.directory / "log"
        return log.read_text().split() if log.exists() else []


@pytest.fixture
def fault_control(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> FaultControl:
    if sys.platform == "win32":
        pytest.skip("Antithesis fault control runs only on Unix")
    output = tmp_path / "output"
    output.mkdir()
    control = FaultControl(tmp_path)
    monkeypatch.setenv("ANTITHESIS_OUTPUT_DIR", str(output))
    monkeypatch.setenv("ANTITHESIS_FAULT_CONTROL", str(control.program))
    return control


def test_setup_complete_returns_outside_antithesis():
    assert "ANTITHESIS_OUTPUT_DIR" not in os.environ
    assert setup_complete() is None


def test_antithesis_is_reachable_from_hegel():
    assert hegel.antithesis.setup_complete is setup_complete
    assert hegel.antithesis.with_faults_paused is with_faults_paused


def test_with_faults_paused_just_runs_f_outside_antithesis():
    assert "ANTITHESIS_FAULT_CONTROL" not in os.environ
    results = []

    def body(tc):
        results.append(with_faults_paused(tc, lambda tc: tc.draw(gs.integers(0, 10))))

    run_test(body, test_cases=5)
    assert len(results) == 5
    assert all(0 <= n <= 10 for n in results)


def test_with_faults_paused_reraises_from_f_outside_antithesis():
    assert "ANTITHESIS_FAULT_CONTROL" not in os.environ

    def f(tc):
        raise KeyError("boom")

    with pytest.raises(KeyError, match="boom"):
        run_test(lambda tc: with_faults_paused(tc, f), test_cases=1)


def test_with_faults_paused_runs_f_between_pause_and_unpause(fault_control):
    seen = []

    def inside(tc):
        seen.append(fault_control.flags())
        return tc.draw(gs.integers(0, 10))

    def body(tc):
        n = with_faults_paused(tc, inside)
        assert 0 <= n <= 10
        seen.append(n)

    run_test(body, test_cases=1)
    assert seen[0] == ["--pause"]
    assert 0 <= seen[1] <= 10
    assert fault_control.flags() == ["--pause", "--unpause"]


def test_with_faults_paused_unpauses_when_f_raises(fault_control):
    def divide(tc):
        return 1 // tc.draw(gs.just(0))

    def body(tc):
        with_faults_paused(tc, divide)

    failing(body, ZeroDivisionError, test_cases=1)
    flags = fault_control.flags()
    assert flags[:2] == ["--pause", "--unpause"]
    assert flags == ["--pause", "--unpause"] * (len(flags) // 2)


def test_failing_pause_is_a_usage_error_and_skips_f(fault_control):
    fault_control.reject("--pause")
    ran = []

    def body(tc):
        with_faults_paused(tc, ran.append)

    error = failing(body, InvalidArgument, test_cases=1)
    assert "--pause exited with status 3" in str(error)
    assert ran == []
    assert fault_control.flags() == ["--pause"]


def test_failing_unpause_is_a_usage_error_after_f_returns(fault_control):
    fault_control.reject("--unpause")
    ran = []

    def body(tc):
        with_faults_paused(tc, ran.append)

    error = failing(body, InvalidArgument, test_cases=1)
    assert "--unpause exited with status 3" in str(error)
    assert len(ran) == 1
    assert fault_control.flags() == ["--pause", "--unpause"]


def test_exception_in_f_wins_over_failing_unpause(fault_control):
    fault_control.reject("--unpause")

    def broken(tc):
        raise KeyError("broken")

    def body(tc):
        with_faults_paused(tc, broken)

    failing(body, KeyError, test_cases=1)
    flags = fault_control.flags()
    assert flags[:2] == ["--pause", "--unpause"]


def test_failing_unpause_fails_a_pausing_invariant(fault_control):
    fault_control.reject("--unpause")

    class Paused(hegel.StateMachine):
        @hegel.rule()
        def step(self, tc):
            pass

        @hegel.invariant(pause_faults=True)
        def holds(self, tc):
            pass

    with pytest.raises(InvalidArgument, match="--unpause exited with status 3"):
        hegel.state_machine_test(Paused, test_cases=1)()
    assert fault_control.flags()[:2] == ["--pause", "--unpause"]
