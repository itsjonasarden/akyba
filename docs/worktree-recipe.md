# Worktree recipe

A new worktree has the code but nothing git ignores: no dependencies, no builds. Akyba guesses how to
set it up from the lockfile (`pnpm-lock.yaml`, `uv.lock`, `go.sum` and the like), and how to start it
from `dev` scripts or `bin/dev`. To change the steps, **Create worktree recipe** (the repository's ⋯)
saves the guess to `.akyba/worktree.json`, to edit and commit:

```json
{
  "setup": ["pnpm install", "pnpm --filter @acme/shared build"],
  "run": { "api": "pnpm --filter api dev", "web": "pnpm --filter web dev" },
  "cleanup": "docker compose down",
  "checks": { "lint": "pnpm lint", "test": "pnpm test" }
}
```

| Field     | Runs                                                                                                                                  |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `setup`   | In a new worktree, before the agent starts, which it does only if this worked. **Set up this worktree** (the pane's ⋯) runs it again. |
| `run`     | **Start the app** opens a terminal for each command.                                                                                  |
| `cleanup` | In a worktree before it's removed, to stop its containers, say.                                                                       |
| `checks`  | **Run a check** (the pane's ⋯) runs one or all. A failure goes to the agent with its log.                                             |

- Every field is optional. A list of steps stops at the first that fails.
- Files git ignores that worktrees still need (local config, certificates) go in `.worktreeinclude`,
  written like `.gitignore`.
- Each checkout gets a block of ten ports, the same every time. `AKYBA_PORT` is the first (42000,
  42010…), so two worktrees' servers don't clash:

```json
"run": {
  "api": "PORT=$((AKYBA_PORT + 1)) pnpm --filter api dev",
  "web": "API_URL=http://localhost:$((AKYBA_PORT + 1)) pnpm --filter web dev --port $AKYBA_PORT"
}
```
