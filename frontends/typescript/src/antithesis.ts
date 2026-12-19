/**
 * Running under [Antithesis](https://antithesis.com/).
 *
 * An Antithesis driver starts the system under test, calls
 * {@link setupComplete}, then does its per-timeline setup, with faults
 * paused so the setup itself is not interrupted, and runs its state
 * machines:
 *
 * ```ts
 * import * as hegel from "@hegeldev/hegel";
 * import * as gs from "@hegeldev/hegel/generators";
 * import { Db } from "./db.js";
 *
 * // Start the system under test: this runs once, before Antithesis takes
 * // its snapshot.
 * hegel.antithesis.setupComplete();
 *
 * // Everything from here runs afresh in every timeline.
 * await hegel.testAsync(async (tc) => {
 *   const db = await hegel.antithesis.withFaultsPaused(tc, async (tc) => {
 *     let db: Db | undefined;
 *     while (db === undefined) {
 *       // The database may still be recovering from a healed fault.
 *       db = await Db.connect("db:5432").catch(async () => {
 *         await new Promise((resolve) => setTimeout(resolve, 100));
 *         return undefined;
 *       });
 *     }
 *     const rows = tc.draw(gs.integers({ minValue: 0, maxValue: 10 }));
 *     for (let key = 0; key < rows; key++) {
 *       await db.insert(key, tc.draw(gs.text()));
 *     }
 *     return db;
 *   });
 *   await hegel.stateful.runAsync(tc, databaseMachine, { db });
 * });
 * ```
 *
 * @packageDocumentation
 */

import { entryEngine } from "./runtime.js";
import type { DataSource, TestCase } from "./testCase.js";

/**
 * Tell Antithesis that setup is over, then wait for the fuzzing campaign to
 * start.
 *
 * On tenants running Antithesis 69 or later this returns once the first
 * Antithesis rollout starts, which marks the start of the fuzzing campaign.
 * A later call, or one from a process started after the first rollout,
 * returns at once. On older tenants, or under `snouty validate`, it reports
 * setup complete and returns at once. Outside Antithesis it does nothing, and
 * in a browser, where there is no Antithesis, it always does nothing.
 *
 * A failure to report setup complete, or to watch for the first rollout, is
 * logged to stderr, and the call returns without waiting.
 *
 * The wait is synchronous, like every call into the engine: it blocks the
 * thread, event loop included, until the campaign starts.
 */
export function setupComplete(): void {
  entryEngine().antithesisSetupComplete();
}

/**
 * Run `f` with fault injection paused, as for per-timeline setup or a check
 * that must observe the system under test without a fault landing in the
 * middle of it. `f` gets `tc` to draw from, and its result is returned. When
 * `f` returns a `Promise`, so does `withFaultsPaused`, and faults stay paused
 * until it settles. Faults resume when `f` returns or throws. Outside
 * Antithesis it just runs `f`.
 *
 * Pausing stops new faults and heals ongoing ones, but the system under test
 * may still take a while to recover: nodes may be restarting and connections
 * retrying. Write `f` to wait for the system to be ready, for example by
 * retrying its first request, rather than assuming it already is.
 *
 * ```ts
 * hegel.testAsync(async (tc) => {
 *   const db = await hegel.antithesis.withFaultsPaused(tc, async (tc) => {
 *     let db: Db | undefined;
 *     while (db === undefined) {
 *       // The database may still be recovering from a healed fault.
 *       db = await Db.connect("db:5432").catch(async () => {
 *         await new Promise((resolve) => setTimeout(resolve, 100));
 *         return undefined;
 *       });
 *     }
 *     const rows = tc.draw(gs.integers({ minValue: 0, maxValue: 10 }));
 *     for (let key = 0; key < rows; key++) {
 *       await db.insert(key, tc.draw(gs.text()));
 *     }
 *     return db;
 *   });
 *   // Run the state machines against `db`.
 * });
 * ```
 *
 * When Antithesis's fault-control program fails to pause faults, `f` does
 * not run and this throws an {@link EngineError}, which aborts the run as a
 * usage error rather than failing the test case. When only resuming faults
 * fails, it throws that error once `f` has returned; when `f` throws, its
 * error wins.
 */
export function withFaultsPaused<R>(tc: TestCase, f: (tc: TestCase) => Promise<R>): Promise<R>;
export function withFaultsPaused<R>(tc: TestCase, f: (tc: TestCase) => R): R;
export function withFaultsPaused<R>(tc: TestCase, f: (tc: TestCase) => R): R {
  const dataSource = tc.dataSource();
  dataSource.pauseFaults();
  let result: R;
  try {
    result = f(tc);
  } catch (error) {
    unpauseAfterFailure(dataSource);
    throw error;
  }
  if (result instanceof Promise) {
    return result.then(
      (value: unknown) => {
        dataSource.unpauseFaults();
        return value;
      },
      (error: unknown) => {
        unpauseAfterFailure(dataSource);
        throw error;
      },
    ) as R;
  }
  dataSource.unpauseFaults();
  return result;
}

function unpauseAfterFailure(dataSource: DataSource): void {
  try {
    dataSource.unpauseFaults();
  } catch {
    return;
  }
}
