package antithesis

import (
	"errors"
	"testing"

	"hegel.dev/go/hegel/internal/libhegel"
)

func TestSetupCompletePanicsOnAnEngineError(t *testing.T) {
	newContext = func() *libhegel.Context {
		return libhegel.Stub(t, libhegel.E_INVALID_HANDLE, "no context")
	}
	t.Cleanup(func() { newContext = libhegel.NewContext })
	defer func() {
		err, ok := recover().(error)
		if !ok || !errors.Is(err, libhegel.E_INVALID_HANDLE) {
			t.Fatalf("panic = %v, want E_INVALID_HANDLE", err)
		}
	}()
	SetupComplete()
}
