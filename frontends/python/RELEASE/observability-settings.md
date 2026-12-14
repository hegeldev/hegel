RELEASE_TYPE: patch

This patch adds the `observability` and `observability_phases` settings. `observability` is `None` by default, which writes no files. `""` (or `True`) writes a JSON Lines record of each observed test case and the run statistics under `.hegel/observed`, and a directory path writes them there instead. `observability_phases` takes the `Phase` members whose test cases are recorded, `generate` and `target` by default. Each reproduced final failure gets a separate record regardless of the selected phases. Other replays and blob reproductions are excluded.
