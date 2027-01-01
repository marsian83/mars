# UI code rules (C++ host and QML)

How the UI's code is written. How it looks and moves is in `DESIGN-RULES.md`. The no-comments
rule and context files are in `../AGENTS.md`. `tools/check` runs clang-format, qmllint and the
comment check.

## Split of work

- The UI holds no system logic. It shows core topics and sends core commands. If a panel needs
  to compute something about the system (sorting devices, deciding what a notification means),
  that belongs in the core, so it is tested once and shared with scripts.
- C++ does what QML can't do well: the socket client, window and layer-surface plumbing, frame
  pacing, springs, painted items, anything that runs per frame. QML describes layout, state
  and bindings.
- QML never talks to the socket directly. It goes through the `Core` object's topics and calls.

## C++

- C++20, Qt 6. `clang-format` with the repo's `.clang-format`.
- Ownership is visible: a `QObject` gets a parent or lives in a `std::unique_ptr`. No bare
  `new` without one of those, no `delete`.
- No `using namespace`. No macros of our own; Qt's (`Q_OBJECT`, `Q_PROPERTY`, `QML_ELEMENT`)
  are fine.
- Every `Q_PROPERTY` that can change has a `NOTIFY` signal, and the signal fires only when the
  value actually changed.
- Connect with function pointers (`&Client::topicChanged`), never `SIGNAL()`/`SLOT()` strings.
  A lambda connection takes a context object so it dies with it.
- `const` everything that doesn't change; pass `QString`/`QVariant` and other large types by
  `const&`.
- Nothing blocks the GUI thread: no synchronous socket reads, no file reads on a key press,
  no waiting on a process.
- Per-frame code allocates nothing and takes no locks shared with the GUI thread.
- Names: classes `PascalCase`, functions and variables `camelCase`, members `m_name`,
  constants `kName` with a unit in the type (`std::chrono::milliseconds`).
- One class per file pair, named after it (`framepacer.h` / `framepacer.cpp` for
  `FramePacer`).
- Environment switches used for measurement (`MARS_UI_*`) are read in one place and named
  after what they change.

## QML

- `pragma ComponentBehavior: Bound` in every file; `required property` for every input a
  component can't work without; typed properties (`int`, `real`, `string`, a component
  type), never `var` when a type exists.
- `qmllint` clean, including unqualified access: refer to outer items by `id` passed in or by
  `required property`, never `parent.parent` and never an `id` from another file.
- A file is one component. Over about 300 lines, it is several components.
- Bindings over imperative assignments. Assign imperatively only in response to an event
  (a key press, a gesture end), and never break a binding someone else relies on.
- JavaScript in QML stays small: a function longer than about 15 lines, or one that is pure
  logic, moves to C++ or to the core.
- Qt's JavaScript engine has no `flatMap`, `flat`, `at`, `replaceAll` or `Object.fromEntries`,
  qmllint doesn't say so, and the error in a reply's callback reaches no log: the function just
  stops there. Join lists with `[].concat(...lists.map(...))`, over real arrays (`Array.from` for a
  list from core).
- No numbers, colours, fonts, durations or springs in panel files. They come from `Tokens`,
  `Theme` and `feels.json`, through the design components.
- Panels are built only from `qml/design` components. A panel file that sets a radius, a
  shadow, an easing curve or a colour is hand-rolling: move it to `qml/design`.
- A click lands on one thing. Anything clickable takes the press for itself: a `TapHandler`
  gets an exclusive `gesturePolicy` (`ReleaseWithinBounds`), since Qt's default
  `DragThreshold` grabs only passively and the same click also reaches what is underneath.
  A surface laid over others (a menu card, a stage) has a `MouseArea` under its content that
  accepts every button and hover. A stage on a `Movable` card leaves its presses to the card
  (`takesPresses: false`): the mover under it is that area. Whatever closes an overlay on a press closes it after the
  press (`Qt.callLater`): an item hidden mid-press drops its grab and the press goes on.
  That area stops hover but not a `DragHandler` underneath, which still steals the grab: what drags
  out of a row or bubble is lifted by `FileLift`, never by a bare `DragHandler`.
- A `ShaderEffectSource` is a child of an item, named by the effect's `source`, never written as
  the property's own value: a parentless one leaves its source item holding the window, and the
  process crashes when the window closes.
- Loaders and `PanelSlot` decide what stays in memory; a panel doesn't keep its own caches of
  delegates or models.
- A path becomes an address only through `Shell.fileUrl` (`Tokens.fileUrl` when there may be no
  path): `"file://" + path` breaks on a name with `#`, `?` or `%`. `tools/fileurls.py` refuses it.
- Names: components `PascalCase.qml`, ids and properties `camelCase`, signals in the past
  tense (`dismissed`, `picked`), handlers `onDismissed`.

## Tests and measurements

- Visual checks: screenshots on a headless output, with private data replaced by the core's
  demo data.
- Motion: `tests/springcheck.py` and `tests/themecheck.py` must stay exact.
- Memory and latency checks (`panelmem.py`, `firstopen.py`, `typinglat.py`) are rerun when a
  change touches the host, `PanelSlot` or a panel's model, and their numbers are compared with
  the last ones (`qml/design/CONTEXT.md`, "Memory (PanelSlot)"; `ui/src/shell/CONTEXT.md`, "Frame pacing").
- Every number reported has a run count. One run is a hint, not a result.
