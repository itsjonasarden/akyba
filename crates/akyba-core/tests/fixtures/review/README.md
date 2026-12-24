# Review fixtures

Headless streams of each agent asked for a review, in the shapes their CLIs write them (`claude -p
--output-format stream-json --verbose`, `codex exec --json`, `agy --output-format stream-json`), the
same shapes as the assistants' fixtures beside them, which were checked against real runs. These were
written by hand, never taken from a run: every id, path and finding in them is made up. Codex's
findings and Antigravity's findings text come fenced, as agents sometimes answer even with a schema.
