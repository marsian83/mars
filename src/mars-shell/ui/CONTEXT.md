# ui

## qmllint

- `tools/check` runs Qt's generated `all_qmllint` target (`cmake --build ~/.cache/mars/ui-build
  --target all_qmllint`) and fails on any warning. No category is disabled.
- The QML module is `Mars` (`qt_add_qml_module` in CMakeLists.txt). Its qmldir and qmltypes are
  generated into the build directory, and the target's file list gives qmllint every import path
  and the C++ types (`Theme`, `Tokens`, `Feels`, `Spring`, `Topic`, `Core`, `Shell`, ...) and
  sibling components.
- `qmllint` run by hand on the sources (`qmllint ui/qml/...`, with or without `-I`) cannot see the
  module from the files: it prints about 2,000 `[import]`, `[unqualified]` and `[unresolved-type]`
  warnings that are not findings. Run the target instead. `/usr/bin/qmllint` is not Qt's (its
  version is 1.0); Qt's is `/usr/lib/qt6/bin/qmllint`.
- A QML property that redeclares a C++ property of the base type (`output`, `shown`, `inset`) is a
  `[property-override]` finding, not a style point: the QML one shadows the C++ one, so the
  C++ setter never runs for bindings written against the derived type.
- An id that is also a property name on the same object shadows it (`[id-shadows-member]`).
  Spring ids in `design/parts/voice/VoicePill.qml` and the properties that take their values are named
  apart for that reason (`workingAmount`, `armedAmount`, `auraAmount`, `checkAmount`).

## Installed layout

`cmake --install` (`src/mars-shell/Makefile`'s `install`, with `PREFIX` and `DESTDIR`) puts
`mars-ui` in `PREFIX/bin` and the Calculator plugin (component `calculator`, alone for
`install-calculator`) in `PREFIX/lib/mars/qml/Mars/Calculator`. `mars-ui` adds
`<its folder>/../lib/mars/qml` as an import path (`src/shell/enginesetup.cpp`) rather than
reading `MARS_PREFIX`: the plugin it loads is always the one built with it, and a build folder's
`mars-ui` finds its own `Mars/Calculator` beside it. The build id sent in `hello` is
`MARS_BUILD` from the environment at configure time (a package sets it), else the checkout's
short hash.

## Every call passes every argument

Qt 6.12.1 (QTBUG-152699) does not run an AOT-compiled typed function at all when a call leaves
out an argument: no error, the call just returns undefined. 6.12.0 ran it with the argument
undefined. So no QML function has optional parameters: a caller with nothing to pass passes
`null` (no callback, or "work it out", as `Pages.go`'s direction), and the function tests
`=== null`. `tools/check` runs qmllint's compiler pass and fails on "Function expects N
arguments, but M were provided"; it can't see calls through `var` or `Loader.item`, so those
need the same care by hand.

The same pass fails on "Component is missing required property". qmllint only warns about it,
but at run time it takes down the whole page that holds the component, and a part drawn in two
places (the real dock and Theme's preview of it) is easy to wire in one alone.

## Where QML stays loosely typed

- `PanelSlot.object` and a `Pages` entry's `page` are the panel or page a `Component` made, so
  `var` (a panel is a `LayerSurface`, an `AppSurface` or a `Popover`, and only some have
  `keepWindow` or `gone`).
- `SlideStack.current` and `other` are `var`: the stack shows any component, and the calendar
  gives its month grid a `marks` property that the stack knows nothing about.
- `SettingsRow` reads its group's corner radius through `groupHost` (`parent.parent`, a `var`):
  the row sits in a `Group`'s column, or in anything else with a `radius`.
- Window geometry (`Window.window.screen`) is read through a cast to `Window`: the attached
  property is a `QQuickWindow`, which has no `screen` for qmllint.

## Taps and modifier keys

A `TapHandler`'s `tapped` signal passes a `QEventPoint`, which has no `modifiers`. A tap's
Ctrl and Shift come from the handler's own `point.modifiers` (`EmojiCell`, `ToneStrip`).

## Topics in bindings

`Topic.rows` signals only when the topic's name changes, and `RowModel.all()`/`get()` are plain
calls, so a binding that reads them is evaluated once and never again. A binding reads
`Topic.list` (or `rows.count`); `all()`/`get()` belong in functions run on an event.

## Mars Icons

`fonts/MarsIcons.ttf` holds our own one-colour icons (the Mars mark first), built by
`fonts/marsicons.py` from the SVGs in `mars/.local/share/mars/brand`. A font instead of `Image`
items keeps them on the one `Glyph` path: they take the text colour, tone and size like every
Nerd Font glyph, cost no image decode, and need no recolour pass. The `.ttf` is committed so
deploys need no fontTools; rerun the script and commit both when an icon changes.

- Codepoints start at U+100000 (Supplementary Private Use Area-B). The Nerd Font fills U+E000 to
  U+F8FF and U+F0000 up to about U+F1AF0, so `Tokens.glyphFamily` can pick the font from the
  character alone.
- A layer with `opacity` in the SVG becomes a COLRv1 layer painted in the text colour at that
  alpha (palette index 0xFFFF), so two-tone marks still follow the theme. Qt 6.12 draws these
  with native and Qt rendering alike.
- `font.families: [marsIcons, nerdFont]` would have been the obvious fallback, but QML refuses
  to load a component that sets it (Qt 6.12.1), so the family is chosen per label.
- Source SVGs must use a 0 0 256 256 viewBox and fill every path with `currentColor`.

## Browser build

The same sources also build for WebAssembly, for the website's demo: `if(EMSCRIPTEN)` in
`CMakeLists.txt`, `www/tools/web-mars/build.sh` to run it. Browser-only code lives in
`src/browser/`; see `src/browser/CONTEXT.md` for what it replaces and how the core link works.
A shell change must keep that build compiling.
