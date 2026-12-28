import { describe, test, expect, vi } from "vitest";
import * as hegel from "@hegeldev/hegel";
import * as gs from "@hegeldev/hegel/generators";
import { Pool, run, runAsync, DEFAULT_STEP_COUNT, type StateMachine } from "../src/stateful.js";
import { getLibhegel } from "../src/session.js";

/**
 * Run `body` as a Hegel test with deterministic settings and return the
 * report of its failing example (written to stderr), followed by a line
 * holding the message of the error the test threw.
 */
function captureReplay(body: (tc: hegel.TestCase) => void, testCases = 200): string {
  const lines: string[] = [];
  const spy = vi.spyOn(console, "error").mockImplementation((...args: unknown[]) => {
    lines.push(args.map(String).join(" "));
  });
  try {
    hegel.test(body, {
      testCases,
      database: hegel.Database.disabled,
      derandomize: true,
      printBlob: false,
    });
    lines.push("Passed");
  } catch (error) {
    lines.push(`Thrown: ${(error as Error).message}`);
  } finally {
    spy.mockRestore();
  }
  return lines.join("\n");
}

const deterministic: Partial<hegel.Settings> = {
  database: hegel.Database.disabled,
  derandomize: true,
};

// ---------------------------------------------------------------------------
// Rules and invariants
// ---------------------------------------------------------------------------

interface Stack {
  items: number[];
}

const stackMachine: StateMachine<Stack> = {
  rules: {
    push: (tc, stack) => {
      stack.items.push(tc.draw(gs.integers()));
    },
    pop: (tc, stack) => {
      tc.assume(stack.items.length > 0);
      stack.items.pop();
    },
    pushPop: (tc, stack) => {
      const element = tc.draw(gs.integers());
      const before = [...stack.items];
      stack.items.push(element);
      expect(stack.items.pop()).toBe(element);
      expect(stack.items).toEqual(before);
    },
  },
  invariants: {
    lengthAgreesWithEmptiness: (_tc, stack) => {
      expect(stack.items.length === 0).toBe(stack.items.length === 0);
    },
  },
};

