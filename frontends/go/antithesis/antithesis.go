// Package antithesis has what a Hegel workload needs to run under
// [Antithesis].
//
// An Antithesis driver starts the system under test, then calls
// [SetupComplete]: everything before it runs once and is shared by every
// timeline, and everything after it runs afresh in each timeline. Inside
// the property, it does its per-timeline setup in [WithFaultsPaused], so no
// fault interrupts the setup itself, and then runs its state machines:
//
//	func main() {
//		// Start the system under test.
//		antithesis.SetupComplete()
//		hegel.Workload(func(tc hegel.TestCase) {
//			db := antithesis.WithFaultsPaused(tc, connectAndSeed)
//			hegel.RunStateful(tc, &ledger{db: db}, hegel.WithConcurrency())
//		})
//	}
//
// The package example shows connectAndSeed in full. Outside Antithesis,
// [SetupComplete] does nothing and [WithFaultsPaused] just runs its
// callback, so the same workload runs anywhere.
//
// [Antithesis]: https://antithesis.com/
package antithesis

import (
	"hegel.dev/go/hegel"
	"hegel.dev/go/hegel/internal/antithesisbridge"
	"hegel.dev/go/hegel/internal/libhegel"
)

var hooks = antithesisbridge.Registered.(antithesisbridge.Hooks[hegel.TestCase])

var newContext = libhegel.NewContext

// SetupComplete tells Antithesis that setup is over, then waits for the fuzzing campaign to start.
//
// Call it once the system under test is up. On tenants running Antithesis 69
// or later it returns once the first Antithesis rollout starts, which marks
// the start of the fuzzing campaign. A later call, or one from a process
// started after the first rollout, returns at once. On older tenants, or
// under snouty validate, it reports setup complete and returns at once.
// Outside Antithesis it does nothing.
//
// A failure to report setup complete, or to watch for the first rollout, is
// logged to stderr, and the call returns without waiting.
func SetupComplete() {
	if err := newContext().AntithesisSetupComplete(); err != nil {
		panic(err)
	}
}

// WithFaultsPaused runs f with fault injection paused, and returns what f returns.
//
// Use it for per-timeline setup, or for a check that must observe the
// system under test without a fault landing in the middle of it. f gets tc,
// so it can draw. Faults resume when f returns, panics or calls
// [runtime.Goexit], as [testing.T.FailNow] does. Outside Antithesis it just
// runs f.
//
// Pausing stops new faults and heals ongoing ones, but the system under
// test may still take a while to recover: nodes may be restarting and
// connections retrying. Write f to wait for the system to be ready, for
// example by retrying its first request, rather than assuming it already
// is.
//
// When Antithesis's fault-control program fails to pause or resume faults,
// WithFaultsPaused aborts the test case, and the run fails with that error
// rather than reporting a failing test case. When the pause fails, f does
// not run. When f panics, its panic wins over a failing resume.
func WithFaultsPaused[R any](tc hegel.TestCase, f func(hegel.TestCase) R) R {
	var result R
	hooks.WithFaultsPaused(tc, func() { result = f(tc) })
	return result
}
