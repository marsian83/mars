# Mars.Kit

The part of the shell's QML an extension's bar item and panel may use (glossary: Kit). It is a
QML module of its own, compiled into `mars-ui` as a static plugin (`Q_IMPORT_QML_PLUGIN` in
`src/main.cpp`), so `import Mars.Kit` is the extension's whole view of the shell.

- Each `.qml` here is the Kit's public name for one design part (`Internal.PanelCard {}`). The
  names are the promise. The part itself may change under it, as long as what an extension sets
  keeps working.
- `Kit.theme` and `Kit.tokens` hand out the shell's own `Theme` and `Tokens`. The promise is
  `Theme`'s colour roles and `alpha()`, `shade()`, `mix()`, and of `Tokens` the shared kinds:
  `barSized`, the gaps and paddings, the text alphas (`secondaryAlpha`, `tertiaryAlpha`,
  `quietAlpha`), the motion times (`stateMs`) and the `glyph*` names. A token named for one
  panel or part is that part's, not the Kit's; an extension keeps its own numbers in a file of
  its own (claude's `Look.qml`).
- Picking one of several has four parts here, as in Settings. In a row: `SettingsRow` with
  `pickOptions` (`[[name, key], ...]`), `pickChosen` and `pickMade(key)`, which opens the page's
  one `Menu` (`pickMenu`). A few short choices on show: `PillRow` (`choices` of `{key, name}`,
  `chosen`, and `act: (key, done) => ...` for a pick that sends a call), or `Segmented` for a
  mode (`choices`, `chosen`, `picked(key)`). A mode whose choices each have a glyph:
  `RoundChoices` (`choices` of `{key, name, glyph}` with string keys, `chosen`, `picked(key)`,
  `act` as PillRow's), a row of discs sharing its width, each name under its disc. A list to
  look through on a subpage: `SettingsRow`s with `choice` and `check`. `ChoiceList` and
  `ListOrSegmented` stay out: they are the list beside Settings' preview, not a row's picker.
- `HeldPick` shows what was picked until the extension's topic has it, and lets go when the call
  fails (`ui/qml/design/calls/CONTEXT.md`). `Switch`, `PillRow` and `SliderRow` hold through one
  of their own when given `act` (`SliderRow` also `settle`); a pick row, a `Segmented` and a
  `RoundChoices` are given one (`pickChosen: pick.shown`,
  `onPickMade: key => pick.choose(key, (asked, done) => ...)`). That held choice is the page's
  sign that a call is out; no spinner is added for it.
- `Pages` and `Page` are a part's own subpages, the same two a panel and a Settings page slide
  on: the part's content is the `Page` named `main`, a row with `chevron` calls
  `pages.enter(name)`, and a `Page` with a `title` gets the nav bar, whose Back says the
  `Pages`' `mainName`. A part inside a panel's page that `holdsNested` (a device page) draws no
  bar: the host's shows the subpage's title and a Back naming the host, and Escape, the panel's
  own step back, returns to the part's main page before it leaves.
- `SliderRow` is a row with a level under its title (`position`, `from`, `to`, `step`, `marks`
  for the words at its ends, `settle: (value, done) => ...` for one call on let-go, `act` for
  calls while dragging). `RowNote` is the wrapped line for a row's `below`: a row's `sub` is
  one line and is cut beside a trailing control. `Header` is the line over a group. `Glyph`
  draws a `Kit.tokens.glyph*` name beside words.
- A device's Controls page (`ui/qml/bluetooth/CONTEXT.md`) builds from the `Accessory*` parts
  (`ui/qml/design/parts/accessory/CONTEXT.md`): `AccessoryState` (`device`, `extension`, the
  page's own `Extension {}`, `topicName`, `objectPrefix`, and `noun` only for a word of the
  brand's own; `control(key)`, `chosenName(choice)`, `change(control, value, done)`, `ring(on)`,
  `retry()`, `trouble(control)`, `reports(rows)`), `AccessoryHeader` and `AccessoryAbout`
  (`accessory`), `AccessorySection` (`heading`), `AccessorySwitches` (`accessory`, `rows`),
  `AccessoryLevel` (`accessory`, `control`, `level`, `title`, `ends`, `middle`, `reading`),
  `AccessoryChoices` (`accessory`, `control`, `choice`), `AccessoryDiscs` (the same and `glyphs`,
  `otherwise`; `shown`), `AccessoryCycle` (`accessory`, `control`, `modes`, `picked`, `atLeast`)
  and `AccessoryBattery` (`levels`, `charging`, `objectPrefix`), which the header draws. The page
  passes every word of its own.
- `LevelBar` is a level drawn as a bar (`value` 0 to 1, `color`, `mark`: a thin line at that share, for
  something the level is read against; -1 for none).
- `Swatch` is one round colour to pick (`colour`, `tip`, `chosen`, `busy`, `picked()`).
- `ProgressButton` is a button for a job with progress (`label`, `busy`, `progress` 0 to 1 or -1,
  `cancellable`, `clicked`, `cancelled`). It keeps the room of its widest state with the pill at
  the trailing end, so it belongs at the end of a row.
- `DevicePicture` is a Bluetooth product's picture at the size the Bluetooth panel shows it;
  `picture` is the `product.picture` path of the device row a device page is handed, `intro` its
  `product.intro` ("" when the page shouldn't play it) and `replays` plays it each time it is shown. It loads
  the path it is given, as `Image` does, so it opens nothing QtQuick didn't.
- A bar item may set `roomBefore` (on `Reveal`) for room before it, which the bar drops when it
  is first in its group, and gets `slideRight` when it has the property (true unless it is at
  its place's end). `BarCard` is the card that comes down under the item: it places itself under
  `iconSpan`, and `up` shows it.
- `Extension` (C++) gives a file its extension's names. It takes the id from the folder that
  file lives in: the segment after `/share/mars/extensions/` in its context's base URL, read in `classBegin` so a
  binding on `topic(name)` already has it. So an
  extension can't name itself as another. `call(verb)` sends `ext.ID.verb`, `topic(name)` gives
  `ext.ID.name`, `toggle(part)` and `setShown(part)` act on `ext.ID.part`, and `iconSpan(output)` on `ext.ID`
  (the bar item registers its icon under `ext.ID` and each of its panels' and cards' names). Parts it set shown are
  cleared when it goes. A
  call with no reply function has its failures logged.
- There is no `Core` and no `Shell` here. Extension UI calls only its own verbs. A core command
  it needs goes through its background part, where core checks the manifest's `uses`.
- Guarding is static: `tools/extensioncheck.py` (in `tools/check`, and run on a package's files
  when it is built) fails on any import but `QtQuick` and `Mars.Kit`, on URLs, on paths that
  leave the folder, and on network and open-URL calls. Nothing guards at runtime. Qt's URL
  interceptor and network factory cover the whole engine and are never told which file asked,
  so they can't single out an extension. The check catches a first-party extension's mistakes,
  not a hostile one: a `Topic` takes any name, and the file's context can see the loader's ids.
  The wall for outside extensions is Declarative UI, where none of their code runs in `mars-ui`
  (ADR 0006, `docs/EXTENSIONS-PUBLIC.md`).
- Kit files don't hot reload in the rig: the mirror covers only the `Mars` module, so
  `Mars.Kit` comes from the build.
