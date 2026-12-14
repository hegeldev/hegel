# See what your test generates

A property-based test is only as good as the inputs it checks, and it's not
always obvious what those are. Hegel has several ways to look.

## Statistics

Set `show_statistics=True` to see how long each phase took, how many cases
passed, failed or were invalid, and why the run stopped. Hegel also reports
distinct failures, shrink attempts and improvements, nondeterminism replays
and the highest target scores when applicable. With observability enabled,
a phase also shows the time spent drawing data when every case has a draw
timing. Include `Phase.shrink` in `observability_phases` to time draws during
shrinking.

To see which inputs the test generated, record events. {meth}`tc.event(label)
<hegel.TestCase.event>` counts the test cases in which `label` occurred, and
{meth}`tc.event_value(label, value) <hegel.TestCase.event_value>` summarises a
number across test cases:

```python
@hegel.test(show_statistics=True, test_cases=200)
def test_lists(tc):
    xs = tc.draw(gs.lists(gs.integers()))
    tc.event("empty" if not xs else "non-empty")
    tc.event_value("length", len(xs))
    ...
```

```
Statistics (over 200 test cases):
  * empty: 5.0% of test cases
  * non-empty: 95.0% of test cases
  * length: count 200, min 0, median 5, mean 5.25, p90 8, max 19
  - during generate phase (0.0312 seconds):
    - Typical runtimes: < 1ms
    - 200 passing, 0 failing, and 0 invalid test cases

  - Stopped because settings.test_cases=200
```

Event percentages use passing and failing generation cases, including
targeted cases. Each label counts once per case. Numeric summaries include
every value recorded for that label, even within the same case.

Hegel writes the statistics to standard error. Under pytest, run with `-s`
to see them for passing tests.

To turn on statistics for a whole run without editing any tests, set the
`HEGEL_STATISTICS` environment variable:

```bash
HEGEL_STATISTICS=1 pytest -s test_lists.py
```

## Verbose output

With `verbosity="verbose"`, Hegel prints every test case as it runs, with the
values it drew and any notes:

```bash
pytest -s --hegel-verbosity=verbose test_lists.py
```

Each test case's lines are printed as soon as they are final, so a
long-running or stateful test shows its progress as it runs, and a failing test
case ends with one line saying where it failed and with what exception
(`--hegel-verbosity=debug` prints its full traceback instead). This is a lot of output, but it's the most direct
way to see what a test is doing.

## Looking at a generator's values

To get a feel for a generator by itself, draw from it in a small test that
fails on purpose, or prints:

```python
@hegel.test(test_cases=10, database="")
def test_show(tc):
    print(tc.draw(gs.emails()))
```
