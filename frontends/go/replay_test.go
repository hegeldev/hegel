package hegel

import (
	"errors"
	"io"
	"regexp"
	"strings"
	"testing"

	"hegel.dev/go/hegel/internal/libhegel"
)

var reproducerPattern = regexp.MustCompile(`hegel\.WithReplay\("([^"]+)"\)`)

// failAtLeast is a property over one drawn integer that fails when it is at
// least min, so its shrunk counterexample is min.
func failAtLeast(min int64, drawn *[]int64) testBody {
	return func(tc TestCase) {
		x := Draw(tc, Integers[int64](0, 1000))
		if drawn != nil {
			*drawn = append(*drawn, x)
		}
		if x >= min {
			tc.Fail()
		}
	}
}

// replayOpts returns hermetic run options with the given extra options
// applied, writing output to out.
func replayOpts(out io.Writer, opts ...Option) runOptions {
	o := applyOpts(append([]Option{WithDerandomize(true), WithDatabase("")}, opts...))
	o.output = out
	return o
}

// replay runs fn with a WithReplay option for each blob, discarding output.
func replay(fn testBody, blobs ...string) error {
	var opts []Option
	for _, blob := range blobs {
		opts = append(opts, WithReplay(blob))
	}
	return runWithContext(libhegel.NewContext(), fn, replayOpts(io.Discard, opts...))
}

// blobFor runs fn until it fails and returns the blob its failure report
// tells the user to replay.
func blobFor(t *testing.T, fn testBody) string {
	t.Helper()
	var out strings.Builder
	opts := replayOpts(&out, WithReproductionBlob(true))
	err := runWithContext(libhegel.NewContext(), fn, opts)
	if !errors.Is(err, errPropTestFailed) {
		t.Fatalf("run = %v, want a failure", err)
	}
	if !strings.Contains(out.String(), "To reproduce this failure, add this option to the test:\n") {
		t.Fatalf("report lacks the reproduce instruction:\n%s", out.String())
	}
	match := reproducerPattern.FindStringSubmatch(out.String())
	if match == nil {
		t.Fatalf("report lacks a WithReplay line:\n%s", out.String())
	}
	return match[1]
}

// assertDidNotReproduce checks err is the run error for blobs that all missed.
func assertDidNotReproduce(t *testing.T, err error) {
	t.Helper()
	if !errors.Is(err, errDidNotReproduce) {
		t.Fatalf("replay = %v, want errDidNotReproduce", err)
	}
	if !errors.Is(err, errRunFailed) {
		t.Fatalf("replay = %v, want a run error, so Test reports it with t.Fatal", err)
	}
	if errors.Is(err, errPropTestFailed) {
		t.Fatalf("replay = %v, want no property failure", err)
	}
}

// The replay runs only the counterexample, once, and prints it without a new
// reproducer: the user already holds the blob.
func TestWithReplayReproducesFailure(t *testing.T) {
	t.Parallel()
	blob := blobFor(t, failAtLeast(10, nil))
	var drawn []int64
	var out strings.Builder
	err := runWithContext(libhegel.NewContext(), failAtLeast(10, &drawn), replayOpts(&out, WithReplay(blob)))
	if !errors.Is(err, errPropTestFailed) {
		t.Fatalf("replay = %v, want a failure", err)
	}
	if len(drawn) != 1 || drawn[0] != 10 {
		t.Fatalf("replay drew %v, want only the counterexample [10]", drawn)
	}
	if !strings.Contains(out.String(), "= 10") {
		t.Fatalf("replay report lacks the draw:\n%s", out.String())
	}
	if reproducerPattern.MatchString(out.String()) {
		t.Fatalf("replay report repeats the reproducer:\n%s", out.String())
	}
}

func TestWithReplayFixedFailureDoesNotReproduce(t *testing.T) {
	t.Parallel()
	blob := blobFor(t, failAtLeast(10, nil))
	assertDidNotReproduce(t, replay(failAtLeast(2000, nil), blob))
}

// A blob whose recording no longer fits the test's draws (here the test draws
// one more value than was recorded) misses instead of generating fresh data.
func TestWithReplayChangedTestDoesNotReproduce(t *testing.T) {
	t.Parallel()
	blob := blobFor(t, failAtLeast(10, nil))
	assertDidNotReproduce(t, replay(func(tc TestCase) {
		Draw(tc, Integers[int64](0, 1000))
		Draw(tc, Integers[int64](0, 1000))
		tc.Fail()
	}, blob))
}