describe("stateful.run", () => {
  test("a correct machine passes", () =>
    hegel.test(
      (tc) => {
        run(tc, stackMachine, { items: [] });
      },
      { testCases: 20 },
    ));

  test("a machine with no invariants passes", () =>
    hegel.test(
      (tc) => {
        run(tc, { rules: { noop: () => {} } }, {});
      },
      { testCases: 5 },
    ));

  test("a heavily weighted rule is chosen more often than an equal one", () => {
    const counts = { light: 0, heavy: 0 };
    hegel.test(
      (tc) => {
        run(
          tc,
          {
            rules: {
              light: {
                apply: () => {
                  counts.light++;
                },
              },
              heavy: {
                apply: () => {
                  counts.heavy++;
                },
                weight: 20,
              },
            },
          },
          {},
          { stepCount: 1 },
        );
      },
      { ...deterministic, testCases: 200 },
    );
    expect(counts.light).toBeGreaterThan(0);
    expect(counts.heavy).toBeGreaterThan(counts.light);
  });

  test("a violated invariant fails the test with the invariant's error", () => {
    interface Linear {
      state: number;
    }
    const step = (expected: number) => (tc: hegel.TestCase, s: Linear) => {
      tc.assume(s.state === expected);
      s.state += 1;
    };
    const linear: StateMachine<Linear> = {
      rules: { zero: step(0), one: step(1), two: step(2), three: step(3) },
      invariants: {
        upperBound: (_tc, s) => {
          if (s.state >= 4) throw new Error(`state reached ${s.state}`);
        },
      },
    };
    expect(() =>
      hegel.test((tc) => {
        run(tc, linear, { state: 0 });
      }, deterministic),
    ).toThrow(/state reached 4/);
  });

  test("a rule that throws fails the test with the rule's error", () => {
    expect(() =>
      hegel.test((tc) => {
        run(
          tc,
          {
            rules: {
              alwaysFails: () => {
                throw new Error("boom");
              },
            },
          },
          {},
        );
      }, deterministic),
    ).toThrow(/boom/);
  });

  test("irrelevant steps are shrunk away and the replay names each step", () => {
    interface Counter {
      count: number;
    }
    const bump: StateMachine<Counter> = {
      rules: {
        bump: (_tc, s) => {
          s.count += 1;
        },
        noop: () => {},
      },
      invariants: {
        belowThree: (_tc, s) => {
          if (s.count >= 3) throw new Error(`count is ${s.count}`);
        },
      },
    };
    const output = captureReplay((tc) => {
      run(tc, bump, { count: 0 });
    });
    expect(output).toBe(
      [
        "Checking invariants on the initial state.",
        "Step 1: bump {",
        "}",
        "Step 2: bump {",
        "}",
        "Step 3: bump {",
        "}",
        "Invariant belowThree failed:",
        "Thrown: count is 3",
      ].join("\n"),
    );
  });

  test("the replay shows a rule's draws and names a failing rule", () => {
    const output = captureReplay((tc) => {
      run(
        tc,
        {
          rules: {
            tooBig: (tc) => {
              const n = tc.draw(gs.integers({ minValue: 0, maxValue: 100 }));
              if (n >= 10) throw new Error(`${n} is too big`);
            },
          },
        },
        {},
      );
    });
    expect(output).toBe(
      [
        "Step 1: tooBig {",
        "  const draw_1 = 10;",
        "}",
        "Rule tooBig failed:",
        "Thrown: 10 is too big",
      ].join("\n"),
    );
  });

  test("the replay prints a pool's values, and only the value a filtered draw accepts", () => {
    const output = captureReplay((tc) => {
      const pool = new Pool<string>(tc);
      for (const name of ["a", "b", "c"]) pool.add(name);
      run(
        tc,
        {
          rules: {
            pick: (tc) => {
              tc.draw(pool.valuesReusable(), "any");
              tc.draw(
                pool.valuesConsumed().filter((name) => name !== "a"),
                "taken",
              );
              throw new Error("picked");
            },
          },
        },
        {},
      );
    });
    expect(output).toBe(
      [
        "Step 1: pick {",
        '  const any_1 = "a";',
        '  const taken_1 = "b";',
        "}",
        "Rule pick failed:",
        "Thrown: picked",
      ].join("\n"),
    );
  });

  test("a rejected step is reported as a violated assumption in the replay", () => {
    // Rejection is not transactional: `mark` has already flipped the flag
    // when its assumption fails, so the minimal failing case keeps the
    // rejected step and the replay shows how it ended.
    interface Marked {
      marked: boolean;
    }
    const output = captureReplay((tc) => {
      run<Marked>(
        tc,
        {
          rules: {
            mark: (tc, s) => {
              s.marked = true;
              tc.assume(false);
            },
          },
          invariants: {
            unmarked: (_tc, s) => {
              if (s.marked) throw new Error("marked");
            },
          },
        },
        { marked: false },
      );
    });
    expect(output).toBe(
      [
        "Checking invariants on the initial state.",
        "Step 1: mark {",
        "  Rule stopped early due to violated assumption.",
        "}",
        "Invariant unmarked failed:",
        "Thrown: marked",
      ].join("\n"),
    );
  });

  test("invariants are checked on the initial state", () => {
    const output = captureReplay((tc) => {
      run(
        tc,
        {
          rules: {
            increment: (_tc, s) => {
              s.num += 1;
            },
          },
          invariants: {
            nonZero: (_tc, s) => {
              if (s.num === 0) throw new Error("num is 0");
            },
          },
        },
        { num: 0 },
      );
    });
    expect(output).toBe(
      [
        "Checking invariants on the initial state.",
        "Invariant nonZero failed:",
        "Thrown: num is 0",
      ].join("\n"),
    );
  });

  test("every invariant runs at each guaranteed check", () => {
    expect(() =>
      hegel.test((tc) => {
        run(
          tc,
          {
            rules: { noop: () => {} },
            invariants: {
              first: (_tc, s) => {
                s.firstRan = true;
              },
              second: (_tc, s) => {
                if (s.firstRan) throw new Error("all invariants ran");
              },
            },
          },
          { firstRan: false },
        );
      }, deterministic),
    ).toThrow(/all invariants ran/);
  });

  test("a persistent violation is caught despite sampling", () => {
    expect(() =>
      hegel.test((tc) => {
        run(
          tc,
          {
            rules: {
              breakIt: (_tc, s) => {
                s.broken = true;
              },
            },
            invariants: {
              notBroken: (_tc, s) => {
                if (s.broken) throw new Error("machine is broken");
              },
            },
          },
          { broken: false },
        );
      }, deterministic),
    ).toThrow(/machine is broken/);
  });

  test("invariants are sampled rather than run after every rule", () => {
    let rulesRun = 0;
    let invariantsRun = 0;
    hegel.test(
      (tc) => {
        run(
          tc,
          {
            rules: {
              count: () => {
                rulesRun++;
              },
            },
            invariants: {
              // The object form without `alwaysCheck` is sampled too.
              count: {
                check: () => {
                  invariantsRun++;
                },
              },
            },
          },
          {},
        );
      },
      { testCases: 20, ...deterministic },
    );
    expect(invariantsRun).toBeGreaterThanOrEqual(2);
    expect(invariantsRun).toBeLessThan(rulesRun / 4);
  });

  test("alwaysCheck invariants run after every rule", () => {
    hegel.test(
      (tc) => {
        run(
          tc,
          {
            rules: {
              step: (_tc, s) => {
                s.uncheckedSteps += 1;
              },
            },
            invariants: {
              atMostOneStepSinceLastCheck: {
                alwaysCheck: true,
                check: (_tc, s) => {
                  if (s.uncheckedSteps > 1) {
                    throw new Error(`invariant missed ${s.uncheckedSteps} rules`);
                  }
                  s.uncheckedSteps = 0;
                },
              },
            },
          },
          { uncheckedSteps: 0 },
        );
      },
      { testCases: 20, ...deterministic },
    );
  });

  test("alwaysCheck invariants are not sampled while sampled ones still are", () => {
    let rulesRun = 0;
    let sampledRuns = 0;
    let alwaysRuns = 0;
    hegel.test(
      (tc) => {
        run(
          tc,
          {
            rules: {
              count: () => {
                rulesRun++;
              },
            },
            invariants: {
              sampled: () => {
                sampledRuns++;
              },
              always: {
                alwaysCheck: true,
                check: () => {
                  alwaysRuns++;
                },
              },
            },
          },
          {},
        );
      },
      { testCases: 20, ...deterministic },
    );
    // Every rule plus the initial and final states.
    expect(alwaysRuns).toBeGreaterThan(rulesRun);
    expect(sampledRuns).toBeLessThan(rulesRun / 4);
  });
});

