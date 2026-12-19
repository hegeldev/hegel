package hegel_test

import (
	"database/sql"
	"time"

	"hegel.dev/go/hegel"
)

type ledger struct {
	db *sql.DB
}

func (l *ledger) RuleInsert(tc hegel.TestCase) {
	key := hegel.Draw(tc, hegel.Integers(0, 1000))
	value := hegel.Draw(tc, hegel.Text())
	if _, err := l.db.Exec("INSERT INTO kv (key, value) VALUES ($1, $2) ON CONFLICT (key) DO UPDATE SET value = $2", key, value); err != nil {
		tc.Errorf("insert %d: %v", key, err)
	}
}

func (l *ledger) InvariantReadable(tc hegel.TestCase) {
	var rows int
	if err := l.db.QueryRow("SELECT count(*) FROM kv").Scan(&rows); err != nil {
		tc.Errorf("count rows: %v", err)
	}
}

func connectAndSeed(tc hegel.TestCase) *sql.DB {
	db, err := sql.Open("postgres", "postgres://db:5432/app")
	if err != nil {
		tc.Errorf("open: %v", err)
	}
	// The database may still be recovering from a healed fault.
	for db.Ping() != nil {
		time.Sleep(100 * time.Millisecond)
	}
	for key := range hegel.Draw(tc, hegel.Integers(0, 10)) {
		value := hegel.Draw(tc, hegel.Text())
		if _, err := db.Exec("INSERT INTO kv (key, value) VALUES ($1, $2)", key, value); err != nil {
			tc.Errorf("seed %d: %v", key, err)
		}
	}
	return db
}

// A driver for a key-value store backed by PostgreSQL. It runs as the main
// function of the workload binary that Antithesis starts, and needs a
// PostgreSQL driver registered as "postgres", as by importing
// github.com/lib/pq.
func ExampleWithFaultsPaused() {
	// Start the system under test here: this runs once, before Antithesis
	// takes its snapshot.
	hegel.AntithesisSetupComplete()
	// The one test case runs afresh in every timeline.
	hegel.Workload(func(tc hegel.TestCase) {
		db := hegel.WithFaultsPaused(tc, connectAndSeed)
		defer db.Close()
		hegel.RunStateful(tc, &ledger{db: db}, hegel.WithConcurrency(), hegel.WithPauseFaultsInvariants("InvariantReadable"))
	}, hegel.WithTestCases(1))
}
