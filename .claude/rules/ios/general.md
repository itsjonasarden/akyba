---
description: The iPhone app's general rules: iOS 18, Swift 6, the checklist and how to finish. Loaded with any of the iPhone app's code.
paths:
  - 'ios/**'
---

# General

- iOS 18 and later, Swift 6 language mode with strict concurrency. Guard anything newer with
  `if #available`.
- Ask before guessing. When a requirement is unclear, say so before writing code.
- Simple beats clever: the smallest code that does the job, and does it completely.
- Do what was asked, nothing more. Don't add files, features or documents nobody asked for.
- Look at the working copy before editing (`git status`, `git diff`). Someone may have changed
  code since you last read it; their changes stay.

## Checklist

- No force unwrapping and no `try!`. An `expect`-style crash needs a comment saying what must be
  true.
- Every error has a way back for the person: a message in words and something to do next.
- Edge cases handled: nothing yet, empty, invalid, lost connection, the Mac gone away.
- No god objects: a model or view past a few hundred lines is split.
- No stringly typed APIs: enums and types, not strings that mean something.
- Public types and anything surprising have a doc comment saying why.

## Finishing

- Build before calling it done, and fix every warning you introduced.
- For a change you can see, run it (simulator or device) and look at it in both appearances, light
  and dark. Say what you checked, and what you didn't.
- Use Xcode's MCP tools when they're available (build, previews, documentation search). Look up
  Apple APIs you haven't used in this project in Apple's documentation before using them.
