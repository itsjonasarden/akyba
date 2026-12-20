# Assistant fixtures

Headless streams of each agent, in the shapes their CLIs write them (`claude -p --output-format
stream-json --verbose`, `codex exec --json`, `agy --output-format stream-json`), checked against
real runs on 2026-12-20 (Claude Code 2.1.353, codex-cli 0.179.0, agy 1.6.1) and trimmed. Every id,
path, address and message in them is made up. The turns' tool-call lines are written to the same
shapes; the parser reads only the answer, the session and the usage from them.
