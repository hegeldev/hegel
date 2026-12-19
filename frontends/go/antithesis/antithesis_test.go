package antithesis_test

import (
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"

	"hegel.dev/go/hegel"
	"hegel.dev/go/hegel/antithesis"
)

const faultControlScript = `#!/bin/sh
echo "$1" >> "$(dirname "$0")/log"
[ "$1" = "$(cat "$(dirname "$0")/rejected")" ] && exit 3
exit 0
`

type faultControl struct {
	dir string
}

func rejecting(t *testing.T, flag string) faultControl {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("libhegel runs the Antithesis fault-control program only on Unix")
	}
	dir := t.TempDir()
	program := filepath.Join(dir, "fault-control")
	if err := os.WriteFile(program, []byte(faultControlScript), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "rejected"), []byte(flag), 0o644); err != nil {
		t.Fatal(err)
	}
	t.Setenv("ANTITHESIS_FAULT_CONTROL", program)
	return faultControl{dir: dir}
}

func (fc faultControl) log(t *testing.T) string {
	t.Helper()
	data, err := os.ReadFile(filepath.Join(fc.dir, "log"))
	if errors.Is(err, os.ErrNotExist) {
		return ""
	}
	if err != nil {
		t.Fatal(err)
	}
	return string(data)
}

func runOnce(fn func(hegel.TestCase)) error {
	return hegel.Run(fn, hegel.WithTestCases(1), hegel.WithDatabase(""), hegel.WithDerandomize(true))
}

func recoverPanic(fn func()) (recovered any) {
	defer func() { recovered = recover() }()
	fn()
	return nil
}

func TestSetupCompleteReturnsOutsideAntithesis(t *testing.T) {
	antithesis.SetupComplete()
}

func TestWithFaultsPausedOutsideAntithesisJustRunsTheCallback(t *testing.T) {
	t.Setenv("ANTITHESIS_FAULT_CONTROL", filepath.Join(t.TempDir(), "missing"))
	hegel.Test(t, func(ht *hegel.T) {
		got := antithesis.WithFaultsPaused(ht, func(tc hegel.TestCase) int {
			if tc != hegel.TestCase(ht) {
				tc.Errorf("the callback got %v, not the test case passed in", tc)
			}
			return hegel.Draw(tc, hegel.Integers(3, 3))
		})
		if got != 3 {
			ht.Fatalf("WithFaultsPaused returned %d, want 3", got)
		}
	}, hegel.WithTestCases(5), hegel.WithDatabase(""))
}

func TestWithFaultsPausedRunsBetweenAPauseAndAnUnpauseAndCanDraw(t *testing.T) {
	fc := rejecting(t, "none")
	var during, after string
	var drawn int
	err := runOnce(func(tc hegel.TestCase) {
		drawn = antithesis.WithFaultsPaused(tc, func(tc hegel.TestCase) int {
			during = fc.log(t)
			return hegel.Draw(tc, hegel.Just(7))
		})
		after = fc.log(t)
	})
	if err != nil {
		t.Fatal(err)
	}
	if drawn != 7 {
		t.Errorf("drawn = %d, want 7", drawn)
	}
	if during != "--pause\n" {
		t.Errorf("log inside the callback = %q, want one pause", during)
	}
	if after != "--pause\n--unpause\n" {
		t.Errorf("log after the callback = %q, want a pause then an unpause", after)
	}
}

func TestWithFaultsPausedUnpausesWhenTheCallbackPanics(t *testing.T) {
	fc := rejecting(t, "none")
	recovered := recoverPanic(func() {
		err := runOnce(func(tc hegel.TestCase) {
			antithesis.WithFaultsPaused(tc, func(hegel.TestCase) int { panic("boom") })
		})
		t.Errorf("Run returned %v instead of replaying the panic", err)
	})
	if recovered != "boom" {
		t.Fatalf("panic = %v, want boom", recovered)
	}
	if log := fc.log(t); !strings.HasSuffix(log, "--pause\n--unpause\n") || strings.Count(log, "--pause\n") != strings.Count(log, "--unpause\n") {
		t.Errorf("log = %q, want every pause matched by an unpause", log)
	}
}

func TestWithFaultsPausedUnpausesWhenTheCallbackExitsTheGoroutine(t *testing.T) {
	fc := rejecting(t, "none")
	done := make(chan struct{})
	go func() {
		defer close(done)
		runOnce(func(tc hegel.TestCase) {
			antithesis.WithFaultsPaused(tc, func(hegel.TestCase) int {
				runtime.Goexit()
				return 0
			})
		})
	}()
	<-done
	if log := fc.log(t); log != "--pause\n--unpause\n" {
		t.Errorf("log = %q, want a pause then an unpause", log)
	}
}

func TestAFailingPauseIsAUsageError(t *testing.T) {
	fc := rejecting(t, "--pause")
	ran := false
	err := runOnce(func(tc hegel.TestCase) {
		antithesis.WithFaultsPaused(tc, func(hegel.TestCase) int {
			ran = true
			return 0
		})
	})
	if err == nil || !strings.Contains(err.Error(), "fault-control --pause exited with status 3") {
		t.Fatalf("Run = %v, want the failing pause", err)
	}
	if strings.Contains(err.Error(), "property test failed") {
		t.Errorf("Run = %v, want a usage error rather than a failing test case", err)
	}
	if ran {
		t.Error("the callback ran although the pause failed")
	}
	if log := fc.log(t); log != "--pause\n" {
		t.Errorf("log = %q, want only the pause", log)
	}
}

func TestAFailingUnpauseIsAUsageError(t *testing.T) {
	fc := rejecting(t, "--unpause")
	err := runOnce(func(tc hegel.TestCase) {
		antithesis.WithFaultsPaused(tc, func(hegel.TestCase) int { return 0 })
	})
	if err == nil || !strings.Contains(err.Error(), "fault-control --unpause exited with status 3") {
		t.Fatalf("Run = %v, want the failing unpause", err)
	}
	if strings.Contains(err.Error(), "property test failed") {
		t.Errorf("Run = %v, want a usage error rather than a failing test case", err)
	}
	if log := fc.log(t); log != "--pause\n--unpause\n" {
		t.Errorf("log = %q, want a pause then an unpause", log)
	}
}

func TestAPanicInWithFaultsPausedWinsOverAFailingUnpause(t *testing.T) {
	rejecting(t, "--unpause")
	recovered := recoverPanic(func() {
		err := runOnce(func(tc hegel.TestCase) {
			antithesis.WithFaultsPaused(tc, func(hegel.TestCase) int { panic("boom") })
		})
		t.Errorf("Run returned %v instead of replaying the panic", err)
	})
	if recovered != "boom" {
		t.Fatalf("panic = %v, want boom", recovered)
	}
}