// ---------------------------------------------------------------------------
// Pausing faults
// ---------------------------------------------------------------------------

describe("pauseFaults invariants", () => {
  /** Spies on the engine's pause and unpause calls, which pass through to the real library. */
  function spyOnFaults() {
    const lib = getLibhegel();
    return { pause: vi.spyOn(lib, "pauseFaults"), unpause: vi.spyOn(lib, "unpauseFaults") };
  }

  /** `true` while a pause is outstanding on the spied engine. */
  const paused = (spies: ReturnType<typeof spyOnFaults>) =>
    spies.pause.mock.calls.length === spies.unpause.mock.calls.length + 1;

  test("a pauseFaults invariant runs between pause and unpause; the others do not", () => {
    const spies = spyOnFaults();
    let pausedRuns = 0;
    let plainRuns = 0;
    try {
      hegel.test(
        (tc) => {
          run(
            tc,
            {
              rules: { noop: () => {} },
              invariants: {
                paused: {
                  pauseFaults: true,
                  alwaysCheck: true,
                  check: () => {
                    expect(paused(spies)).toBe(true);
                    pausedRuns++;
                  },
                },
                explicitlyUnpaused: {
                  pauseFaults: false,
                  check: () => {
                    expect(paused(spies)).toBe(false);
                    plainRuns++;
                  },
                },
                plain: () => {
                  expect(paused(spies)).toBe(false);
                  plainRuns++;
                },
              },
            },
            {},
          );
        },
        { testCases: 10, ...deterministic },
      );
      expect(pausedRuns).toBeGreaterThan(0);
      expect(plainRuns).toBeGreaterThan(0);
      expect(spies.pause).toHaveBeenCalledTimes(pausedRuns);
      expect(spies.unpause).toHaveBeenCalledTimes(pausedRuns);
    } finally {
      vi.restoreAllMocks();
    }
  });

  test("invariants without the flag never pause", () => {
    const spies = spyOnFaults();
    try {
      hegel.test(
        (tc) => {
          run(
            tc,
            {
              rules: { noop: () => {} },
              invariants: { sampled: () => {}, always: { alwaysCheck: true, check: () => {} } },
            },
            {},
          );
        },
        { testCases: 10, ...deterministic },
      );
      expect(spies.pause).not.toHaveBeenCalled();
      expect(spies.unpause).not.toHaveBeenCalled();
    } finally {
      vi.restoreAllMocks();
    }
  });

  test("a throwing pauseFaults invariant still unpauses", () => {
    const spies = spyOnFaults();
    try {
      expect(() =>
        hegel.test((tc) => {
          run(
            tc,
            {
              rules: {
                increment: (_tc, s) => {
                  s.value += 1;
                },
              },
              invariants: {
                belowThree: {
                  pauseFaults: true,
                  check: (_tc, s) => {
                    expect(paused(spies)).toBe(true);
                    if (s.value >= 3) throw new Error(`value is ${s.value}`);
                  },
                },
              },
            },
            { value: 0 },
          );
        }, deterministic),
      ).toThrow(/value is 3/);
      expect(spies.pause.mock.calls.length).toBeGreaterThan(0);
      expect(spies.unpause).toHaveBeenCalledTimes(spies.pause.mock.calls.length);
    } finally {
      vi.restoreAllMocks();
    }
  });

  test("an asynchronous pauseFaults invariant is unpaused once it settles", async () => {
    const spies = spyOnFaults();
    let pausedRuns = 0;
    try {
      await expect(
        hegel.testAsync(async (tc) => {
          await runAsync(
            tc,
            {
              rules: {
                increment: async (_tc, s) => {
                  await Promise.resolve();
                  s.value += 1;
                },
              },
              invariants: {
                belowThree: {
                  pauseFaults: true,
                  check: async (_tc, s) => {
                    expect(paused(spies)).toBe(true);
                    await Promise.resolve();
                    expect(paused(spies)).toBe(true);
                    pausedRuns++;
                    if (s.value >= 3) throw new Error(`value is ${s.value}`);
                  },
                },
                plain: async () => {
                  await Promise.resolve();
                  expect(paused(spies)).toBe(false);
                },
              },
            },
            { value: 0 },
          );
        }, deterministic),
      ).rejects.toThrow(/value is 3/);
      expect(pausedRuns).toBeGreaterThan(0);
      expect(spies.pause).toHaveBeenCalledTimes(pausedRuns);
      expect(spies.unpause).toHaveBeenCalledTimes(pausedRuns);
    } finally {
      vi.restoreAllMocks();
    }
  });
});

