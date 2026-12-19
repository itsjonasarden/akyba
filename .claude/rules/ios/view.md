---
description: How the iPhone app's views and screens are built: structure, navigation, previews, looks.
paths:
  - 'ios/Akyba/Screens/**'
  - 'ios/Akyba/Views/**'
  - 'ios/Akyba/Design/**'
  - 'ios/Widgets/**'
---

# Views

- A small piece of UI is a `…View`. Something pushed onto a navigation stack is a `…Screen`, with
  a model of its own (see [view-model.md](view-model.md)).
- Break a view into small `fileprivate` structs rather than computed `@ViewBuilder` properties. A
  body reads as a short outline: a stack of named subviews. Move a subview to `Views/` once
  another screen needs it.
- A blank line between sibling subviews in a body.
- Nested types go in an extension at the bottom of the file, above any `#Preview`.
- A view whose properties are all `Equatable` (plus closures) conforms to `@MainActor Equatable`,
  comparing every property except the closures.
- Enums used by views are `Equatable`.
- Few comments in views; only for something unusual.

## Navigation: flow actions

A screen tells its parent where to go next through a `FlowActions` struct of closures, passed in
through `init`. It carries an `id` the parent keeps in `@State`, so the screen keeps its identity,
and `==` compares only that id. Subviews get the single closures they need, never the struct.

```swift
struct FlowActions: Equatable {
    let id: UUID
    let openPane: (PaneID) -> Void
    let close: () async -> Void

    static func == (lhs: Self, rhs: Self) -> Bool { lhs.id == rhs.id }
}
```

## Previews

- Every screen and view has a `#Preview`, with made-up data (`acme-web`, `ABC-123`), never a real
  project's.
- State in a preview is `@Previewable @State`. A preview has no `return`: build a model in a
  closure (`let model: Model = { … }()`) and pass it with `.environment(model)`.
- Check previews in light and dark.

## Looks

- Colours, type sizes, spacing and corners come from Akyba's design tokens
  (`design/tokens.json`, generated into Swift), never literals. If a token is missing, use the
  closest one and leave a `#warning` to add it; don't invent a colour.
- Colour has a job, as on the Mac: blue working and the primary action, orange needs you, green
  your turn, red errors (always with words). Everything else is neutral.
- `.foregroundStyle`, not `.foregroundColor`.
- Buttons say what happens, in sentence case. No emoji.
- Both of Akyba's themes, in both appearances, as on the Mac.
