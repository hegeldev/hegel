package hegel

import "hegel.dev/go/hegel/internal/antithesisbridge"

func init() {
	antithesisbridge.Registered = antithesisbridge.Hooks[TestCase]{
		WithFaultsPaused: withFaultsPaused,
	}
}

// withFaultsPaused runs f between a pause and an unpause of fault injection
// on tc, aborting tc when either fails. f does not run when the pause fails.
// The unpause is deferred so it also happens when f panics or calls
// [runtime.Goexit]; the panic then continues unchanged, winning over a
// failing unpause.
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
