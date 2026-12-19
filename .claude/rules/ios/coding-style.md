---
description: How Swift in the iPhone app is written: names, files, constants, comments.
paths:
  - 'ios/**/*.swift'
---

# Coding style

- Four spaces, lines up to about 120 characters. Formatting follows the project's formatter once
  it has one.
- Types and protocols UpperCamelCase; everything else lowerCamelCase; `let` unless it changes.
- Names are words, not abbreviations: `connection`, not `conn`; `fileManager`, not `fm`.
- A file is named after its main type (`PaneScreen.swift`). Screens live in `Screens/`, shared
  views in `Views/`.
- Constants private to a file go in a `private enum Constants`, each with a line saying why it's
  that value:

  ```swift
  private enum Constants {
      /// How long a lost connection waits before trying again, doubling up to a minute.
      static let firstRetry = Duration.seconds(1)
  }
  ```

- Comments say why, in plain sentences, as in the Rust code. Not what the next line does.
