RELEASE_TYPE: patch

This patch adds `hegel_antithesis_setup_complete`, which tells [Antithesis](https://antithesis.com/) that setup is over and, on tenants running Antithesis 69 or later, waits until the first Antithesis rollout starts, which marks the start of the fuzzing campaign. Everything a driver does before the call runs once and is shared by every timeline, and everything after it runs afresh in each timeline. Outside Antithesis the call does nothing, and on older tenants or under `snouty validate` it reports setup complete and returns at once.

libhegel now sends its Antithesis events, assertions and setup complete, through libvoidstar's `fuzz_json_data` and `fuzz_flush`, as the Antithesis SDKs do, and falls back to appending them to `$ANTITHESIS_OUTPUT_DIR/sdk.jsonl` when libvoidstar cannot be loaded. A failure to report setup complete is logged rather than raised, as a failure to report an assertion already was.