func TestWithReplayInvalidBlob(t *testing.T) {
	t.Parallel()
	err := replay(failAtLeast(10, nil), "not a blob")
	if !errors.Is(err, libhegel.E_INVALID_ARG) {
		t.Fatalf("replay = %v, want E_INVALID_ARG", err)
	}
}

// Every blob is replayed, and every failure is reported.
func TestWithReplayReportsEveryFailure(t *testing.T) {
	t.Parallel()
	low := blobFor(t, failAtLeast(10, nil))
	high := blobFor(t, failAtLeast(500, nil))
	var drawn []int64
	err := replay(failAtLeast(10, &drawn), low, high)
	if got := strings.Count(err.Error(), errPropTestFailed.Error()); got != 2 {
		t.Fatalf("replay = %v, want two failures", err)
	}
	if len(drawn) != 2 || drawn[0] != 10 || drawn[1] != 500 {
		t.Fatalf("replay drew %v, want [10 500]", drawn)
	}
}

// A blob that no longer reproduces does not hide one that does.
func TestWithReplayReportsReproducedAmongFixed(t *testing.T) {
	t.Parallel()
	low := blobFor(t, failAtLeast(10, nil))
	high := blobFor(t, failAtLeast(500, nil))
	err := replay(failAtLeast(500, nil), low, high)
	if errors.Is(err, errDidNotReproduce) {
		t.Fatalf("replay = %v, want the reproduced failure", err)
	}
	if got := strings.Count(err.Error(), errPropTestFailed.Error()); got != 1 {
		t.Fatalf("replay = %v, want one failure", err)
	}
}

// An empty blob is ignored, so the run generates test cases as usual.
func TestWithReplayEmptyBlobGenerates(t *testing.T) {
	t.Parallel()
	if o := applyOpts([]Option{WithReplay("")}); o.replays != nil {
		t.Fatalf("WithReplay(\"\") recorded %q", o.replays)
	}
	var drawn []int64
	opts := replayOpts(io.Discard, WithReplay(""), WithTestCases(5))
	if err := runWithContext(libhegel.NewContext(), failAtLeast(2000, &drawn), opts); err != nil {
		t.Fatalf("run = %v, want a pass", err)
	}
	if len(drawn) < 2 {
		t.Fatalf("run drew %v, want generated test cases", drawn)
	}
}

// An engine error while replaying is returned, not reported as a miss.
func TestWithReplayRunError(t *testing.T) {
	t.Parallel()
	lib := libhegel.Stub(t,
		uintptr(1), libhegel.OK, // settings_new
		uintptr(1), libhegel.OK, // run_start_blob
		uintptr(0), libhegel.E_BACKEND, "next boom", // next_test_case fails
	)
	err := runWithContext(lib, func(TestCase) {}, applyOpts([]Option{WithReplay("blob")}))
	if !errors.Is(err, libhegel.E_BACKEND) {
		t.Fatalf("replay = %v, want the run error", err)
	}
	if errors.Is(err, errDidNotReproduce) {
		t.Fatalf("replay = %v, want no did-not-reproduce error", err)
	}
}

// The flag is repeatable, drops empty values like WithReplay, and replaces
// the WithReplay options passed in code.
func TestReplayFlag(t *testing.T) {
	t.Parallel()
	f := &replayFlag{}
	for _, blob := range []string{"a", "", "b"} {
		if err := f.Set(blob); err != nil {
			t.Fatal(err)
		}
	}
	if f.String() != "a,,b" {
		t.Errorf("String=%q", f.String())
	}
	o := applyOpts([]Option{WithReplay("from-code"), f.Option()})
	if strings.Join(o.replays, " ") != "a b" {
		t.Errorf("replays=%q, want [a b]", o.replays)
	}
}

func TestWorkloadReplayFlag(t *testing.T) {
	t.Parallel()
	blob := blobFor(t, failAtLeast(10, nil))
	var drawn []int64
	args := []string{"prog", "--database=", "--replay", blob}
	body := func(tc TestCase) { failAtLeast(10, &drawn)(tc) }
	err := workload(1, args, io.Discard, io.Discard, body, []Option{WithReplay("not a blob")})
	if !errors.Is(err, errPropTestFailed) {
		t.Fatalf("workload = %v, want the replayed failure", err)
	}
	if len(drawn) != 1 || drawn[0] != 10 {
		t.Fatalf("workload drew %v, want [10]", drawn)
	}
}
