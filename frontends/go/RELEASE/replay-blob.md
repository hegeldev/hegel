RELEASE_TYPE: patch

This patch adds `hegel.WithReplay(blob)`, which replays the reproduction blob of a failure instead of generating test cases, and a matching repeatable `--replay` flag for `hegel.Workload` ([hegel-go#191](https://github.com/hegeldev/hegel-go/issues/191)). Failure reports now end with the option to paste in place of the bare `reproduction blob:` line:

```
To reproduce this failure, add this option to the test:
    hegel.WithReplay("AAIAAAAACgEAAABlAAoBAAAACg==")
```

Every blob given is replayed and every failure it reproduces is reported. A run whose blobs no longer fail is an error, so a fixed failure reminds you to remove the option. An empty blob is ignored, so `hegel.WithReplay(*flagValue)` only replays when the flag is set.