// ---------------------------------------------------------------------------
// Step budget
// ---------------------------------------------------------------------------

/**
 * Run `testCases` cases of a one-rule machine whose rule rejects its
 * assumption when `reject(attempt)` says so; return the number of completed
 * steps per test case.
 */
function completedSteps(
  testCases: number,
  stepCount: number | undefined,
  reject: (attempt: number) => boolean = () => false,
): number[] {
  const counts: number[] = [];
  hegel.test(
    (tc) => {
      let completed = 0;
      let attempts = 0;
      run(
        tc,
        {
          rules: {
            step: (tc) => {
              attempts++;
              tc.assume(!reject(attempts));
              completed++;
            },
          },
        },
        {},
        stepCount === undefined ? undefined : { stepCount },
      );
      counts.push(completed);
    },
    { testCases, ...deterministic },
  );
  return counts;
}

describe("step budget", () => {
  test("every test case runs at least one step", () => {
    expect(completedSteps(100, undefined).every((c) => c >= 1)).toBe(true);
  });

  test("the default cap is 50 steps, reached most of the time", () => {
    expect(DEFAULT_STEP_COUNT).toBe(50);
    const counts = completedSteps(100, undefined);
    expect(counts.every((c) => c <= 50)).toBe(true);
    expect(counts.filter((c) => c === 50).length).toBeGreaterThan(counts.length / 2);
  });

  test("stepCount replaces the default cap", () => {
    const counts = completedSteps(100, 7);
    expect(counts.every((c) => c >= 1 && c <= 7)).toBe(true);
    expect(counts.filter((c) => c === 7).length).toBeGreaterThan(counts.length / 2);
  });

  test("rejected steps do not consume the budget", () => {
    // The rule rejects every other attempt, yet most cases still complete
    // the full budget of successful steps.
    const counts = completedSteps(100, 10, (attempt) => attempt % 2 === 1);
    expect(counts.every((c) => c <= 10)).toBe(true);
    expect(counts.filter((c) => c === 10).length).toBeGreaterThan(counts.length / 2);
  });
});

