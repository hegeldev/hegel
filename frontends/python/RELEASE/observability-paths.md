RELEASE_TYPE: minor

This release changes the Python `observability` setting to treat strings and
path objects as literal directories. Use `True` for `.hegel/observed/` and
`False` to disable file output. For example, replace `observability="disabled"`
with `observability=False` to avoid writing files to `./disabled/`. An empty
string now selects the working directory.

`Settings.observability` now reports `False` for disabled file output and
`True` for the default directory. Passing `None` still disables file output.
