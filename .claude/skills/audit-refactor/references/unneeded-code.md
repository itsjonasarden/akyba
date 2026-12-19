# Unneeded code

Code the change didn't need. The builder reads this list before calling a change done and removes
each match from their own diff; `audit-refactor` reports each match it finds. One list, two readers.

Each item is removed, or the commit says why the change needs it.

## Scope

- **A need nobody has**: an option, a setting, a parameter or a mode the task didn't ask for.
- **An edit outside the task**: a rename, a reformat or a cleanup in code the task doesn't touch for
  its own reasons. It goes in its own commit (AGENTS.md: one change per commit).
- **An unrequested fallback**: a default, a retry or a second path that hides a failure nobody asked
  to hide. A failure shows, in words (red, with what to do next).

## Structure

- **A pass-through function**: it only calls another with the same arguments. Call that one.
- **A helper with one caller**: put the code back where it's called, unless its name explains a rule
  the call site doesn't.
- **A trait with one implementation**: remove it and use the type. If nothing gets worse (no fake in
  a test, no second source), it wasn't needed. The iPhone's services are the exception: they're
  protocols so previews and tests can hand in a fake.
- **Versioned names and shims**: `foo_v2`, `new_foo`, `legacy_foo`, or an adapter keeping an old
  call shape alive. Change the callers. The phone protocol is the exception: an older app meets a
  newer Mac, so a message keeps its old shape as [phone-protocol.md](../../../rules/phone-protocol.md)
  says.
- **A value off the scale**: a size, a space or a colour written by hand where a token exists.

## State and errors

- **A guard for an impossible state**: a check on a value the types or the caller already rule out.
  Guard at the edge (an agent's output, a file, the network, the phone), not inside.
- **Swallowing an error**: `let _ =`, `.ok()` or `unwrap_or_default()` on a `Result` whose
  failure the person should hear about, without a comment saying why it's safe to ignore.
- **Two booleans kept in step**: `is_loading` and `is_ready` that must change together. One enum
  with named cases.

## Work and the main thread

- **Blocking the main thread**: git, a file read, a process or a wait in a render or an event
  handler. `cx.background_spawn`, and update when it answers.
- **Work on every frame**: something computed in `render` that could be computed when its input
  changes.
- **A process per item**: one `git` or `gh` call inside a loop over rows, where one call can answer
  for all.
- **Work that outlives its view**: a task or a timer nobody keeps or cancels.

## Comments

- **A narrating comment**: says what the next line does, a "Step 1:", or speaks to the reader as an
  assistant would.
