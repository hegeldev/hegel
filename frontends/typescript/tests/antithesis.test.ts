import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { chmodSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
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

  it("unpauses when the callback throws", () => {
    rejecting("none");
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

  it("unpauses when an async callback rejects", async () => {
    rejecting("none");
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

  it("raises a failing unpause as a usage error once the callback returns", () => {
    rejecting("--unpause");
    expect(() =>
      hegel.test((tc) => {
        hegel.antithesis.withFaultsPaused(tc, () => undefined);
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

  it("lets an exception in the callback win over a failing unpause", () => {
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
  });

  it("lets an async callback's rejection win over a failing unpause", async () => {
    rejecting("--unpause");
    const spy = quietly();
    await expect(
      hegel.testAsync(async (tc) => {
        await hegel.antithesis.withFaultsPaused(tc, async () => {
          throw new Error("boom");
        });
      }, once),
    ).rejects.toThrow("boom");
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
