RELEASE_TYPE: patch

This patch adds concurrent stateful testing to `stateful.runAsync`. Set `minConcurrency` and `maxConcurrency` to let asynchronous rules overlap. Rules still run one at a time by default.
