module Hegel.FSharp.Tests.AntithesisTests

open System
open Xunit
open Hegel
open Hegel.FSharp

let private once =
    Settings(Database = Database.Disabled, Verbosity = Verbosity.Quiet, PrintBlob = false, TestCases = 1L)

[<Fact>]
let ``setupComplete returns outside Antithesis`` () =
    Assert.Null(Environment.GetEnvironmentVariable "ANTITHESIS_OUTPUT_DIR")
    Antithesis.setupComplete ()

[<Fact>]
let ``withFaultsPaused hands the callback the test case and returns its result`` () =
    let report =
        Hegel.test (
            once,
            fun tc ->
                let drawn =
                    Antithesis.withFaultsPaused tc (fun inner ->
                        Assert.Same(tc, inner)
                        inner.Draw(Gen.constant [ 1; 2 ]))

                Assert.Equal<int list>([ 1; 2 ], drawn)
        )

    Assert.True report.Passed

[<Fact>]
let ``withFaultsPaused rethrows the callback's exception`` () =
    let e =
        Assert.Throws<InvalidOperationException>(fun () ->
            Hegel.test (once, (fun tc -> Antithesis.withFaultsPaused tc (fun _ -> invalidOp "boom")))
            |> ignore)

    Assert.Equal("boom", e.Message)
