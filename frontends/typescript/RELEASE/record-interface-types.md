RELEASE_TYPE: patch

This patch lets an interface be the type argument of `gs.record`, as in `gs.record<Person>({ ... })`, which previously failed to typecheck with TS2344 because interfaces have no implicit index signature.
