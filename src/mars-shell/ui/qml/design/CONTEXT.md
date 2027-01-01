# qml/design: what the code can't show

Numbers here were measured from the original GTK shell unless the note says otherwise.
Other notes: MOTION.md (PanelSlot memory, elastic, gestures, wheels, Pager, Zoomable, Expand, Parallax), PARTS.md
(Now Playing, conversation, pick lists, lens, overview, call stage, lock screen, Settings parts,
Store, Keypad keys, Activity's gauges, split bars and sortable columns), surfaces/CONTEXT.md (Glass, Popover, Sheet, Lightbox, Detach, AppWindow, Menu,
cards fitting their content), scroll/CONTEXT.md (Marquee).

## Folders

One QML module (`Mars`): a type is found by its name from any folder, so where a file sits
never changes how it is used. New parts go in the folder whose first line fits them.
- `base/`: the singletons (`Tokens`, `Format`, `Tip`, `ListKeys`, `EmojiAsk`), text, tints,
  focus, hairlines and gaps. `Format` is the one place for shared words (`count`, `failure`
  of a call, file `jobVerb`, `nameIn`, sizes, times); shown counts use `count` or `number` (10,000).
- `glyphs/`: glyphs, icons, keycaps and marks.
- `controls/`: buttons, switches, sliders, checks, choice tiles, pill rows, tabs.
- `fields/`: anything typed into.
- `surfaces/`: glass, shadows, popovers, panel cards, sheets, dialogs, windows, menus.
- `pages/`: a page's frame: pages, headers, footers, groups of settings, empty states.
- `rows/`: one line of a list or a form, and sortable columns.
- `scroll/`: scrolling, elastic edges, wheels, paging, zoom, what is near view.
- `drag/`: swipes (`WorkspaceSwipe`: an output's three-finger workspace swipe), reordering, drops (`DropZone`; `bare` keeps only its drop and light), moving and detaching cards.
- `motion/`: things arriving, leaving, growing and moving.
- `status/`: spinners, progress, gauges, badges, counts, state dots, curves.
- `pictures/`: avatars, rounded and recoloured pictures, wallpapers, QR codes.
- `calls/`: no pixels; what a control or page asked core, what is out and what came back
  (`HeldPick`, `NewestCall`, `InFlight`, `CoreReplies`): `calls/CONTEXT.md`.
- `parts/accessory/`: the Controls page's brand-free parts, which every Bluetooth accessory extension builds
  from (`parts/accessory/CONTEXT.md`).
- `parts/<surface>/`: the parts only one big surface draws (media, chat, call, voice, lock,
  lens, overview, devices, settings, demo, store, welcome); PARTS.md has their notes, `parts/fingerprint/`
  (Settings, lock, administrator prompt) its own CONTEXT.md. `parts/dictation/` is shared by
  the Dictation window and the Welcome's row, `parts/notify/` by the Notifications panel
  and Settings > Notifications, `parts/secureboot/` by Settings > Secure Boot and
  the Welcome's row (PARTS.md). A part a second surface
  starts using moves up to the shared folder it fits.

## Tokens

- Text size (core's `fonts.size`, see the fonts module's CONTEXT) is applied once, here:
  `textScale` is `size.shown` (it follows a Settings drag), and every text token (caption to
  figure, `bodyClass`, `glyph`, `heroText`, `emojiLarge`, `glyphVacant`, `padKey*Text`) and every
  box holding one line of text or an icon beside text (`fieldHeight`, `chipHeight`, `buttonHeight`,
  `headerBox`, `iconSize`, `navBarHeight`, `osdWidth`/`osdHeight`, `menuRowHeight`, `suggestionRow`, …) is
  `textSized(base)`. Txt, Glyph, Field and the rest size from those tokens, so nothing else
  multiplies; the per-window `TextZoom` is on top. A text size or line box is a token or
  `Tokens.textSized(n)`, never a bare number (the `parts/demo/Desk*` pictures excepted).
  Everything in the bar (`barHeight`, `barModuleHeight`, `barIslandHeight`, `barText`, `barLogoSize`,
  `barCupSize`, `barRingSize`) is `barSized`, from the saved `size.factor`: its
  exclusive zone changes once, on release, and its text never outgrows it mid-drag. Bar pieces
  use `barText`, never `secondary`. `barHeight` is the bar's band; `barReach` is the room the bar
  takes at the top of a screen (the band plus `barTop`, the windows' outer gap while the `bar`
  topic's shape is floating), which everything placed below the bar starts from.
  Pictures (app icons, avatars, album art) and controls' own geometry keep their size; a button
  or field grows from its content (`Math.max(token, implicitHeight)`), so no label clips.
- `bodyClass` 14.3 is 1.1 x body. Txt role `body` uses it, with fg at 0.75.
- `fontEmoji` is fontconfig's generic `emoji` family, so the system decides the face. Qt draws
  an emoji face one em tall at the pixel size; `emojiScale` 1.25 is how much larger than its
  nominal size an emoji is drawn. Every emoji size goes through it.
- `weight` is regular, in the shell's Geist.
- `placeholderAlpha` 0.25: an entry's placeholder is dimmer than TERTIARY_ALPHA. A
  multiline field's placeholder is a plain label at TERTIARY_ALPHA.
- `selection` (#205291): the selected-text colour, a token so it can become a Theme role.
- `ReadText`: selectable text (a message's words). It takes focus only once something is
  selected, so a click leaves typing where it was. Rich text is TextEdit's RichText (no
  StyledText there), links coloured by a `<style>`: RichText paints them in the app palette's.
  Its list takes `acceptedButtons: Qt.NoButton`: a mouse drag between rows doesn't scroll it.
  It styles `img { vertical-align: middle }`: core's inline custom emoji carry only a size, and
  QTextDocument sits an image on the baseline, which raised the line.
- `fieldHeight` 32 is a min-height 30 plus the 1 px border on each side. `heroIconGap` 12 is
  the hero image's own 6 px margin plus 6.
- `caretBlinkMs` 1200, `caretBlinkTimeoutMs` 10000: on 2/3 of a blink, off 1/3, on after the timeout.
- The switch knob slides on SNAP, stretches `switchSquish` px under the finger; `switchColorMs` 200 is the track.
- `glassAlpha`, the glass ground of panels, the bar and its islands, is core's
  `windows.panel_glass.ground`; `windowGlassAlpha`, the shell's own app windows', is
  `windows.glass.ground`. Core derives both (and their floor) from the opacity, so no formula
  lives here. The lit rim (`glassRimLit`) is drawn by the shell only while the mars-glass plugin
  is not loaded: with it, the plugin draws the rim on the blurred backdrop and the shell keeps
  the plain hairline values, so the effect is never drawn twice.
- `releaseMs` and `warmAfterMs` come from "Memory (PanelSlot)". `beatMs` 600 is the recording dot.

## Corners

Every rounded box is a `RoundedBox` (superellipse); `Rectangle` is only a square fill. The knobs
`Tokens.window`, `card`, `control`, `small` come from core's `corners` topic for the level picked
in Settings (Sharp, Default, Rounder; INTERFACE 3.1v).
- Containers declare `Concentric.radius` on the drawn card: Glass's `cardFace`, `GlassFace`, the
  Menu card (`Tokens.menuCorner`), a bar island piece (`BarLayout`), `RoundedLayer` and an
  AppWindow's content item (`window`, through a `Binding`). `Group`, `InsetCard`, `RoundedLayer`
  nest too (`Concentric.radius: Concentric.largest`). `Group` and `InsetCard` are blocks: their
  floor is `Tokens.block` (`card` x `blockShare`, never under `control`), so a block that sits
  away from its container's corners still reads as a card; `RoundedLayer` keeps `control`.
- Nested items take `Concentric.minimum` and read `Concentric.largest`: floor `control` for cards
  in a window, tiles, row and cell tints, cornered buttons, pad keys, fields; floor `small` for
  pictures (`RoundImage`, `RecolouredPicture`, media shots, cover art) and menu rows. A corner
  that is a share of its size (an app icon) or a device outline keeps its own.
- By height: `Tokens.controlCorner(h)` / `smallCorner(h)` scale the knob from a 30 / 24 px
  control to h, to half a pixel. A segmented thumb is the track corner less the inset, never under
  `smallCorner`. Split bar ends keep `small`.
- Round by nature: switches, sliders, the workspace marker, icon buttons (`Tokens.pill`). Chips,
  pill buttons, tooltips, counts, status pills and badges take `Tokens.pillCorner(h)` (a capsule;
  small in Sharp: Sharp means sharp). Panel
  notification rows and small popovers take `card`.
- Rounder's pill limit (`PillLimit`, C++): a corner stays under `pillLimit` x its shorter side,
  never under what Default gives it. `Concentric` holds every nested corner, carrying a Default
  chain (containers set `Concentric.defaultRadius`, e.g. `Tokens.defaultCard`; minimums are
  divided by `controlShare`); Glass and other drawn corners use `Tokens.heldCorner`. Per-height
  corners stay under it by their ratio; capsules and hand-set radii are never held.
- A SettingsRow's fill rounds only its group's outer corners, so the rows between stay square.

## Reduce motion

`Tokens.reducedMotion` is the one switch, read only by design components; it is `Motion.reduced`,
set from core (src/motion/CONTEXT.md, "Reduce motion": what a spring does then, and `essential`).
Presence, Menu, Pages, SlideStack, Reveal and Grow then only fade, a cover fades in place
(`CoverPose`), loops that decorate stop, Marquee stops and elides, the rest start at full size or
jump. `tools/motionrules.py` (in tools/check) finds what goes around it.

## Motion decisions

- Pages and SlideStack retarget: a second go/show while sliding starts the outgoing page (and an
  incoming one on screen) from where it is, never snapping back; the ease restarts.
- Pages move `pageShift` (60 px) and fade instead of a full width. The leaving page keeps its
  own height while it fades, so a taller one is cut by the card, not by Pages.
- Arrive starts at 0.4 of its size, not 0.01 (DESIGN-RULES 2: never from nothing).
- Presence draws its content as one cached texture while it moves: re-rasterising text at every
  scale costs frames and memory. The texture spans `shadowRoom` around the card, because a layer
  only holds its item's rect: a Glass shadow outside it was cut off while moving. It snaps into
  place once within half a pixel and slow, as the springs' tail would keep it up ~300 ms longer.
  The compositor's blur stays on while entering and leaving until half faded (BlurArea reads
  `blurGate`).

## Status tones

One vocabulary for status colour: `"on"` (accent), `"attention"` (orange), `"danger"` (red), else
quiet. `Tokens.tone(name, quiet)` is the only mapping; StateDot `tone`, SettingsRow `subTone`
(`subError` is `"danger"`), RowNote `tone` (a wrapped line under a row's title, its `below`), Badge
`tone`, and `Txt` role `"danger"` all use it. A SettingsRow
`destructive` row has a red title.

## Menus and dialogs in a window

Only an inner item moves to the window's content, never the Menu itself: a Row or Column marks a
hidden child `culled` (not drawn, no pointer events) and clears that only while it is still its
child, so a Menu that left one while hidden took the keyboard and never showed. `WindowDialog`
still moves itself: don't declare one inside a positioner (ScrollBox's and PanelCard's children are).
`scrimDismisses: false` keeps it open on a scrim press (a question holding a job). A SettingsRow
naming a file sets `titleElide: Text.ElideMiddle` so the extension stays. A clickable row whose click opens a Menu
opens it at `clickedX` (the click's x in the row) under the row, holding the row (`held`); from
the keys, under the row's middle. A Menu leaves with the page it was opened from or is declared in, with its
panel and with its window, so nothing opened later has it over it. The keyboard goes back to what opened a menu
or dialog, or, that hidden by then, to the nearest scope still showing: with nothing focused, Escape is dead (`ListKeys.giveBack`).

## Controls

- `Tint` is a `RoundedBox` filled with the foreground: `level` (hover, resting fill) follows on
  `stateMs`, `firm` (pressed, chosen, active, keyboard cursor) is drawn at once; the higher wins.
  A theme change snaps every Tint: only `level` eases. Text colour fades stay `Behavior`s.
  `ChoiceTint` is the one chosen/hover/cursor look of a row, tile or cell (neutral, never
  accent); `ListRow.held` its cursor. `taking` lays `DropTint` (accent, edged) over it: the row a drag would drop into; `ringed` outlines a cursor that moved without choosing. `ListRow.clickModifiers` holds the keys held at its last click.
- Button: primary is accent with bg ink at 600, hover shade 1.08, 14 px in; plain is bare until
  hovered, 4/8 px in; `tone: "danger"` turns the label red (Status tones); icon is 24 px square with SMALL corners. Disabled controls fade as one picture.
- GlyphButton `bare`: no fill in any state (an icon beside a row's value); the glyph rests at
  `glyphAlpha` and goes full on hover and press.
- Button, GlyphButton, CheckLine, Tiles, Switch, Slider, Segmented, DropZone and a Page's back button take Tab focus, show `FocusRing` (fg at `focusRingAlpha`,
  2 px; accent stays for "on"), press on `ListKeys.activates` (a Slider has arrows only; CheckLine: Space; Switch and Segmented: Space, and Enter only on a Settings page, so a sheet's or the installer's main button keeps Enter: `RowAround.takesEnter`), set `Accessible` role,
  name (Button: text, else `tip`; Switch, Slider, Segmented: their row's title) and press; `activeFocusOnTab: false` where a panel's keys own Tab or Space (media, lens, composer).
- RowGroup: one Tab stop over the ListRows inside it, found by walking its children on a key
  (nothing kept). Entering focuses the selected row, else the first; Up/Down/Home/End move,
  Enter/Space click, Menu/Shift+F10 emit the row's `menuAsked(x, y)` at its lower left, Shift+Tab leaves; `moved(row)` lets the owner scroll. Coming back lands on the row left, or with
  `returnsToSelected` on the selected one. A focused ListRow
  draws as its cursor; outside a group it takes no Tab. Panels set a row's `Accessible.name`.
- Tile: fg at HOVER, twice on hover, solid fg when chosen with bg ink.
- `Shake` is the wrong-password wobble (`play()`, `offset`): the Polkit card and the lock field
  both translate by its `offset`, kicked at `Tokens.shakeKick`.
- Field: a search field keeps the clear icon's room while hidden; its text sits 1 px lower
  (`translateY(0.5px)`); the hero's images keep 6 px to their right.
- Slider: laid out 6 px above, 2 at the sides, trough 9 px down. A press on the trough warps
  the knob there. Arrows, Page Up/Down, Home and End move it once it has Tab focus. A RowSlider's trough fills its
  width, so it starts on the line of the row's title; only the knob's travel is inset
  (`knobInset`), so the knob never passes the trough's ends.
- SliderRow owns how a drag reaches core; a page only names the command. Values it hands out
  are snapped to `step` from `from` (`snappedValue` is the shown position snapped), and the knob
  holds the asked value through a HeldPick on the snapped `position`. `mode` names the way,
  from the callbacks set (`act` wins): `"live"`, `act: (value, done) => ...` runs while
  dragging through `NewestCall`; `"settle"`, `settle: (value, done) => ...` runs once when the
  drag is let go (a wheel move: once it rests), only for a changed value, for commands too
  costly per move. `SliderRest` times it, and `preview: value => ...` (only with `settle`) fires
  once the drag rests for `sliderRestMs`, and again on an unchanged let-go after a preview, so
  what the preview shows always ends where the knob was let go. `"still"` only emits `slid`.
- ColourPicker: a `Swatch` that opens `ColourMixer` (saturation-value plane, hue strip, hex
  field) in the window's `Menu` (`overChoices`), so it opens and closes as every menu does.
  `picked(colour)` fires only when a pick settles (a drag let go, a full hex entered), never per
  drag frame: callers send a command on it. The swatch shows the colour being mixed while open.
  A Swatch with `outline` draws a two-colour dot (fill, edge) and rings in the accent.
- ListKeys (singleton): `step(event)` is +1 for Down, Tab, Ctrl+J, Ctrl+N and -1 for Up, Backtab,
  Ctrl+K, Ctrl+P, else 0 (Launcher, Clipboard). `activates` is Space/Enter, `asksMenu` the Menu
  key or Shift+F10; `leaveBack(scope)` sends Shift+Tab to before a scope that is one Tab stop.
- Switch: `toggled` fires only when a user's flip goes ahead (after a yes, when it `asks`). It
  is controlled: it never writes `checked`, so the caller's binding stays the truth; a flip holds
  through a HeldPick on `checked`. A command-backed switch sets `act: (on, done) => ...` and hands
  `done` to its Core call; an `act` that bails without calling Core must call `done(false, null)`.
  `asks: (on, answered) => ...` (always with an `act`) puts a question between the flip and
  `act`: `answered(confirmed)` runs `act` or springs back. It hands `answered` to
  `ConfirmDialog.askWithAnswer` or `Menu.confirmWithAnswer`; a null `asks` acts at once.
  A switch with no state elsewhere keeps its own: `onToggled: on => checked = on`.
- PillRow is controlled the same way: a pick holds through a HeldPick on `chosen`. A
  command-backed row sets `act: (key, done) => ...` and hands `done` to its Core call. `picked`
  still fires on every pick. A `chosen` not among `choices` lights the first pill, unless
  `unchosenShowsNone`: then a null `chosen` lights none (a preset or warmth the values match no
  longer). Disabled (its own `enabled` or a row's) it fades as one picture, as
  Slider and Switch do.
- Segmented draws a choice with `drawn: true` as its `face`, a component given `choice`, with the
  choice's name as the tip (a controller's player lights).
- Segmented takes `act` the same way (a HeldPick on `chosen`; without `act` it follows `chosen`
  alone). A `chosen` not among `choices` shows no thumb. Its `PillEdges` go on `LEAP` and `GATHER`,
  which bounce: the drawn thumb stops at the track's ends, so there it presses in instead of leaving. Disabled, it fades to `disabledAlpha`.
- RoundChoices is a mode picked from discs with a glyph each (`RoundChoice`: accent with bg ink
  when chosen, else a quiet fill), `act` and `chosen` as Segmented's. The discs share the row's
  width and a name wraps to two lines under its disc. Keys are strings: the discs follow them
  through a `KeyOrder`, so a new `choices` array remakes none. No glyph draws a bare disc.
- SettingsPage: the skeleton of a Settings page. SettingsApp sets its `title` and `glyph` from the section list and the page draws the one `PageTitle` above `head` (`titled: false` for Theme, whose preview carries it). It owns `contentWidth`/`inset`, `error` with the
  one red banner (under `head`, above the list), `run(verb, args, then)`, `runFor(thing, verb,
  args, then)` for rows that share a verb, and `launch(...)` (the same through `Launch.call`):
  `then(ok, reply)` on every reply, `Format.failure(reply)` in the banner only from the latest
  call on that thing (the verb, for `run`). The banner stays until the next call on its thing or
  another failure (`showFailure(thing, text)`). Rows sit in a column `contentWidth` wide at
  `inset` and fill it (`SettingsGroup`, `Header` by themselves; a text line is a `PageNote`);
  `head` (preview, title, search) is that wide; `titleTrail` sits at the end of the title's
  line, right-aligned with the column, at its own size (Activity's filter field); `aside` takes
  menus and dialogs. Below the rows: `settingsPaneBottom`, plus `saveBarRoom` while
  `saveBarShown` (SettingsApp binds it). Also the top margin and the scroll box (`scroller`,
  `reach`, `endReached`, `listShown`).
- MultilineField: no scrollbar. It draws its own caret blink; the input's own is hidden.
- KeyRecorder records one key combo and only reports `pressed(modifiers, keycode)` (xkb keycode; 0 with
  `modifiersOnly`) and `cancelled()`: core names and judges the key, so the owner holds `recording` and ends it after
  core's answer. It cancels only on a loss (bare Escape, focus, window activation, hidden), never on a `recording`
  change; stopping hands focus back. While recording it holds a `KeyGrab` and accepts every ShortcutOverride.
  QtWayland reports modifiers as they were before the event, so modifier keys' own bits are set by hand; lock and
  level keys never end a combo.
- SettingsRow: its hover fill rounds at a Group's ends; an inline-edited title keeps at most half the row, or with `editReplacesTitle` gives its place to the field (a rename). Disabled, only its
  words and value fade (controls fade themselves). Settings pages put rows in a `SettingsGroup`
  (at least `roomyRow` tall, `roomyRowRoom` around the words; details inherit it). Panels stay dense.
  A title or sub line cut off by its room shows whole in the row's Tip, unless the row gives its own `tip`.
  `fitsTrail` grows the row to its trailing control plus `roomyRowRoom` above and below (a row
  of pictures); otherwise a trail is centred in the row as it is.
- SwitchRow: every keyed switch row; its Switch shows `values[key]`, sends `act({[key]: on},
  done)`, the change a `*.set` command takes as it is. `enabled` false is the one "can't switch
  now": the row's words fade and its Switch holds.
- PickColumnsRow under a PickColumns heading is the same with a list to pick from in each column
  (`ColumnPick`, a HeldPick each; `optionsFor(chosen)`, `act(key, picked, done)`).
- SwitchColumnsRow under a SwitchColumns heading: a row with one switch per column (`columns:
  [{key, title, inUse}]`), sending `act(key, on, done)`. The heading leaves room for the row's
  chevron, so its words stand over the switches only when the rows have a `detail`.
- InlineEdit puts its one inline `Field` in `slot` (a SettingsRow's `editSlot`, or any Item;
  changing `slot` mid-edit moves it; a `row` destroyed mid-edit ends it) only while `editing`. `textAlign` 0/0.5/1: left/centre/right;
  `textSize` matches the words it replaces (Field's own `textSize`, default body).
  `FieldRow` is a form's labelled value in a Group, saved by the page's own button: a
  SettingsRow held in its editing look with the inline Field always there, so a form's field
  looks the same as a value being edited in place. `SavedFieldRow` is the one that saves itself
  (Enter, or leaving it; Escape puts `saved` back): for a setting that is always a text.
  A press outside its row ends either edit (`ClickAway`, which never takes the press). Its `editAligned` gives the label half the
  row, so a form's fields share one left edge (an in-place edit starts after its own title).
  `InlineEdit.staysOpen` starts again empty after Enter commits (an adder taking several),
  whether `commit` answered at once or later through `resolve`; a refused entry stays open in
  the field's error state and the page shows `failed`'s reason until the next keystroke
  (`edited`), when the field's error clears too.
- `PasswordRow` is every kept password's row: dots (`maskedLength` at most), an eye that only
  flips `shown`, an optional copy, `editTrail` while edited in place. Its copy is
  `CopyButton { text; sensitive: true }`: `clipboard.copy {text, sensitive}` keeps it out of
  clipboard history; any other secret's copy sets `sensitive` the same way. No row tooltip: one
  covered its buttons and read the password aloud. `QrToggleRow` is its Show/Hide QR Code line.
- ConfirmDialog is the in-window question before an action that disrupts something outside the
  window (Settings closing Steam). It moves itself to the window's content item on `ask()` so it
  dims the whole window; a quick yes/no about something in a panel stays a Menu under the control.
  `askBeforeDestroying` is the same question for what can't be undone (deleting forever,
  emptying the Trash): Cancel takes focus, so Enter keeps things, and the action is red.
  A question asked while another is open waits until that one closes (answered, dismissed or
  withdrawn), never replacing it, and keeps the text it was asked with (a count may be stale);
  the dialog is modal, so only window shortcuts can queue one. Every question answers through
  one channel, `askWithAnswer(heading, words, action, answered)`: `answered(false)` on Cancel,
  Escape, a scrim press or a withdraw; `ask` and `askBeforeDestroying` run `then` only on yes.
  `askWithAlternative` adds a second way to say yes (Update History's At Next Restart) between
  Cancel and the action; it runs `otherwise` instead of `then`, and the card widens to a window
  dialog's width for the third button. The alternative is the gentler yes, so it is primary and
  takes focus (Enter takes it), and the action is plain: Enter never runs Undo and Restart.
  `InlineConfirm` is the third case: a yes/no taking over a footer or bar in place (the picker's
  permanent delete and save-over). It owns the question, as ConfirmDialog does: `ask(words,
  action, then, back)`, `answer(confirmed)`, `withdraw()`, `forget()`, `asking`; `back` puts the
  keyboard back after an answer, and after a withdraw only if the confirm held it; `forget`
  drops the question and moves nothing. `askBeforeDestroying(heading, words, action, then)`
  matches ConfirmDialog's (one line, back to `focusHome`). Its questions are destructive: Keep is primary and takes
  the keyboard on `ask` (Enter keeps), the action is red, the question wraps (the owner sizes to
  `implicitHeight`). `Toast` is the in-window pill of passing words: an `Appear` rising from its
  bottom edge as SaveBar does, gone after `noticeMs`; `UndoToast` is a `Toast` with Undo, after
  an undoable action.
- `OptionalRow` is a settings row someone may decline: one action and a × ("Not for me") at its
  end. The × asks the owner to hide it (`hideAsked`); the same row then says "X hidden" with Undo
  for `noticeMs`, folds away on its `Grow` and, folded, is invisible, so the row after it is a
  group's first. The owner's `hidden` says whether it is hidden. Its `SettingsRow` takes its
  place in the group from the `Grow` (`SettingsRow.groupItem`: corners, hairline, first, last).
  `done` puts the accent check in the lead and drops the action and the ×. `subLead` goes
  before its sub line, as SettingsRow's does (the GitHub row's one-time code); `below` goes
  under the words, as SettingsRow's does, while the row is neither done nor hidden, and so does
  `busy` (SettingsRow's spinner before the action).
- `WrappedName`: a file name over `lines` lines, cut in the middle (the extension stays).
  `Format.stemLength` (`.tar.gz` is one extension) backs `Field.selectStem`.
- Tip: 500 ms, or 60 ms while browsing within 500 ms of the last tip. The anchor is the widget
  grown by 4 px (MAX(4, cursor size 24 - 32)); over 56 px tall it is the cursor's square at the
  pointer less 4 instead; the tip hangs centred under it, pushed sideways to stay within 32 px
  of the pointer, flipped above or slid sideways when it doesn't fit. A tip shown without a
  pointer position takes the widget's middle. Its words wrap at 50 average characters and stop
  at 8 lines with an ellipsis (8 fits the longest list a bar item shows). A
  shortcut goes in `keys` (`TipHover.keys`, GlyphButton's `tipKeys`),
  drawn after the words in the tertiary tone; it is not written into the tip in brackets.
- Tip is an xdg_popup of the owner's window (`TipWindow`, Qt's `_q_waylandPopup*` window
  properties), so the compositor places it: a client can't know where its layer surface or app
  window sits on screen.
- BarModule and the calendar's months step through `WheelSteps`: whole notches of 120 step, and a
  touchpad's travel adds up to notches (QtWayland gives it 12 angle units per pixel, so a step
  per 10 px). Wheel up is -1. A changed glyph pops from 0.72, the first one doesn't. WheelSteps sits under a cursor-setting MouseArea, never
  inside it: Qt 6.12 shows the arrow of a MouseArea nested in the hovered one (even disabled),
  so the bar never showed the hand.
- A MouseArea's own `enabled` only stops its mouse handling; Qt 6.12 still shows its
  `cursorShape`, so every Settings row showed the hand. A MouseArea that sets its own `enabled`
  writes `cursorShape: enabled ? Qt.PointingHandCursor : undefined` (`undefined` unsets it, so
  what lies under it shows through). A MouseArea under a disabled parent, and any HoverHandler
  that is off or under an off parent, already shows the arrow.

## Players, grips, list views, window pages

- Pictures (`FilePicture`, `ZoomablePicture`): `pictures/CONTEXT.md`. Asked from core near view
  (`CoreReplies`, `scroll/`'s `AskWhenNear` and `NearView`): `calls/CONTEXT.md`.
- `PlayControls`: play/pause, a `SeekBar` and the time left, for any player (seconds).
  `ResizeGrip` starts the compositor's interactive resize on press. `ColumnGrip` sits at the
  foot of a column's divider: a drag asks for `size` plus the drag (`all` while Alt is held),
  a double-click asks for a fit; the owner clamps through `ColumnFit`. `PaneEdge` is the drag
  edge of a side pane (Files places and preview, Inbox list): `paneWidth` is `ui.prefs`
  `panes.NAME` within `least`..`most` and `room`, saved once on release and held until the core
  echoes it; a double-click sends `null` (back to `standard`). `ScrollBox.reveal` lays
  out the Columns above the item first, so what just appeared is measured before the glide,
  then follows the item while the content's height keeps changing (a `Grow` still opening
  around it), until it holds still for `revealSteadyMs` or the person scrolls.
  `ScrollGrid` is the
  GridView twin of ScrollList; both give `itemAt(index)` (a made delegate or null), e.g. the
  rect a Lightbox grows from. `ScrollList.reuseItems` is Qt's delegate pool, opted into only by
  lists whose delegates hold no state of their own beyond motion they settle when their data
  changes (the Store's category lines). Neither has the item view's own key cursor (`keyNavigationEnabled`
  off): once a clicked row holds focus, keys reach the view before its owner, and the view's
  Up/Down moved its hidden `currentIndex` and scrolled to it (the file browser jumped to the
  top). The owner keeps the cursor and calls `reveal`, which jumps (`positionViewAtIndex`,
  Contain): reveals follow the keyboard cursor, and a glide trailed a held arrow by rows.
  `WindowPage.below` is the height of the bar above the page; a page with nothing above it
  (Properties) leaves it 0 and sits `appSide` from the top, as from the sides.
  `WindowListPage` is `WindowPage`'s twin for a page that is one long list (Dictation's history,
  400 rows over 7 days): a ScrollList with `header` and `footer`, so only the rows in view are
  made, not every row with its app icons on each open.

## Card frame, headers, empty and error states

- Every popover card is a `PanelCard { cardWidth }` (outer width), children go inside, and
  `contentWidth` is the inner width. `padding` is 10 (`Tokens.pad`); Power alone passes
  `Tokens.cardPad` (16). `Tokens.cardFrame` is the frame's width for code that must know a
  card's size before it exists (Emoji's placement).
- `Header` is every section and title row: `role` ("header", or "title"/"headline" for a panel's
  own title), `trail` for the controls on the right, `inset` (`Tokens.rowInset`, 0 where the
  content has its own 16 px padding, as in Power). `Footer` has the same `inset`, and
  `tone: "danger"` for the red line; no caller sets its colour.
- `RowFlash` is the one "here it is" mark, an accent wash over a `flashArea` (a `SettingsRow`'s fill, a
  `Header`'s line), held `flashHoldMs` from when it is fully drawn and `settled` (page faded in, list
  still: a busy machine draws those late). A `SettingsPage` has one, in its `RowReveal`
  (`reveal(title)`): it waits for the row, by its `foundAs`, while the page fills (`revealWaitMs`, then
  the nearest shown group or the top) and follows it until the height holds still. Only the person's own
  press, wheel or key (`KeyDriven.steered`) stops it. A page the keyboard opened lands on that row.
- `ListSearch` is a search Field over a list: Escape clears it first (then passes on); arrows and
  Ctrl+J/K/N/P become `stepped` while something is typed, and Tab leaves the field.
- `EmptyState` is every "nothing here" and "unavailable": `text`, an optional `glyph` or
  `picture` (a Component), an optional `heading` over the text and
  `actions` (buttons) under it, `tone: "danger"` for failures (red text, an
  alert glyph when none is given). With no glyph or picture it is a short block (padding
  `emptyInline`, the failure's own alert glyph included); with one it is a page-sized state
  (`emptyAbove`).
- `QuietLine` is a state the page still works through (offline, showing saved content): glyph
  and secondary text, no colour, `shown` grows it in on `GLIDE` and fades it on `FADE`; `above`
  is the gap it brings when the content below has its own top padding.
- Every panel with `Pages` navigates the same way. `enter(name)` goes one page deeper and records
  the page it came from as that page's `backTo`; `stepBack()` (Escape and the Back button) returns
  there, false on "main"; `home()` goes to main; `startAt(name)` is what a panel does when it opens
  (`backTo` is main). Entering a page that is already on the way
  back goes back to it, so none sits there twice. Each page
  keeps its own `backTo`, so the Back label of a page sliding out doesn't change mid-slide. The
  label is the `backName` of the page Back returns to (its `title` unless set, as Sound's "Input"),
  or the panel's `mainName` for main. A panel handles its own first steps (a pairing ask, a search
  query) and then returns `pages.stepBack()`. State a page shows is cleared on `pageLeft(name)`, once
  that page is off screen, not when the move starts. A `Page.trail` is the one control at the nav
  bar's right end; the title stays centred and gives way to the wider of Back and the trail.
- A titled `Page` with `holdsNested` (Bluetooth's Controls, for an extension's device page) folds
  the one `Pages` inside it into its own nav bar, which sits above the scroll: the inner `Pages`
  draws no bar, the host's bar shows the inner page's title, trail and Back, crossfading with the
  slide, and the host's `stepBack()` steps the inner `Pages` first. It is opt-in because a `Pages`
  can sit under a titled `Page` that isn't its frame (the Wi-Fi card in Settings' Wallpaper effects
  preview), and one host folds one `Pages`: two would each claim its bar. The inner main is shown
  as the host, so a subpage's Back to it says the host's `backName`, never the inner `mainName`.
  The inner pages share the one `ScrollBox` between them and the host: going deeper notes the
  offset on the page left (`keptScroll`) and starts at the top, Back restores it
  (`ScrollBox.toOffset`, which lays out first, as the content has just changed height), and the
  leaving page is drawn lifted by the difference so it stays put while it fades. The inner `Pages`
  is at main again once its host has left the screen (`pageLeft`) or is started at.
- A Settings page's subpages (`SettingsPage.subpages`, each a `SettingsSubpage`) are the same
  `Pages`: the page's own content is its main `Page`, so a subpage slides as a panel's does, with
  the nav bar at the title's height and the content's inset. `reveal(title)` first shows the page
  holding the row (entering its subpage, or main); Escape steps back before it reverts or quits,
  and choosing the page in the sidebar again opens it on main (`showMain`).
- A paged card that walks through a fixed list of pages (the Welcome) moves with
  `step(name, forward)` instead: no nav bar, no `backTo`, and `StepFooter` under it (a hairline,
  `PageDots` in the middle, Back and Continue on the right). `PageDots` moves its current pill on
  `PillEdges` (motion): the edge going `ahead` on `LEAD`, the one `behind` on `TRAIL`, as the
  bar's workspace pill and the demo bar do.

## Blocked tiles, disclosure lines, stacked glyphs

- `Tile.blocked` is the reason a tile can't work. It fades as one picture at `disabledAlpha`,
  takes no press, and still takes hover and Tab focus, so the reason shows as its tooltip on
  either: a disabled item would hide the very tip that says why.
- `DisclosureLine` is a clickable meta line (glyph, words, `TurnChevron`) that folds a `Grow`
  open (`GLIDE`); the chevron turns on `FIT`. `FactRow` is one fact under it (glyph, name,
  value, an optional level).
- `BatteryMark`: green with a bolt while charging, never red then. Red only when low or
  critical and draining; at critical the outline is tinted too. The fill never draws thinner
  than `batteryFillLeast`, so 1-7% still reads. The bolt is outlined in the ground colour so it
  shows over the fill and the empty part alike.
- `StackedGlyph` draws one glyph in front of another with a gap cut around the front one. The
  bar is translucent, so the gap can't be painted in a ground colour: the glyph behind is drawn
  as two clipped pieces (left of the cut, and above it to the right), as crisp as a plain glyph
  and with no layer. The cut is rectangular around the front glyph's ink.
- `AppIconStack`: up to `appIconStackMost` app icons overlapping by `appIconStackOverlap`, at
  `appIconStack` size, as a row's trail (the VPN panel's VPN Apps row). No ring is cut around
  them: groups are translucent, so a ring in a ground colour would show.
- `AppBadge`: an app's icon at the large badge's size, a large glyph badge when there is no icon,
  and a small badge on its lower right corner (`authMarkOverhang` past the edge) saying what it asks.
- `Badge` places its glyph by the font's own line box (ascent + descent), not `centerIn`: Qt
  rounds a Text's height up (14.28 → 15 at 11 px), so centring lands on a half pixel and the
  glyph sits about 1 px high. The glyph turns about its centre while `turning`.
- `StatusPill`: a word saying a state, drawn quiet as a chip and taking no press (the Store row's
  "Skipped", where a button would be). `tone` ("attention") colours it and its word at full strength. Anything that acts is a button, never this.
- `DropCover` turns any area into a drop target while `live`: an accent tint and edge, a `DropPill`
  naming the target, and "Drop to send to NAME" (or its `offer`) while the drag is over it.
  `shownOnlyUnderDrag` keeps it unseen until then, for a target that is always live.
  A bar icon that takes drags through a shelf sets `BarModule.dropReady`.
- A file drags out through `FileDrag` (the system drag: `paths`, `files` for its picture, `lifted`)
  and is picked up by `FileLift`, which fills its parent. They are two because an Inbox drag outlives
  the bubble it was lifted from. Qt offers a press to a `DragHandler` even under an item that took
  it, so `FileLift` starts a mouse drag only from a press its own MouseArea was given (and refused).
  Not from hover: Qt leaves it stale for rows laid out under a still pointer, and such a press lifted
  nothing. `takes(point)` lets the owner turn a press down; it comes out as `passed`.
  `fingers: false` leaves touch out.
- `BoxDraw` draws a selection box over a `CellsView` (ScrollList, ScrollGrid). It lies behind what it
  draws over and is armed by whoever took the press (`arm`), since its handler gets every press.
  `ScrollList.rowHeight`: set it when a delegate has a heading above its row, so a box over the
  heading doesn't take the row.
- `CarriedPicture` is what a file drag shows above the pointer: up to three of the carried
  `files` fanned as a see-through stack, an accent badge counting them ("4 files", "folders",
  "items" when mixed) and the first name in a pill. Without a `Drag.imageSource` the Wayland
  drag has no icon. It draws off stage while `wanted` and grabs itself; the owner binds
  `Drag.imageSource: url`, `Drag.hotSpot: hotSpot` and holds `Drag.active` until `ready`: the
  icon is fixed when the drag starts, so it carries no move/copy sign. Thumbnails still loading
  get `waitMs`. The owner binds `files` only while lifting.
- An item drawn through `layer.enabled` sets `PixelSnap.active` with it (src/design/CONTEXT.md):
  on a half device pixel its text draws with doubled and dropped columns. The offscreen rig
  shows layers shifted and clipped at fractional scale; judge layers on a headless output.
- `TipHover { text }` as a child of any item gives it a Tip on hover; it is the only way to make a tooltip (never call `Tip.hover`/`Tip.leave` yourself). Empty text shows none, so a conditional tip is a binding (`text: truncated ? full : ""`) and multi-line text is `\n` in the binding. `muted` hides it for the rest of a hover once true (bind it to a press), `pinned` keeps it up without hover (keyboard focus). It anchors at the pointer on tall items. Button and GlyphButton take `tip` instead (also their accessible name).
- `SecondaryTap { onAsked: (x, y) => ... }` is the only way to give an item a right-click action (a menu, a secondary verb): right button on a mouse or touchpad, a long press on a touchscreen. A bare `TapHandler { acceptedButtons: Qt.RightButton }` is wrong: buttons don't filter touch, so it takes every finger tap. `holds: false` where the hold already means something else (Files ticking) or the row clicks through a `MouseArea`, which still clicks when a hold lets go.
- A state topic's array arrives whole on every change, and a Repeater given a new array makes
  every delegate again (a panel full of them empties and refills for a frame, which the blur
  behind it shows as a flicker, and a password being typed in a row is lost). A list topic's
  `list`, or a `filter` of it, does the same. `KeyOrder.follow(keys)` keeps one row per key, moving,
  adding and removing only what changed; delegates look their data up by `key`.
  `ReflowColumn` is a Column whose rows glide to new places (Reduce motion: are there at once) and fade in (`slideMs`). Its move
  also fades to 1: a move starting while a row still fades in cancels the fade, and the row
  would stay at whatever opacity it had.
- `PresetRow` is the one way to pick, make and change named presets (Camera, Sound): one row and
  its menu, never a list of rows with a save row under it. The menu holds the built-ins, then
  "Yours", then New Preset…, and for a chosen own preset Rename… and Delete. After a change the
  same row says Edited with Reset and Save as New… (Update for an own one). A name is typed in the
  row, prefilled with a free one; leaving the row cancels (`InlineEdit.leaveCancels`; its own
  buttons and another window don't count), so a click elsewhere never makes a preset.
  `subjectKey` names what is being changed (a camera, a sound device): when it changes, the name
  being typed, the problem shown and the undo toast go, since the verbs act on what is selected. The page gives it `builtIn` as `{key, name}`, `own` names,
  the topic's `chosen` ("" for none, shown as Custom), `edited` and `undoable`, `subject` (args
  every call carries) and an `UndoToast`. It calls `PREFIX.preset|save|update|rename|forget|undo`,
  whose shared behaviour is core's `util/named_presets.rs`. Undo is offered only when core says
  something was lost, and goes as soon as core can no longer undo.

## Timed switches

Anything that can be on for a while (Do Not Disturb, Stay Awake) is a `TimedPill`: the pill turns
into 1, 2, 4, 8 h and ∞, and while on it shows "Until 4:30 pm" (core keeps the end as wall-clock
seconds). The choices fold back on Esc, a tap elsewhere in the card, the switch changing, or the
panel closing.
