package hegel

import "hegel.dev/go/hegel/internal/libhegel"

// AntithesisSetupComplete tells Antithesis that setup is over, then waits for the fuzzing campaign to start.
//
// An [Antithesis] driver starts the system under test, then calls
// AntithesisSetupComplete: everything before it runs once and is shared by
// every timeline, and everything after it runs afresh in each timeline. It
// then runs one test case with [Workload] and [WithTestCases](1), doing its
// per-timeline setup in [WithFaultsPaused]. The WithFaultsPaused example
// shows a whole driver.
//
// On tenants running Antithesis 69 or later it returns once the first
// Antithesis rollout starts, which marks the start of the fuzzing campaign.
// A later call, or one from a process started after the first rollout,
// returns at once. On older tenants, or under snouty validate, it reports
// setup complete and returns at once. Outside Antithesis it does nothing.
//
// A failure to report setup complete, or to watch for the first rollout, is
// logged to stderr, and the call returns without waiting.
//
// [Antithesis]: https://antithesis.com/
func AntithesisSetupComplete() {
	libhegel.AntithesisSetupComplete()
}

// WithFaultsPaused runs f with Antithesis fault injection paused, and returns what f returns.
//
// Use it for per-timeline setup, or for a check that must observe the
// system under test without a fault landing in the middle of it. f gets tc,
// so it can draw. Faults resume when f returns, panics or calls
// [runtime.Goexit], so f must finish its work before it returns. Outside
// Antithesis it just runs f.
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
func WithFaultsPaused[R any](tc TestCase, f func(TestCase) R) R {
	var result R
	withFaultsPaused(tc, func() { result = f(tc) })
	return result
}

func withFaultsPaused(tc TestCase, f func()) {
	if err := tc.pauseFaults(); err != nil {
		tc.abort(err)
	}
	returned := false
	defer func() {
		if err := tc.unpauseFaults(); err != nil && returned {
			tc.abort(err)
		}
	}()
	f()
	returned = true
}
