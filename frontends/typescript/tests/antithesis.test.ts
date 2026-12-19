import { afterAll, afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { chmodSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import * as hegel from "@hegeldev/hegel";
import * as gs from "@hegeldev/hegel/generators";

/**
 * The program `ANTITHESIS_FAULT_CONTROL` names: it appends its argument to
 * `log`, then exits with status 3 when that argument is the flag written to
 * `rejected`, and with 0 otherwise.
 */
const SCRIPT =
  '#!/bin/sh\necho "$1" >> "$(dirname "$0")/log"\n' +
  '[ "$1" = "$(cat "$(dirname "$0")/rejected")" ] && exit 3\nexit 0\n';

let dir: string;

beforeAll(() => {
  dir = mkdtempSync(join(tmpdir(), "hegel-fault-control-"));
  writeFileSync(join(dir, "fault-control"), SCRIPT);
  chmodSync(join(dir, "fault-control"), 0o755);
});

afterAll(() => {
  rmSync(dir, { recursive: true, force: true });
});

afterEach(() => {
  vi.unstubAllEnvs();
});

/** Point `ANTITHESIS_FAULT_CONTROL` at the script, rejecting `flag`. */
function rejecting(flag: string): void {
  writeFileSync(join(dir, "rejected"), flag);
  writeFileSync(join(dir, "log"), "");
  vi.stubEnv("ANTITHESIS_FAULT_CONTROL", join(dir, "fault-control"));
}

/** The flags the script has been run with since {@link rejecting}. */
function log(): string {
  return readFileSync(join(dir, "log"), "utf8");
}

const once: hegel.Settings = {
  testCases: 1,
  database: hegel.Database.disabled,
  derandomize: true,
};

const quietly = () => vi.spyOn(console, "error").mockImplementation(() => undefined);

describe("setupComplete", () => {
  it("returns outside Antithesis", () => {
    vi.stubEnv("ANTITHESIS_OUTPUT_DIR", undefined);
    expect(hegel.antithesis.setupComplete()).toBeUndefined();
  });
});

describe("withFaultsPaused", () => {
  it("just runs the callback outside Antithesis", () => {
    vi.stubEnv("ANTITHESIS_FAULT_CONTROL", undefined);
    hegel.test((tc) => {
      expect(hegel.antithesis.withFaultsPaused(tc, (tc) => tc.draw(gs.just(7)))).toBe(7);
    }, once);
  });

  it("runs between a pause and an unpause, and the callback can draw", () => {
    rejecting("none");
    let drawn: number | undefined;
    hegel.test((tc) => {
      drawn = hegel.antithesis.withFaultsPaused(tc, (tc) => {
        expect(log()).toBe("--pause\n");
        return tc.draw(gs.just(7));
      });
      expect(log()).toBe("--pause\n--unpause\n");
    }, once);
    expect(drawn).toBe(7);
  });

  it("keeps faults paused until an async callback settles", async () => {
    rejecting("none");
    let drawn: number | undefined;
    await hegel.testAsync(async (tc) => {
      drawn = await hegel.antithesis.withFaultsPaused(tc, async (tc) => {
        await Promise.resolve();
        expect(log()).toBe("--pause\n");
        return tc.draw(gs.just(7));
      });
      expect(log()).toBe("--pause\n--unpause\n");
    }, once);
    expect(drawn).toBe(7);
  });

  it("keeps faults paused until a thenable settles", async () => {
    rejecting("none");
    await hegel.testAsync(async (tc) => {
      const thenable: PromiseLike<number> = {
        then: (resolve) => {
          expect(log()).toBe("--pause\n");
          return Promise.resolve(7).then(resolve);
        },
      };
      expect(await hegel.antithesis.withFaultsPaused(tc, () => thenable)).toBe(7);
      expect(log()).toBe("--pause\n--unpause\n");
    }, once);
  });

  it("unpauses a callback still pending when the test case ends", async () => {
    rejecting("none");
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const pending: Promise<number>[] = [];
    const body = (tc: hegel.TestCase) => {
      pending.push(hegel.antithesis.withFaultsPaused(tc, () => gate.then(() => 7)));
    };
    hegel.test(body, once);
    await hegel.testAsync(body, once);
    expect(log()).toBe("--pause\n--unpause\n--pause\n--unpause\n");
    release();
    expect(await Promise.all(pending)).toEqual([7, 7]);
    expect(log()).toBe("--pause\n--unpause\n--pause\n--unpause\n");
  });

  it("raises a failing unpause of a callback pending when the test case ends", async () => {
    rejecting("--unpause");
    let pending: Promise<void> | undefined;
    expect(() =>
      hegel.test((tc) => {
        pending = hegel.antithesis.withFaultsPaused(tc, async () => undefined);
      }, once),
    ).toThrow(/--unpause exited with status 3/);
    await pending;
    expect(log()).toBe("--pause\n--unpause\n");
  });

  it("raises a failing pause as a usage error, without running the callback", () => {
    rejecting("--pause");
    const callback = vi.fn();
    let error: unknown;
    try {
      hegel.test((tc) => {
        hegel.antithesis.withFaultsPaused(tc, callback);
      }, once);
    } catch (e) {
      error = e;
    }
    expect(error).toBeInstanceOf(hegel.EngineError);
    expect((error as Error).message).toBe(
      `hegel_pause_faults failed: ANTITHESIS_FAULT_CONTROL=${dir}/fault-control --pause exited with status 3`,
    );
    expect(callback).not.toHaveBeenCalled();
    expect(log()).toBe("--pause\n");
  });

  it("raises a failing unpause as a usage error once the callback returns, even if caught", () => {
    rejecting("--unpause");
    expect(() =>
      hegel.test((tc) => {
        expect(() => hegel.antithesis.withFaultsPaused(tc, () => undefined)).toThrow(
          /--unpause exited with status 3/,
        );
      }, once),
    ).toThrow(/--unpause exited with status 3/);
    expect(log()).toBe("--pause\n--unpause\n");
  });

  it("raises a failing unpause once an async callback resolves", async () => {
    rejecting("--unpause");
    await expect(
      hegel.testAsync(async (tc) => {
        await hegel.antithesis.withFaultsPaused(tc, async () => undefined);
      }, once),
    ).rejects.toThrow(/--unpause exited with status 3/);
  });

  it("unpauses when the callback throws, and its error wins over a failing unpause", () => {
    rejecting("--unpause");
    const spy = quietly();
    expect(() =>
      hegel.test((tc) => {
        hegel.antithesis.withFaultsPaused(tc, () => {
          throw new Error("boom");
        });
      }, once),
    ).toThrow("boom");
    spy.mockRestore();
    expect(log()).toMatch(/^(--pause\n--unpause\n)+$/);
  });

  it("unpauses when the test case is rejected inside the callback", () => {
    rejecting("none");
    expect(() =>
      hegel.test((tc) => {
        hegel.antithesis.withFaultsPaused(tc, (tc) => tc.reject());
      }, once),
    ).toThrow(hegel.UnsatisfiableError);
    expect(log()).toMatch(/^(--pause\n--unpause\n)+$/);
  });

  it("unpauses when an async callback rejects, and its error wins over a failing unpause", async () => {
    rejecting("--unpause");
    const spy = quietly();
    await expect(
      hegel.testAsync(async (tc) => {
        await hegel.antithesis.withFaultsPaused(tc, async () => {
          await Promise.resolve();
          throw new Error("boom");
        });
      }, once),
    ).rejects.toThrow("boom");
    spy.mockRestore();
    expect(log()).toMatch(/^(--pause\n--unpause\n)+$/);
  });

  it("lets a failing pauseFaults invariant win over a failing unpause", async () => {
    rejecting("--unpause");
    const spy = quietly();
    const machine = (check: () => void | Promise<void>) => ({
      rules: { noop: () => {} },
      invariants: { broken: { check, pauseFaults: true } },
    });
    expect(() =>
      hegel.test((tc) => {
        hegel.stateful.run(
          tc,
          machine(() => {
            throw new Error("broken");
          }),
          {},
        );
      }, once),
    ).toThrow("broken");
    await expect(
      hegel.testAsync(async (tc) => {
        await hegel.stateful.runAsync(
          tc,
          machine(async () => {
            throw new Error("broken");
          }),
          {},
        );
      }, once),
    ).rejects.toThrow("broken");
    spy.mockRestore();
  });

  it("is not supported in an explicit example", () => {
    expect(() =>
      new hegel.Hegel((tc) => {
        hegel.antithesis.withFaultsPaused(tc, () => undefined);
      })
        .settings(once)
        .example()
        .runSync(),
    ).toThrow("Pausing faults is not supported in explicit test cases");
  });
});