// ---------------------------------------------------------------------------
// Usage errors
// ---------------------------------------------------------------------------

describe("usage errors", () => {
  test("a machine with no rules is rejected", () => {
    expect(() =>
      hegel.test((tc) => {
        run(tc, { rules: {} }, {});
      }, deterministic),
    ).toThrow(/cannot run a state machine with no rules/);
  });

  test("a rule weight that is not finite and positive is rejected", () => {
    for (const weight of [0, -1, NaN, Infinity]) {
      expect(() =>
        hegel.test((tc) => {
          run(tc, { rules: { noop: { apply: () => {}, weight } } }, {});
        }, deterministic),
      ).toThrow(/the weight of rule noop must be finite and positive/);
    }
  });

  test("a stepCount below 1 or non-integral is rejected", () => {
    for (const stepCount of [0, -3, 2.5]) {
      expect(() =>
        hegel.test((tc) => {
          run(tc, { rules: { noop: () => {} } }, {}, { stepCount });
        }, deterministic),
      ).toThrow(/stepCount must be a positive integer/);
    }
  });

  test("run rejects a rule that returns a Promise", () => {
    expect(() =>
      hegel.test((tc) => {
        run(
          tc,
          {
            rules: {
              // Rejects after `run` has already given up on it: the detached
              // rejection must be swallowed rather than surface as unhandled.
              slow: async () => {
                await Promise.resolve();
                throw new Error("too late");
              },
            },
          },
          {},
        );
      }, deterministic),
    ).toThrow(/returned a Promise.*runAsync/);
  });
});

// ---------------------------------------------------------------------------
// Async machines
// ---------------------------------------------------------------------------

describe("stateful.runAsync", () => {
  test("rejects invalid worker counts and groups before starting a machine", async () => {
    await hegel.testAsync(
      async (tc) => {
        for (const [minConcurrency, maxConcurrency] of [
          [0, 1],
          [3, 2],
          [1.5, 2],
          [1, NaN],
          [2, 2 ** 32],
        ]) {
          await expect(
            runAsync(tc, stackMachine, { items: [] }, { minConcurrency, maxConcurrency }),
          ).rejects.toThrow(/concurrency bounds/);
        }
        for (const groups of [[], ["a", "a"], [1] as unknown as string[]]) {
          const machine = { rules: { add: { apply: () => {}, groups } } };
          await expect(runAsync(tc, machine, {}, { minConcurrency: 2 })).rejects.toThrow(
            /distinct groups/,
          );
        }
      },
      { ...deterministic, testCases: 1 },
    );
  });

  test("keeps disjoint groups apart even when a worker rejects its rule", async () => {
    const seen = new Set<string>();
    let rejections = 0;
    await hegel.testAsync(
      async (tc) => {
        const running: string[] = [];
        const rule = (group: string) => ({
          groups: [group],
          async apply(worker: hegel.TestCase) {
            if (worker.draw(gs.booleans())) {
              rejections++;
              worker.assume(false);
            }
            seen.add(group);
            running.push(group);
            await Promise.resolve();
            expect(new Set(running)).toEqual(new Set([group]));
            running.pop();
          },
        });
        await runAsync(
          tc,
          { rules: { read: rule("readers"), write: rule("writers") } },
          {},
          { maxConcurrency: 3, stepCount: 5 },
        );
      },
      { ...deterministic, testCases: 20 },
    );
    expect(seen.size).toBe(2);
    expect(rejections).toBeGreaterThan(0);
  });

  test("waits for outstanding rules when a peer fails", async () => {
    let overlaps = 0;
    await hegel.testAsync(
      async (tc) => {
        let started = 0;
        let finished = 0;
        const fail = async (worker: hegel.TestCase) => {
          const index = started++;
          if (index === 0) {
            await new Promise((resolve) => setTimeout(resolve, 1));
            worker.draw(gs.booleans());
          } else {
            overlaps++;
          }
          finished++;
          throw new Error(`failure ${index}`);
        };
        const error = await runAsync(
          tc,
          { rules: { fail } },
          {},
          { minConcurrency: 2, stepCount: 1 },
        ).catch((error: unknown) => error);
        expect(error).toEqual(started ? new Error("failure 0") : undefined);
        expect(finished).toBe(started);
      },
      { ...deterministic, testCases: 20 },
    );
    expect(overlaps).toBeGreaterThan(0);
  });

  test("only overlaps rules when requested and always joins before checking invariants", async () => {
    for (const concurrency of [1, 2]) {
      let peak = 0;
      await hegel.testAsync(
        async (tc) => {
          const state = { active: 0 };
          await runAsync(
            tc,
            {
              rules: {
                async increment(worker, s) {
                  peak = Math.max(peak, ++s.active);
                  await Promise.resolve();
                  worker.draw(gs.booleans());
                  s.active--;
                },
              },
              invariants: {
                joined: {
                  alwaysCheck: true,
                  check: (_, s) => {
                    expect(s.active).toBe(0);
                  },
                },
              },
            },
            state,
            { stepCount: 4, minConcurrency: concurrency },
          );
          expect(state.active).toBe(0);
        },
        { ...deterministic, testCases: 20 },
      );
      expect(peak).toBe(concurrency);
    }
  });

  test("awaits asynchronous rules and invariants", async () => {
    let steps = 0;
    await hegel.testAsync(
      async (tc) => {
        await runAsync(
          tc,
          {
            rules: {
              increment: async (_tc, s) => {
                await Promise.resolve();
                s.value += 1;
                steps++;
              },
              skip: async (tc) => {
                await Promise.resolve();
                tc.assume(false);
              },
              syncToo: (_tc, s) => {
                s.value += 1;
                steps++;
              },
            },
            invariants: {
              nonNegative: async (_tc, s) => {
                await Promise.resolve();
                expect(s.value).toBeGreaterThanOrEqual(0);
              },
            },
          },
          { value: 0 },
        );
      },
      { testCases: 20, ...deterministic },
    );
    expect(steps).toBeGreaterThan(0);
  });

  test("a rejected async invariant fails the test", async () => {
    await expect(
      hegel.testAsync(async (tc) => {
        await runAsync(
          tc,
          {
            rules: {
              increment: async (_tc, s) => {
                await Promise.resolve();
                s.value += 1;
              },
            },
            invariants: {
              belowThree: async (_tc, s) => {
                await Promise.resolve();
                if (s.value >= 3) throw new Error(`value is ${s.value}`);
              },
            },
          },
          { value: 0 },
        );
      }, deterministic),
    ).rejects.toThrow(/value is 3/);
  });
});

