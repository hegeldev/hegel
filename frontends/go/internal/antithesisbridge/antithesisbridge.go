// Package antithesisbridge hands package hegel's fault control to package
// antithesis.
//
// Pausing faults on a test case goes through the unexported methods of
// hegel.TestCase, which only package hegel can call. Package hegel cannot
// export them without making them part of its own API, and cannot import
// package antithesis, which imports it. It stores what package antithesis
// needs here when it is initialized, and package antithesis, initialized
// after it, reads it.
package antithesisbridge

// Hooks is the set of functions package antithesis calls.
//
// TestCase stands for hegel.TestCase, which this package cannot name without
// importing package hegel.
type Hooks[TestCase any] struct {
	// WithFaultsPaused runs f with fault injection paused on tc.
	WithFaultsPaused func(tc TestCase, f func())
}

// Registered is the Hooks value package hegel stores.
//
// It is typed any because its type argument is a type of package hegel.
// Package antithesis asserts it to the instantiation it expects, once, when
// it is initialized.
var Registered any
