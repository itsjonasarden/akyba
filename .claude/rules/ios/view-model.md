---
description: How a screen's model is written and handed down.
paths:
  - 'ios/Akyba/Screens/**'
  - 'ios/Akyba/Views/**'
---

# Screen models

- Every screen has a model, `XScreen.Model`, in `XScreen+Model.swift` next to it:

  ```swift
  extension XScreen {
      @MainActor @Observable
      final class Model {
          // state and what changes it
      }
  }
  ```

- The screen owns it as `@State private var model = Model()` (or built in `init` from what's passed
  in) and hands it down with `.environment(model)`. Subviews read it with
  `@Environment(XScreen.Model.self) private var model`.
- Only where a subview needs a binding: `@Bindable var model = model` at the top of its `body`, then
  `$model.something`. Not for plain changes.
- State changes live in the model. A view calls `model.toggleSomething()`; it doesn't reach in and
  edit the model's collections itself.
- The model's nested types go in an extension below it, in the same file.