// ---------------------------------------------------------------------------
// Pools
// ---------------------------------------------------------------------------

describe("stateful.Pool", () => {
  test("rules draw values that earlier rules added", () => {
    interface Tracked {
      pool: Pool<number>;
      added: Set<number>;
      addedCount: number;
    }
    const tracked: StateMachine<Tracked> = {
      rules: {
        add: (tc, s) => {
          const n = tc.draw(gs.integers());
          s.pool.add(n);
          s.added.add(n);
          s.addedCount++;
        },
        reuse: (tc, s) => {
          const n = tc.draw(s.pool.valuesReusable());
          expect(s.added.has(n)).toBe(true);
        },
        consume: (tc, s) => {
          const before = s.pool.size;
          const n = tc.draw(s.pool.valuesConsumed());
          expect(s.added.has(n)).toBe(true);
          expect(s.pool.size).toBe(before - 1);
        },
      },
      invariants: {
        sizeIsBounded: (_tc, s) => {
          expect(s.pool.size).toBeLessThanOrEqual(s.addedCount);
        },
      },
    };
    hegel.test(
      (tc) => {
        run(tc, tracked, { pool: new Pool<number>(tc), added: new Set(), addedCount: 0 });
      },
      { testCases: 50, ...deterministic },
    );
  });

  test("a consumed value is never drawn again", () => {
    hegel.test(
      (tc) => {
        const elements = tc.draw(gs.sets(gs.integers()));
        tc.assume(elements.size > 0);
        const pool = new Pool<number>(tc);
        for (const element of elements) pool.add(element);
        const consumed = tc.draw(pool.valuesConsumed());
        expect(pool.size).toBe(elements.size - 1);
        run(
          tc,
          {
            rules: {
              draw: (tc) => {
                expect(tc.draw(pool.valuesReusable())).not.toBe(consumed);
              },
            },
          },
          {},
        );
      },
      { testCases: 50, ...deterministic },
    );
  });

  test("a draw from an empty pool rejects the step", () => {
    let drawsSucceeded = 0;
    hegel.test(
      (tc) => {
        const pool = new Pool<string>(tc);
        run(
          tc,
          {
            rules: {
              fill: () => {
                pool.add("x");
              },
              drain: (tc) => {
                // Rejects (rather than failing) while the pool is empty.
                tc.draw(pool.valuesConsumed());
                drawsSucceeded++;
              },
            },
          },
          {},
        );
      },
      { testCases: 30, ...deterministic },
    );
    expect(drawsSucceeded).toBeGreaterThan(0);
  });

  test("pool choices shrink like other draws", () => {
    // Each `charge` step deepens a charge from the pool; the failure needs a
    // chain of three, and the replay reports the shrunk chain.
    interface Charged {
      charges: Pool<{ depth: number }>;
    }
    const output = captureReplay((tc) => {
      run<Charged>(
        tc,
        {
          rules: {
            charge: (tc, s) => {
              const { depth } = tc.draw(s.charges.valuesReusable());
              s.charges.add({ depth: depth + 1 });
            },
            newCharge: (_tc, s) => {
              s.charges.add({ depth: 0 });
            },
            notTooDeep: (tc, s) => {
              const { depth } = tc.draw(s.charges.valuesReusable());
              if (depth >= 3) throw new Error(`depth ${depth} is not less than 3`);
            },
          },
        },
        { charges: new Pool(tc) },
      );
    }, 1000);
    expect(output).toContain("depth 3 is not less than 3");
    const stepLines = output.split("\n").filter((line) => line.startsWith("Step "));
    expect(stepLines).toHaveLength(5);
  });

  test("a filtered consuming draw consumes only the value it yields", () => {
    let rejectedSome = false;
    hegel.test(
      (tc) => {
        const pool = new Pool<number>(tc);
        for (let i = 0; i < 6; i++) pool.add(i);
        const even = tc.draw(pool.valuesConsumed().filter((x) => x % 2 === 0));
        if (even !== 0) rejectedSome = true;
        expect(even % 2).toBe(0);
        expect(pool.size).toBe(5);
        const rest = [0, 1, 2, 3, 4].map(() => tc.draw(pool.valuesConsumed()));
        expect(new Set([even, ...rest]).size).toBe(6);
      },
      { testCases: 100, ...deterministic },
    );
    expect(rejectedSome).toBe(true);
  });

  test("filters on a consuming draw chain, and stop once every value is rejected", () => {
    let accepted = 0;
    hegel.test(
      (tc) => {
        const pool = new Pool<number>(tc);
        const n = tc.draw(gs.integers({ minValue: 1, maxValue: 10 }));
        for (let i = 0; i < n; i++) pool.add(i);
        const value = tc.draw(
          pool
            .valuesConsumed()
            .filter((x) => x >= 1)
            .filter((x) => x % 2 === 1),
        );
        expect(value % 2).toBe(1);
        expect(pool.size).toBe(n - 1);
        accepted++;
      },
      { testCases: 100, ...deterministic },
    );
    expect(accepted).toBeGreaterThan(0);
  });

  test("a filtered reusable draw leaves the pool alone", () =>
    hegel.test(
      (tc) => {
        const pool = new Pool<number>(tc);
        for (let i = 0; i < 4; i++) pool.add(i);
        expect(tc.draw(pool.valuesReusable().filter((x) => x > 0))).toBeGreaterThan(0);
        expect(pool.size).toBe(4);
      },
      { testCases: 30, ...deterministic },
    ));

  test("pool draws are labelled by how they draw", () => {
    hegel.test(
      (tc) => {
        const pool = new Pool<number>(tc);
        expect(pool.valuesReusable().label.name).toBe("hegel.pool.values_reusable");
        expect(pool.valuesConsumed().label.name).toBe("hegel.pool.values_consumed");
        const filtered = pool.valuesConsumed().filter(() => true).label;
        expect(filtered.name).toBe("hegel.filter");
        expect(filtered.parts[0].name).toBe("hegel.pool.values_consumed");
      },
      { testCases: 1, ...deterministic },
    );
  });

  test("using a pool with another test case is an error", () => {
    let stale: Pool<number> | null = null;
    hegel.test(
      (tc) => {
        stale = new Pool<number>(tc);
        stale.add(1);
      },
      { testCases: 1, ...deterministic },
    );
    expect(() =>
      hegel.test(
        (tc) => {
          tc.draw(stale!.valuesReusable());
        },
        { testCases: 1, ...deterministic },
      ),
    ).toThrow(/belongs to a different test case/);
  });
});
