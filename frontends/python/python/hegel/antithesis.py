"""Running under `Antithesis <https://antithesis.com/>`_.

An Antithesis driver sets up the system under test, calls
:func:`setup_complete`, then does its per-timeline setup, with faults
paused so the setup itself is not interrupted, and runs its test::

    import time

    import hegel
    from hegel import generators as gs

    from mydb import ConnectionError, connect


    def seed(tc):
        while True:
            try:
                db = connect("db:5432")
                break
            except ConnectionError:
                time.sleep(0.1)
        for key in range(tc.draw(gs.integers(0, 10))):
            db.insert(key, tc.draw(gs.text()))
        return db


    @hegel.main
    def workload(tc):
        db = hegel.antithesis.with_faults_paused(tc, seed)
        # Run the state machines against db.


    if __name__ == "__main__":
        # Start the system under test: this runs once, before Antithesis
        # takes its snapshot.
        hegel.antithesis.setup_complete()
        # Every run of the workload from here runs afresh in every timeline.
        workload()
"""

from __future__ import annotations

import contextlib
from collections.abc import Callable
from typing import TypeVar

from hegel import _native
from hegel.test_case import TestCase

__all__ = ["setup_complete", "with_faults_paused"]

T = TypeVar("T")


def setup_complete() -> None:
    """Tell Antithesis that setup is over, then wait for the fuzzing
    campaign to start.

    On tenants running Antithesis 69 or later this returns once the first
    Antithesis rollout starts, which marks the start of the fuzzing
    campaign. A later call, or one from a process started after the first
    rollout, returns at once. On older tenants, or under
    ``snouty validate``, it reports setup complete and returns at once.
    Outside Antithesis it does nothing.

    A failure to report setup complete, or to watch for the first rollout,
    is logged to stderr, and the call returns without waiting.

    The GIL is released while it waits, so other Python threads keep
    running.
    """
    _native.antithesis_setup_complete()


def with_faults_paused(tc: TestCase, f: Callable[[TestCase], T]) -> T:
    """Run ``f(tc)`` with fault injection paused, and return its result, as
    for per-timeline setup or a check that must observe the system under
    test without a fault landing in the middle of it. ``f`` gets ``tc`` to
    draw from. Faults resume when ``f`` returns or raises. Outside
    Antithesis it just runs ``f``.

    Pausing stops new faults and heals ongoing ones, but the system under
    test may still take a while to recover: nodes may be restarting and
    connections retrying. Write ``f`` to wait for the system to be ready,
    for example by retrying its first request, rather than assuming it
    already is::

        def seed(tc):
            # The database may still be recovering from a healed fault.
            while True:
                try:
                    db = connect("db:5432")
                    break
                except ConnectionError:
                    time.sleep(0.1)
            for key in range(tc.draw(gs.integers(0, 10))):
                db.insert(key, tc.draw(gs.text()))
            return db

        db = hegel.antithesis.with_faults_paused(tc, seed)

    When Antithesis's fault-control program fails to pause or resume
    faults, this raises :class:`~hegel.InvalidArgument`, a usage error
    rather than a failing test case. When pausing fails, ``f`` does not
    run. When ``f`` itself raises, its exception wins over a failure to
    resume.
    """
    tc._handle.pause_faults()
    try:
        result = f(tc)
    except BaseException:
        with contextlib.suppress(Exception):
            tc._handle.unpause_faults()
        raise
    tc._handle.unpause_faults()
    return result
