---
description: Words people see in the iPhone app: localizable, interpolated, in Akyba's voice.
paths:
  - 'ios/**/*.swift'
  - 'ios/**/*.xcstrings'
---

# Words people see

- Every string a person sees is localizable: SwiftUI's own `Text("…")` and `String(localized:)`,
  kept in the app's String Catalog (`Localizable.xcstrings`).
- Words with values in them use interpolation in the localized string, not concatenation.
- The words follow Akyba's rules: sentence case, plain, buttons say what happens, errors say what
  went wrong and what to do.
