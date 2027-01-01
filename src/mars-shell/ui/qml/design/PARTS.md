# qml/design: parts of the big surfaces

Part of the design system notes; the index is CONTEXT.md.

## Now Playing parts (media)

The numbers sit in each file.
- `MusicWave`: five bands eased on `Feels.voice` (attack 0.025 s, release 0.22 s), lifted by a power of 0.65, drawn by
  `hills.frag` on the played part only; the frame ticker runs only while a band is up. Flat with
  Reduce motion on.
- `LyricLine` / `SungWord`: while a line is being sung each word is its own layer (only then)
  whose shader wipes the light across it; the line's `lit` spring jumps to 1 when it starts and
  glides to 0 after, so the words come back down. Words keep the spaces they had: NetEase splits
  some words without one.
- `CoverWash` / `CoverBackdrop`: the cover washed once into two small textures that four copies
  turn and drift over the card; the clock runs at `rate`, which eases to 0 on `DRIFT` when the
  music stops and is 0 with Reduce motion on, and then nothing ticks. The copies are drawn together at a quarter size and blurred
  there (`BlurredCopy`, sigma 15). Without that blur their
  own shapes show as blotches. They run on the frame clock.
- `BlurredCopy` (the one blur; `ScreenBlur` is one under a dim): the item rendered into a texture
  `shrink` its size, two Gaussian passes of `sigma` item px there, stretched back. No averaging
  before the shrink: at sigma 5 it changed a screen of text by at most 8 of 255 (measured).

## A conversation's parts (inbox thread)

The numbers sit in each file.
`MessageBubble` takes `roomy` for a mail's full-width card, with `hovered` tinting a folded one.
`MediaShot` is a picture's place (`PicturePlace` sizes it, `AlbumGrid` lays out an album). With Reduce
motion on a moving one waits for a click (`waitsForClick`); a GIF's badge says it moves.
- `BlurredCover` (surfaces) sits over a copy of what it covers (`behind`) blurred at an eighth
  of its size and darkened (SHRINK 8, DIM 0.72), which hides the original (the window is
  see-through: it would show sharp), and brings its content in with it. Inbox's viewer, the
  Store's screenshot viewer and the camera's viewfinder put a `MediaStage` (parts/stage) in one; the stage itself has no ground, so
  a window can show it over anything. The picture is inset by `gutter`, so the arrows sit beside it;
  a click anywhere but the picture, caption, a button or a strip cell closes it, not after a drag.
  Over anything else it takes every press; filling a window of its own (the Viewer), `takesPresses:
  false` leaves the empty ones to the window, which moves by them.
- A map card's top corners stay square: Qt has no clip to a rounded rectangle for a group of
  tiles short of a shader pass.
- `ChipField` holds chips and a line to type more (comma, Enter or Tab makes one, Backspace takes
  the last back to text, leaving the field makes one of what was typed), with the owner's
  `suggestions` under it; the line sits after the last chip while 80 px are left on that row,
  placed once the Flow has laid out (a Flow can't size its last item to the rest of the row).
  `Chip.error` draws a wrong one.
- A reaction pill shows its `picture` (custom emoji).
- `Avatar.mark` draws `AvailabilityMark` on the face's edge at 45° (`markAtTop` when an app badge
  holds the bottom corner): a green dot, a dim-ink ring, a moon (paused) or headphones (huddle), in
  a ring of `Theme.bg`. Others' marks change in place (many on screen, not acted on); only
  `markPops` (your own, after your Active / Away) pops from 0.4 on `POP`, ~1.7 px past a 15 px mark.
- `StatusEmoji`: a `:name:` without its picture yet shows nothing.
- `EmojiButton` asks the emoji panel through the singleton `EmojiAsk`: the pick comes back to the
  caller instead of being typed (`emoji.type` types into whatever has the keyboard once the
  picker has gone, and a ZWJ sequence typed key by key arrives in pieces). The pick takes the
  ask at once; every close drops what is left, so a picker reopened mid-leave by a key never
  answers an old ask.

## Pick lists and the session sheet (clipboard, session)

- `PickRow.glyphLead`: the clipboard's narrower glyph column (21 + 11 px, rows 41 px);
  the launcher's are 28 + 12. `leadless` has no such column. `ChoiceTile`: the pointer chooses.
- `RoundImage.natural`: shown at the picture's own size (a thumbnail core already fitted); nothing until it has loaded.
- `RoundImage.sourceSize`: the decode size, by default its box at the screen's scale; set it to share one decode between boxes of different sizes (the Store's screenshots).

## Over a frozen screen (the lens)

`Spotlight` with no aura and an
opaque shade rounds a card's corners from outside; `TextOverPicture` is QtRendering since it is
drawn scaled; `Field` kind `bare` is a hero's text with no ground or icons, inside a pill that
draws its own.

## Picking what to share (parts/share)

`ShareFrame` is the accent ring and centred label pill on a window or the whole screen: faint on
hover, full once chosen. `ShareArea` shades outside a drawn area (`Spotlight`, no aura) and rings
it. `WorkspaceDots` is one workspace in the picker's strip: its label over a dot per window (six at
most), the current one filled, the dots in the accent when the chosen window is there.

## The workspace overview's pieces

`WorkspaceCard`: the wallpaper cover-fit with the depth effect (`steppedBack`), the screenshot
over the current card until its windows are live (`covered`). `ScreenBlur` is a `BlurredCopy` at a quarter size, sigma 5 there, redrawn only when its source changes, which the screen picture never does.
`RingEdge` is uniforms only, so a corner radius that changes every frame of the zoom rebuilds
nothing. `FramePulse` is the capture clock's pixel (src/overview/CONTEXT.md). Labels and pills are
drawn at grid size and scaled with the camera (`QtRendering`).

## A call's stage (inbox call card)

A call is drawn on a stage that stays dark in either theme, as video players are. `VideoFeed` is
the C++ item in `src/video`. `PhotoBackdrop` loads their photo at a few pixels and stretches it:
a soft wash with no blur pass, then dimmed. `RoundControl`: `on` is the light fill of a toggle
you set (muted, camera off), `kind` "stop"/"go" the solid red and green; disc-wide, so a changing
caption never moves the row.
- A DarkStage takes every press on it, except on a Movable card (`takesPresses: false`, as the
  call's stage and a SelfView's ground have it), where a press on no control is the mover's.
- Movable: a card on a full-screen keyboard-less layer that the pointer moves and, with
  `resizable`, resizes by its corners at `aspect`. Its place is a pinned point (`anchorAt`) and
  the corner of the card held there (`pin`), so a card that grows or shrinks (a collapse, a
  resize, a tray opening) stays at its corner; after a move it is pinned at the corner nearest
  the screen's. Detach is the other way a card gets loose: a panel taken off the bar.

## The lock screen (LockFace, GlassClock, LockField, LockLine, LockNotes, Lift)

- One scene for lock surfaces and the veils around them (`qml/lock/CONTEXT.md`). LockFace
  carries the fingerprint mark (`FingerprintMark`, parts/fingerprint/CONTEXT.md) in the field's
  place, sized `lockMark` of the face's height as the dots are. `cover` (0
  desktop, 1 locked; `COVER`) drives all of it, so a finger holds it anywhere: backdrop opaque
  from 0.6, 4% zoom, the clock flying home from a Txt copy of the bar's time (`barTime`, out by
  5%, then the glass in: never two fonts at once). Date, your message, the line under the clock, field, music are `Extra`s
  arriving on ENTER past their `from` going up, all leaving when the target drops.
- GlassClock: a Nunito Black digit stencil (digits-only cut in `ui/fonts`, OFL), the backdrop's
  blurred texture through it with lens, white, sheen, rims (stencil minus a shifted copy) and a
  shadow; a minute melts (`MELT`). It draws all five cells into one fixed texture and slides it by
  the lead (a 12-hour time's missing first digit), fading cell 0 with it. `LockNotes` is the words
  of the face, `LockLine` the line under the clock; `LockPreview` shows both small in Settings. `Lift`: a blurred black copy under white words. Field: shown
  once typed in, refusals `WOBBLE`, dots `TypedDots` (a ListModel: a count Repeater rebuilds all per key) of `TypedDot`, which
  pops in. Every password `Field` draws the same dots (`FieldDots`) over its own mask, which stays
  as unseen text so the caret, selection and scrolling are the input's.

## Settings parts

The Settings-only parts (`FlowTile`, `ScreenPreview`, `Desk*`, shortcut demos, `PromptRow`,
`TerminalPreview`): qml/settings/CONTEXT.md; the arrangement's `ScreenStage`/`ScreenTile`: qml/settings/devices/CONTEXT.md.
`TerminalPicture` (C++) draws recorded terminal lines. `cursorShape` (`block`, `bar`,
`underline`) and `cursorLit` set the cursor, `suggestions: false` leaves out the letters marked
`s`, and `colours: false` draws those marked `t` in the terminal's own ink without underline.
`TerminalPreview` is it on the terminal's ground at a fixed height, sized by `textSize`, its
cursor blinking while `blinking` (never with Reduce motion).
`CommandDemo` plays a command in a small terminal: types `sample.command` a letter at a time, then
shows `prints` (lines of tinted spans) and a new prompt. It takes the room of the finished text from
the start, so nothing below it moves, plays once each time it is shown, and is finished at once
with Reduce motion on.
`ShortcutDemo.inputs: false` drops the keys and touchpad and lets the stage fill the demo's box (an explainer's demo is one: `binding: ({ combos: [], demo: "shake" })`)
(the Welcome's key pages): the scene lays out at that size, so a wide box is a wide desktop.
`DemoStage` loads the wallpaper only while on screen (`OnScreen.shown`): pages hold many demos.
`DemoDock` is the dock rising from the screen's foot (scene `dock`; `Appear`, so it pops on the shell's `enter`); `DemoApp` draws `calculator` as a readout over a key grid. `arrangement` is two screens side by side. A window's `sunk` (with `sinkBy`) shrinks it into the dock; the bar's `pulse` swells one workspace dot on `Feels.pop`; `DemoSelection` labels the drawn area with its size at the real screen's scale; `DemoOsd` also knows `keyboard` (a level) and `camera`/`camera-off` (On/Off). The shortcut subpage (`ShortcutPage`, `ShortcutKeyRow` in settings/learn) puts a `ShortcutDemo` in a `SettingsGroup` over the "Keys" group.
Pointer demos copy their plugin: `grow` (0 to 1 of `Tokens.demoShakeMost`, mars-shake's `max_scale`) redraws the arrow at that size from its tip, `brisk` lets the pointer follow quick strokes, and a window's `dented` bends only a circle under the pointer (`shaders/dent.frag`, mars-press's falloff, strength and radius scaled up for a small desktop) with its layer on only while it dents.
- `PageNote` is a page's line of words between groups: `Tokens.pad` in from the column, wrapping,
  `sub` (or `empty`/`caption`). `ListOrSegmented` shows `choices` as a `ChoiceList` under a
  `Header` (`label`) while `listed`, else as a `Segmented` strip; it fills `room` as a list and
  fits its strip within it.
- `MissingLines` says what needs a line in a file of the person's own (`needing`, `where`, `ending`) and
  gives the lines as one block with a copy button, and says under it which of them undoes something the
  person set; `missing` is a `{file, lines}` of `terminal.lines`, nothing shows at null.
- `AppPickList` is the app picker of Settings' add dialogs: search, list, and one line for
  "none" or a failure (`failure`, the owner's too). `load(verb)` asks core afresh and drops an
  earlier load's late answer.
- `PickButton` is a value with chevrons that opens a menu under it (`opened()`, then `offer(menu,
  rows)`): a row's own pick when one row holds several (the night's days and times, an app's level). A
  `ColumnPick` is one in a table's column. `CountBar` is a short bar with its number, its length the
  share of `most`.
- `GlyphChoices` picks one glyph of core's list (`{key, glyph, name}`, the name as tooltip) as
  a wrapping row of `Swatch`es with a `glyph`: the chosen one rings in the accent, a pick holds
  through a HeldPick on `chosen` with `act` as PillRow's and Segmented's. Disabled, it fades by opacity alone: a
  layer would cut the chosen ring off, which reaches outside the row.
- `SampleChoice` is one small drawing picked from a row (Glass/Material looks, the bar's Shape):
  its children are the drawing, filling its tile, under the chosen and focus rings, press nudge,
  keys and `busy` spinner. `SampleChoices` is the row: its `options` ({key, name}) each get a
  `SampleChoice` drawing the `sample` component, which takes `key` and `corner`, and it holds
  the pick through a HeldPick as GlyphChoices. Glass, Shape and Layout are each one.
- `SoundTile` is one sound on Settings > Sounds: its glyph in an accent badge, its name, and the
  theme it plays from (a dot before it when picked by hand). A click or Space/Enter plays it, and
  the badge fills while the preview plays; Change asks for its choices. Silent, it fades and
  doesn't play.
- `WallpaperSample` is the current wallpaper at a sample's size (one shared decode for all, since
  no smaller copy of the applied, recoloured picture exists) in a `RoundedLayer`, which cuts a
  full-width bar at its corners. A `GlassPane` on it is a glass shape at `area` (shares of the
  picture): a `BackdropStandIn` under the `GlassFace` the shell's own glass uses, from a `look` as
  core's presets give it.
- `BackdropStandIn` draws what the compositor puts behind glass where there is none (a picture
  of the desktop): blur is `behind` at `seen` rendered small and scaled up
  (`ShaderEffectSource.textureSize`, never a blur effect), darken a black layer.
  `PanelStandIn` puts one, in the panels' own material and corner, under a panel card drawn on
  a picture (the Theme preview's Music, Wi-Fi and notification), so it reads as it does on the
  desktop instead of as a bare tint over the windows.
- `GlassRow` is the Glass row on Bar & Panels' Material subpage: the
  choice's sentence and `GlassChoices`, a `GlassSample` per look, led by Follow windows for the
  panels (`followsWindows`). A sample is two windows (core's `ground` on the front one,
  `others_ground`, else `ground`, on the back one), or, given a `barShape`, that shape's
  `BarShapeSample` (at ground 1 while `solidBar`) over one panel. A null `look` (Custom) shows the tune glyph. The preset looks are
  core's (`windows.glass.presets`, `windows.panel_glass.presets`); no number of theirs is in QML.
- `BarShapeChoices` picks the bar's shape from `BarShapeSample`s over the wallpaper: the bar as a
  top-edge strip, a rounded strip set in from the edges, or three pills, in the panels' look
  (ground 1 while `solid`).
- `WindowsDesk` is the picture at the top of Settings > Windows (and on its Custom glass subpage): the
  wallpaper, a bar strip and four `DeskPane`s (Browser, Notes, Files, Terminal) laid out from the page's
  `scene` (layout, spacing, corners, New window opens, Focused column, the glass `look`, the names of the
  always-solid apps). A pane glides to its place on `Feels.glide`, fades in or out when the layout
  has no such window, and takes its ground, corner and solid state on springs; it is a `GlassPane` over
  the wallpaper, so the glass reads as the preset samples do. Over it a `DeskContent` draws the
  window's stand-in (terminal lines, folders, a note, a page) at `Tokens.deskScreenWidth` and scales
  it to the desk, so spacing and glass read against something. Gap and corner sizes are
  `Tokens.deskGaps` and `Tokens.deskCorners`: a sketch's proportions, not Hyprland's pixels.
- `ChoiceCard` is every card picked in a `ChoiceGrid` (`SchemeCard`,
  `PointerCard`'s card): the press nudge, Tab and Space/Enter, the `CardFace` with its chosen
  ring, the focus ring, hover and `ReleaseWithinBounds` tap, and `busy` as a spinner (after
  `Pending`'s wait) at the end of `nameLine`, whose words end at `nameEnd`. A card is only its
  content (children go on the face) and its `ground`. Picture tiles with a `ChosenRing`
  (`WallpaperTile`, `Swatch`) and filled `Tile`s are other kinds and keep their own.
- `DeviceOutline` is the one painter of a phone or tablet, on every surface (Arrangement tile,
  Devices panel head, shelf tile, the shelf's folded `mark`, pairing). Its caller gives a box
  and core's device `screen` record (`{width, height, rotation, shape}`, as the device is held
  now, the shape's fractions in that same frame); the body takes the record's aspect, centred
  in the box, so a turned phone lies on its side everywhere. With no record (a device that
  never told its screen, a pairing app too old to send one) it is `Tokens.deviceAspect`, the
  only fallback. Callers never pick an orientation or an aspect, and never by phone or tablet.
- The `face` is the device's wallpaper colours (up to three, src/mars-link/app/CONTEXT.md), drawn
  as `aurora.frag`: the first as the ground, the others as soft pools of light on it, so a device
  reads as a lit screen without a picture of the wallpaper, and a label on it sits on a scrim.
  Its edge is the screen's own light, not a line laid on it: `Tokens.deviceEdge` px showing the
  colours from the point across the screen, lifted towards white by `deviceEdgeLight`, so it stands
  out from whatever colour is beside it.
  No colours: a plain `bgAlt` body with a hairline. `mark` draws only an ink stroke (no face, holes or folds).
- `DevicePortrait` puts one in a filled tile with a status mark (spinner, check, red cross or
  exclamation, popping on POP).
- `LookRings` (behind a device picture, sized to `DeviceOutline.drawn`, its `corners`): thin
  accent copies of the outline grow `lookRingReach` px past its longer side and fade, one every
  `lookRingGapMs`, each over `lookRingMs`. A fixed loop nobody touches, so it runs on Animators
  (render thread) with an ease-out on the scale, only while shown and on screen; it fades out
  through `Fade` when the look ends instead of stopping mid-ring. Reduce motion: one still ring
  halfway out.
- `TurningGlyph`: a glyph turning once per `spinMs` (the `Spinner`'s turn) while `turning`; it
  finishes its turn when stopped, so it always comes to rest upright. It draws with QtRendering while it
  moves (native glyphs turn jagged) and natively at rest, like every other glyph. `Badge.turning` and
  `GlyphButton.turning` use it; `Badge.lit` gives a badge the hover shade of a bigger hit area
  around it (a device picture that is the button).
- `BlurFade`: one of several stacked faces swapping in place. The leaving face's sharp copy
  fades faster than a blurred copy of it (`BlurredCopy`, made visible only while moving), so it
  dissolves; the arriving one comes the same way back from 0.97 on ENTER. FADE drives both.
- `SwapGlyph`: a glyph that can change, each pair of icons with its own animation
  (`parts/iconswaps/CONTEXT.md`). `Button`, `GlyphButton`, `RoundControl` and `Tile` take its `swap`,
  a `GlyphSwap`, and hand it on unread.
- `Morph`: an item travelling between two places and sizes by its owner's spring (`at`). While
  moving it is laid out at the larger size and drawn scaled from a layer; at rest at its own size.
- `SlideRow` of `SlideItem`s: a row whose items slide into a gap while the one leaving fades
  (`present`) and resize to `wide` on FIT, drawn scaled while moving. Its implicit size is
  where it lands; `drawnWidth` is where it is.
- `BarLayout` (C++): the bar's pieces, keyed, laid out in groups in three places, gliding to a
  new slot when the places change; one can be held (`hold`, `letGo`). Its rule and its reasons are
  in `qml/bar/CONTEXT.md`.
- `SettingsRow.detail` opens under the row in a `Grow`; it is made on open and destroyed
  `detailKeepMs` after closing, then `gc()`, so a closed row holds nothing. Rows inside a detail
  are `nested` (a lead one step in, at `textIndent`); under a Group's last row the last one
  rounds to its corners. Revealed rows (the glossary's) are `revealed`: at the page's left
  edge with no divider above, so they read as one block with the row they open under.
- A clickable or pickable `SettingsRow` inside a `SettingsGroup` is a Tab stop: Enter and Space do what
  a click does, with a focus ring (`RowKeys`). Screen readers hear title, value and `sub`, and a role
  that follows the row (`spokenRole`, `spokenChosen`, `spokenTitle`). `takeKeys()` hands it focus.
  `takesKeys` turns the stop on for a row outside a SettingsGroup, or off where the row's own button is it.
- `ScrollBox.followsFocus` scrolls to what Tab reaches, only when it is cut off or under
  `coveredAbove`/`coveredBelow` (a faded edge, a pinned head, the Save bar).
- `SettingsRow.leadSize` gives a row a bigger picture (44 px, `Tokens.extensionPicture`) with the
  row grown to fit it; `leadDimmed` fades the picture alone. `ExtensionAbout` is what opens under
  such a row, in line with its words: what it is for, what it can do through Mars, its buttons
  (its children) and its size.
- `SettingsRow.subLines` lets the line under the title wrap where the row is narrow (1 unless
  given). `SettingsFactRow` is a row that only tells: a dim title, the `fact` at the right, what
  it is `about` under that; both wrap rather than cut. `CopyWordsButton` copies `words` and says
  "Copied" once core has them, or "Couldn’t copy" with `failed` (`CopyButton` is the glyph alone).
- `SettingsRow.titleRole` names the title's `Txt` role (`strong` while `titleStrong`).
  `FontRow` is a font's row in Settings > Fonts: its name (or the words given) at `specimen` size
  in its own face, loaded from `source` once `near`, led by a `RadioDot`; while `chosen` it is
  open on a paragraph and a line of letters in that face.
- `PlayButton`: core answers a preview once playing (after any download): `busy` until then;
  nothing tells when it ends. `playing` swaps in the pause glyph (the voice note's button);
  `diameter` sizes the disc and the glyph with it.
- `Format` (singleton) is where text for a time comes from: `clock` (m:ss, h:mm:ss from an hour),
  `duration` ("30 min", "2 h 5 min", "7 days"), `ago`, `day` (Today / Tomorrow / Yesterday, else
  "ddd d MMM"), `timeOfDay`, `until` (a time, with "tomorrow" or
  its day once it is over 24 hours away), `dateTime`, `longDate` ("3 December", the year only when
  it isn't this one) and `longDateTime` ("3 December, 14:20"). The day and the month swap
  ("December 3") when the topic's `month_first` says so: take `datePattern` and its siblings, never
  a pattern of your own. Time of day is 24-hour unless the `region` topic's
  `hours24` is off (`Format.hours24`, `timePattern`); the bar and lock clocks (`Clock.format`)
  take `clockPattern`; the bar's own time is `barClock` (AM/PM in 12-hour, the lock never shows it:
  the lock's copy of the bar text uses it, and the glass clock grows from the digits' centre). The
  glass clock fills its five cells from the right and springs one cell over when the hour gains or
  loses a digit, so 9:59 to 10:00 melts the 1 in and re-centres.
- Raw codepoints live only in `Tokens` as `glyph*`; one codepoint has one name.
- `Slider` is controlled: while held it draws the dragged value and emits `moved`; the owner's
  `value` binding stays in charge and wins on release (`released`). A wheel over a slider inside
  an interactive Flickable scrolls the list instead. `SliderRow` sends through `act` or
  `settle`/`preview` (CONTEXT.md, "Controls"); its `slid` stays raw, for owners that map it.
  A mark's label is centred on its tick but kept inside the slider, so labels at the ends
  (`[[0, "Off"], [100, "Strong"]]`) line up with them.
- Dragging into order (`Reorder`, worn through `Reordered`; rows take it by `ReorderGrip` or a
  `ReorderHandle` (⠿) at their end; a Menu's choices styled
  `"movable"`, whose order comes back through `moved` and `rearranged(list)`): the owner's model
  changes a moment after the drop, mid-glide, so `commit()` hands each item's distance still to go
  to the item now in its place and nothing jumps; no answer in 1.5 s and everything glides back.
  The dropped row lands on `ARRIVE`; rows of different heights pass `spans`.
- `CarryChip` (drag/) is a small thing picked up and carried along a line (the bar's items in
  Settings > Bar): a faint fill with a hairline at rest, stronger on hover, the open hand over it
  and the closed hand while carried, lifted on `PRESS` (`chipLift` and the lifted shadow, an
  opaque face). It reports the pointer along its `frame` (`grabbed`, `dragged`, `dropped`); the
  owner moves it. Its landing place is a `LandingSlot`. A rubber band past a limit is
  `Tokens.resisted`, the one curve `Elastic` and `Pager` stretch by (`Tokens.unresisted` is its
  inverse).
- `BarTray` / `BarTrayChip` (parts/settings) are Settings > Bar's More items: a quiet card (title, hint,
  `chips` a `ListModel` of `{itemId, name, glyph}` the owner keeps stable, so a held chip is never rebuilt) holding `Chip`-looking tiles that can be grabbed (`grabbed`,
  `dragged`, `dropped`, in `frame`'s coordinates), pressed with Enter or Space (`activated`) and
  faded while held; `pops` makes a chip spring in (`poppedId` on the tray picks which; `popped` says it is done). `BarLeavingChip` is the chip that shrinks and fades from a point to another (`from`, `to`, `gone`). `targeting` outlines the card as a drop target and `hovered` turns it to the
  accent. `CarryChip.dragged` reports the pointer's `x` and `y` along its frame.
- `DaylightMap` (parts/settings) is the dotted world map with today's daylight (its shader:
  ui/shaders/CONTEXT.md): a pin at `home`, a tag over `pointed`; it reports places in degrees.
- `TurnedClock` / `TurnedNumber` (parts/settings) are the big clock of Date & Language; while `turnable`,
  scrolling, dragging or the arrow keys on the hours or minutes emit `turned(minutes)`, and the owner keeps the time.
- `FoundList` (parts/settings) is a search field over a list of fixed height, for rows found elsewhere: the
  owner answers `query` with `rows` and says which query they answer (`rowsFor`), so Enter waits for the
  answer to what is typed. `subOf` and `captionOf` are asked per row shown, so a text that
  changes each minute, or costs something to make, never rebuilds the list.
- `BarGround` is one of the bar's faces, drawn by `bar/BarPlaces` for each row of
  `BarLayout.faces`: a `GlassFace`, or a plain fill while square and solid. A bar drawn over a
  picture (the Items editor, the Theme preview) passes that picture as `BarPlaces.backdrop` with
  where the bar lies on it (`backdropArea`), and each face draws a `BackdropStandIn` under its glass.
- `NameLine.org`: a Slack Connect company after the name, in tertiary ink, at most half the room.
- `WindowDialog` (ConfirmDialog is one) sits under menus (z), so a row's
  Menu opens over it, gives the keyboard back to what had it when it closes, and closes on a press
  outside after the press. Tab goes round inside it (`TabFence`, as in a `Menu`, where it moves like the
  arrows), so nothing behind it can be reached or pressed by key. `leading` holds what sits apart at
  the left of the button line (the clash question's "Compare…", the rename's summary), in a row as
  wide as the buttons leave.
  The card grows with its content and never scrolls by itself: content that can get long goes in a
  `ScrollBox` with `maxHeight: bodyMost`, the height left in the window beside the title and the
  buttons (`cardMost` is the same for the width). Both read the window's size, not the dialog's,
  which is 0 until the first open moves it into the window.
- `RequestDialog` is the `WindowDialog` of a Settings page that sends one request (a new password, a
  port, a printer's address). A failure shows in its own line, since the page's banner sits behind the
  scrim; one that comes after it closed goes in the banner, until the next try. `canceled` shows
  nothing. It empties its fields (`onEmptied`) once it is gone, so nothing blanks while it fades.
- `InfoMark` is the ⓘ beside a row's title (`titleTrail`): after `explainerHoverMs` of hover or
  on keyboard focus it opens the explainer under it, a `TipWindow` (input passes through, so
  nothing in it can be pressed) with `heading`, `text` and an optional `demo`, loaded only while
  open. Escape or leaving the ⓘ closes it. The card is `ExplainerCard`: it keeps itself inside its window's
  width, as Hyprland doesn't slide a popup it flips above its anchor. `Segmented.preview`
  opens the same one for the choice under the pointer: `preview` is a demo with a `choice` property,
  the heading the choice's name and the text its `says`. It keeps the last choice shown, so crossing
  the gap between two buttons doesn't close it.
- `SwitcherDemo` plays Alt+Tab as each choice of the switcher setting shows it. Its overlay
  (`DemoSwitcher`) copies the arrangement of `switcher/`: change one, change both.
- `SegmentedRow` is a row whose control is a `Segmented`: beside its words, or under them when the
  row is narrower than `stripBesideFrom`. A `Segmented` is one Tab stop: left and right move
  a ring over its choices, Space picks (Enter too on a Settings page, `RowAround.activates`), so nothing is chosen on the way past.
- `SettingsRow.leadSize` widens a lead and the row with it, `leadTall` makes room for one taller than
  it is wide; `nestedInset` is where `nested` rows
  start, for rows opened under a wider lead.
- `GameCover` (pictures) is a game's tall cover, or a controller while there is none.
- `SettingsHero` is the thing a page or group is about: its picture (whatever is put inside), its name,
  a line of `words`, and `trail` at the end. Play's running game and an app's page use it.
- `ConfirmDialog.tell` says something with one button (`cancelText`) and asks nothing.
- `RadioDot`: a pick-one mark, a ring whose accent centre springs in while `chosen`; `RoundCheck`
  is its many-at-once counterpart. `RoundCheck.partly` (some of what it stands for is chosen) draws a
  dash in place of the tick, whatever `chosen` says; the mark bends from one to the other on `SNAP`.
- `CheckTile`: a tickable card (RoundCheck at the left, any content beside it), filled while
  chosen; the clash compare list's two sides. `pickOne` marks it with a RadioDot instead: one of a few.
  `CheckLine` is its one-line form.

## Pieces in a name (the explorer's rename field)

- `PiecesField` is one line of text runs and `PiecePill`s. `pieces` always alternates a run and
  a pill, starting and ending with a run (`reset` makes that shape from any list), so the caret
  lives in one run's TextInput and a pill always sits between two runs. Left and Right cross a
  pill as one character, Backspace and Delete beside one remove it, Home and End reach the
  field's ends; a selection stays inside one run. Enter never reaches a run: it comes out as
  `keyPressed`, as every key the field doesn't use does.
- Runs take their text once, when made. Typing writes it back into `pieces` in place, so nothing
  is rebuilt per key; adding or removing a pill rebuilds the runs (the count changes) and puts the
  caret back; `replace` keeps the count, so a pill's settings change rebuilds nothing and a menu's
  `returnTo` stays alive. `reset` empties first, so a same-sized reset still makes fresh runs.
  `caretRun`/`caretAt` outlive the field's focus: `insert` from a menu lands where the caret was.
  The line scrolls sideways to keep the caret in view (`scrolled`).
- `PiecePill` sits on the accent: it is the live part of the name, not a chosen thing. `held`
  while its popover is open (`Menu.held`).
- A Menu choice styled `"example"` puts its detail (`name[2]`) at the row's far end, cut at
  `exampleMost`: the Insert menu's live examples.
- `RenameRow`: old → new. A `problem` grounds the row red and colours the new name; it, or the
  warnings (the `"attention"` tone), wraps under the names. An unchanged row's new name (or its
  note) is tertiary.

## Progress button (store)

- `ProgressButton` is laid out at its widest state (the pill, or the ring with Cancel beside
  it), pill and ring at the trailing end, so neither Cancel arriving nor the pill narrowing moves
  anything around it. Only the label changing (Install to Open) changes its width. `squared`
  gives a plain one the corners of an ordinary button: Settings has no pills. `leading` is for one
  in a line of buttons: it starts at its left edge and takes Cancel's room only while Cancel is
  offered, so a short label leaves no gap before it. A trailing one with something to its left
  (Remove beside Open on the app page) sets `width: pillWidth` while idle for the same reason.
- At rest while busy, the button itself is the ring's circle: the mask's layer is on only while
  the box moves or while `blocked` fades it as one picture.
- The stage line under it (the header's subtitle, a row's summary) is the caller's: it swaps in
  place and is not part of the button.
- `blocked` is the reason it can't act (offline): a cover takes every press and hover and shows
  it as the tooltip, as `Tile.blocked` does.

## Store cards and rows (parts/store)

- One family: `AppLockup` (icon, name over two lines, summary elided, optional `kicker`; `ink`
  for words over art) is inside every `AppRow` (hover tint, sinks, the row-size `AppButton`) and
  every `AppCard` (`wide` for App of the Day, else a half card: brand colour, the screenshot
  fading in over its BlurHash once decoded, a gradient from the art under the words). `ListCard`
  is a title (and an optional `sub`) over `AppRow`s; `iconSize` and `lines` (the summary under
  each name) let a smaller card drop to name and button. An `AppRow` narrower than
  `storeRowLeast` puts its button on a line of its own under the name, so the name keeps two
  lines; a row with no `state` yet (only `id` and `name`) is still coming: faded words and a
  `Spinner` where the button goes, turning while the Store is online. Rows and cards emit `aimed(source, parts, corner, id)` on press (the page is made
  then, for `Expand.prepare`; `parts` is icon, name, summary, button, the order `AppHeader.parts`
  keeps), `picked(...)` on release or Enter (card corner for cards, the
  row tint's concentric corner for rows) and `installAsked(id)`; Open and Cancel they do themselves.
  `AppRow.pill` puts a `StatusPill` where the button would be (Installed's "Skipped"): the
  button is `replaced`, though its job words still take the summary line while a job runs. `BrandArt` is the one
  brand colour to art and ink rule (cards, the app header): it takes the wire's `brand`
  (`{light, dark}`) and uses the one for the theme showing. Buttons over the band (back,
  Remove) take its `ink`, as the words do: a filled button in the theme's fg vanishes on a pale
  band.
- The app page's parts: `AppHeader` (band in the brand colour when there is one, the large
  `AppIcon` at a fixed place so Expand can measure it before the data arrives, the header-size
  `AppButton` with the page's `button.subtitle` under it, Remove through `InlineConfirm` or
  "Part of Mars"), `ShotStrip` (two shots wide, scrolls
  sideways, asks `store.shot` only once `load` turns on, each picture fades in over its BlurHash,
  the brand colour where it has none, `picked(index)` on a click), `ZoomableShot` (the viewer's
  `ZoomablePicture` of one shot: its BlurHash at the shot's `w`/`h` fitted size until the file is
  decoded, then fading out over it on `FADE`), `AppAbout` (four lines, "More" opens the rest in place
  with `Grow`),
  `ReleaseNotes`, `VersionRows` (the package Install picks says so; others carry an `AppButton`
  for `pkg:NAME`) and `InfoRows` (label over value in the side column, side by side when
  stacked under the page). `AppRow.selected` is the
  result a side pane shows (fg at `selected`, as pressed); `held` draws the same while its menu
  is open. `menuAsked(x, y)` comes from a right click or the Menu key (at its lower left); a
  row's `line` replaces the summary (a version line on Installed).
- `AppButton` is the one place a row's `state` meets `store.job`: Install, Open (only with a
  `desktop`), busy while the job lists the app and hasn't ended, `stageLine` for the caller's
  summary line, blocked while `store.online` is false. Unavailable rows show no button.
  `failure` is the failed job's `error.msg` for an app it lists. A cancel, the Cancel button's
  or a dismissed password prompt (core ends both `canceled`), is never a failure: the button
  just turns back to Install and nothing is said. `note` is the stage line, else the failure:
  every caller shows it in place of its own line (a row's or card's summary, the header's
  caption right under the button, wrapping at `noteMost`), a failure in the danger tone, as a
  file job's row does (`subTone`). Over brand art that tone is the art's ink
  (`BrandArt.dangerInk`): red doesn't read on every brand colour. The message already says
  whether the system is unchanged, so nothing adds that a second time.
- `FailureDetails` is the "Details" link after a failure (a row's summary, the header's caption,
  a settings row's `subTrail`): a sheet with the step's last lines (`error.lines`), at their end.
- `ScriptFiles`: an AUR package's build files read-only (`ReadText` in the code font), in a
  capped scroll box, with the pinned commit under them.
- `AurUpdates` is the plan sheet's "From the AUR" part: `AurCheck` (a round check with a name, versions
  and a mark; also the line over them all, `partly` when some are chosen) and one `AurUpdateLine`
  per update, whose "What changed" holds `ScriptChanges`, made only while open. It is controlled:
  `picked(bases)` asks, the sheet's `chosen` stays the truth. `ScriptChanges` lists the diff's lines
  as plain text, one delegate a line, in a capped list that takes Tab and the arrow and Page keys
  only when it scrolls, and is disabled when it doesn't, so a wheel over it reaches the sheet.
  `AurRevision` (in `PlanFlow`) asks for the plan of a changed choice. `UpdateProgress` is a running
  Update all on Installed. `AurPills` are the same marks on an Installed row, through `AppRow.trail` (after the version line,
  hidden while the button has something to say there).
- The Store's icons are the shell's `AppIcon` by `source`, a missing one showing the row's glyph.
- Words over art take the theme's ink that stands out on the brand colour (`bgAlt` when the
  card has none). Screenshots come through `store.shot`. `ShotPicture` is the one shot picture
  (cards and the strip): the shot's BlurHash, decoded at once at 32 px on the long side and
  stretched, and its `ground` colour under it, until the shot is decoded; then the shot fades in
  on `FADE` while the hash and ground fade out, never staying under it. Shots often have
  transparent shadow margins, and the hash (transparent counts as black) fills them dark, so a
  hash left under a landed shot reads as a box wider than the picture.

## Keypad keys (calculator)

- `PadKey` is one key of a Keypad, sized by its grid: it fills whatever box it is given, and its
  label shrinks (`Text.Fit`, down to `caption`) rather than leave a small key (keys get to about
  `padKeyLeast` tall in the smallest window). `secondLine` keeps the Second function's line even when this key has none, so
  labels line up across a row of keys that do.
- Fills follow the Tiles look: function and operator keys share one ramp, digits a stronger one,
  pressed and `lit` the same fill drawn at once; `=` is accent, a `locked` Shift a faint accent
  that hover and press don't change. `lit` (the key's character typed) never sinks: keys are
  typed hundreds of times, so only the fill shows it.
- The press sinks on `PRESS` (Nudge) only while the pointer or finger is still on the key:
  sliding off lifts it and a release there does nothing. Reduce motion keeps the fill, not the
  sink.
- `held` is a long press, only on a key with a Second function, after the platform's
  press-and-hold time (the same as every other `TapHandler` long press here); then no
  `activated` follows. A key without one taps however long it is held.
- The display's parts (`parts/calculator`): `ExpressionLine` is the input, right-aligned, wrapping
  to `mostLines` with `wraps` and otherwise one line scrolled to the caret (never by a drag: a drag
  selects). `ResultLine` shrinks its `lead` (`Text.Fit`, down to `headline`); a lead still too
  wide there is drawn as the owner's `abridged` form (the calculator's scientific form, sized by
  `digitRoom`, the digits that fit at `headline`), and a lead with none goes onto a second line.
  `other` (the second form, "x ≈") shows only beside a whole lead that would still fit at
  `display` size, and the tip shows `full` once either gave way.
- `EchoLine` is the Echo line's box and look (`ink`, `family`, `pixelSize`) for the `MathView`
  the app puts in it: a design part can't import the `Mars.Calculator` plugin.
  `DisplayChip` is a quiet caption button (angle, format, M).
- `HistoryRow` is a history line: its day heading when `startsDay`, the expression (secondary,
  elided with a tip) over the result, right-aligned; `arriving` grows it in with `Arrive`.
  `picked(withExpression)` is true on a Shift+click (`ListRow.clickModifiers`). `WordRow` is a
  suggestion or browse row: `title`, a secondary `sub` and a `caption` at the end.
- Variables and matrices: `VariableChip` is a Variable in the strip (resting `fill`, `selected`
  on hover), its name italic like a symbol, a matrix one with `MatrixDots` (at most 4 × 4 dots
  between bars) and its size instead of a value. `MatrixView` draws a grid between square
  `MatrixBracket`s, cells right-aligned in tabular figures. `MatrixResult` is the result line's
  form for a matrix: at least the `ResultLine`'s height (`least`), growing with the rows (a
  matrix isn't shrunk to fit: its entries stay readable), scrolling sideways when wider, with
  "Save as" before it once landed; it settles like `ResultLine`. `LetterChoice` is one letter of
  the →x… popover (accent with a dot when `taken`: choosing it replaces that Variable).
  `MatrixCellField` is one cell of the grid sheet, with `caretAtStart`/`caretAtEnd` for leaving
  it by the side arrows.
- `TouchSwipe` (drag/) is a stroke that acts once, not a thing that follows the finger: a
  touchscreen stroke `reach` px sideways emits `swiped(direction)`; drifting `drift` px up or down
  first ends it. Mouse and touchpad never trigger it.

## Gauges, split bars, sortable columns

Made for Settings > Activity; any page showing levels or a table of rows can opt in.
- `RingGauge` is a `FillRing` (an `Arc` level with its number inside) and three lines beside it.
  The ring turns orange above `hotAbove`. Its first value jumps, later ones glide, so nothing
  fills from zero when a page opens.
- `LevelHistory`: a caption line (caption left, `readout` right, set by the page) over a
  `LevelTrace` of `levels` on a fixed 0 to 1 scale, newest at the right edge, `span` samples
  across the width, so a short history starts part-way. It doesn't glide between samples: a new
  one shifts it. Hovering gives `hoveredIndex` (-1 off the trace or left of the first sample);
  the crosshair and dot sit on that sample by plain bindings and fade on `stateMs`. The pointer
  never repaints the curve: `LevelTrace` works out the sample on its own signal.
- `LeaderRow`: a `ListRow` 28 px tall naming who leads a measure: label left, a small icon or
  glyph, the name (elided) and its amount right. No name shows a quiet "—" at the same height.
  It overhangs its column by its `padX` so the words line up with the column's edges.
- `NamedValue`: a "sub" name left and its value right in fg, tabular, elided first.
- `SplitBar`: parts (`name`, `value`, `text`, `look`: strong, medium, light, hatched, plain) laid
  side by side by share, with a legend that lists every part, also those at 0. Edges glide on
  `GLIDE` when the values change; a part at 0 keeps its delegate at zero width. `Hatch` is a Canvas drawn at the part's
  target width and clipped by the gliding part, so it repaints only when the target, size or
  colours change; it rounds its own ends, so a hatched last part keeps the bar's corners.
- `ShareBar`: a label, its percent and an accent `LevelBar` gliding on `GLIDE`.
- `SpaceBar`: how full a disk is, with the part that can go marked at the end of what is used; `low`
  turns it red. `SpaceHero` puts the free space above it and one line under it, whose square
  (`keyed`) has the marked part's colour. `DriveSplit` is a drive's partitions side by side by size,
  each wide enough for its name; `used` fills a part from the left.
- `LevelBar`: a level as a bar, or as `steps`. `mark` (0 to 1, -1 for none) is a line across it that the
  level is read against, cut out of the bar so it shows on the filled part too.
- `ProgressLine`: the thin accent bar of something still arriving, a `LevelBar` that glides on
  `GLIDE` and starts where it is when made. `RingButton`: a small tappable `ProgressRing`,
  gone with the ring at progress -1.
- `ColumnCells` is a row's right-aligned number columns (fixed `cellWidth`, an optional
  caption under a number) and an end slot for a switch or button. Rows put it in their `trail`;
  `SortHeads` uses the same component for its labels, so header and rows line up. A row without
  a detail chevron (a nested child row) sets `chevronRoom`. `SortHeads` sticks to the top of
  the Flickable it is given (`within`) by a Translate, over the rows that pass under it; a
  second press on the sorted column is the caller's to undo. `busy` puts a spinner over the end
  control (made inert) or, with none, at the row's end.
- `Grow.feel` is the spring it opens and closes on (default `GLIDE`), the same both ways: two
  springs under a chevron turning on `FIT` read as two speeds. A close never shows an
  overshoot, since the height stops at 0. `SettingsRow.growFeel` passes it to the row's detail;
  Activity rows and groups use `FIT`. `SettingsRow.fadeTrail: false` makes `faded` dim only the
  lead, words and chevron, so a switch in the trail stays at full strength.
- `FoldHeader`: a section header that folds what follows it (the caller's `Grow`); its chevron
  turns on `FIT`. Hover brightens its words and chevron, with no ground: a tinted bar touching
  the card under it reads as a separate card.
- `Resorted`: a Translate for a repeated row that glides (`GLIDE`) from its old place when its
  model index changes. A move caused by a size change above it (a `Grow`) doesn't glide.

## The planet (parts/welcome)

- `Planet` is the Welcome's globe: a shader over the whole card, the dome rising from below
  (`planetDomeShare` of the width as its radius). The two maps load only while `live` (and
  while it fades out), from the folder the owner gives. It turns westward once per
  `planetTurnMs` on a `UniformAnimator`, only while on screen and Reduce motion is off.
  A drag on the dome turns it 1:1 (the angle is the drag over the radius); letting go carries the
  hand's speed of the last `planetSpeedMs`, capped at `planetFastestTurn`, and `COAST` slows it
  to rest. `turn` (the animator's) and `spin` (the hand's) add up in the shader, so neither
  ever reads the other. `turning: false` keeps it still while live (the installer on a
  software renderer); a drag still turns it.
- `PlanetFact` is the "Did you know?" line beside the planet, in the Welcome and the installer's
  first screen; the installer passes its own `heading` from its words file.

## Turning dictation on (parts/dictation)

`DictationState` is what the Dictation window's turn-on page and the Welcome's dictation row
say and do over `dictate.setup`: the words for each state, the one button's text (Turn on,
Stop, Try again) and `act()`. Both show the same thing in their own frame (an `EmptyState`, an
`OptionalRow`); why it can't run here is the core's `message`. A refused turn-on shows the core's words until
the state moves.

## Turning Secure Boot on (parts/secureboot)

`SecureBootState` is what Settings > Secure Boot's row and the Welcome's row say and do
over `secureboot`: the words for each state (the only copy of them: core's welcome row has no
`detail` for Secure Boot), the numbered steps under them while it is off (how to clear the keys
in the firmware) or switched off (where to turn it on), the one button's text (Restart to
firmware settings, Turn on, Try again, Restart) and `act(button)`. It also hands out the row's
pieces, so both surfaces show the one copy: `below` (the steps in a `RowNote`, or null) and
`trail` (the button, or null); each row sets its own `busy` from `enrolling` (SettingsRow's and
OptionalRow's spinner). Where the firmware can't be asked to open its settings
(`firmware_setup` false) there is no restart button there, and the first step says to press the
firmware's key while the computer starts. Both restarts go through `RestartAsk` (below); the
owner hands over the `Menu` its surface has. A failed
turn-on shows the core's `message`, a failed read its `unavailable` (with no steps and no button
while it doesn't apply). Pending with a `message` offers no Restart. Pending, switched off or
on with `unfinished` (the helper's status: the keys are in but a boot file isn't signed or
listed for re-signing, so restarting might not start) says files still need signing (or shows
the failure's `message`) and offers Try again, which sends `secureboot.enroll` to finish it,
and no steps. With `sbctl` false (keys in, sbctl removed) it says updates won't be signed until
sbctl is installed again, with no button and no steps. On with `fwupd_unsigned` (only fwupd's
loader is left to sign: restarting is safe, firmware updates that install at a restart aren't)
says firmware updates need one more step and offers Finish, or Try again once a try failed;
before it is on that waits. A failure to sign it (`fwupd_message`) is a plain note under the
row, where the steps aren't, never the red failure words, so pending still reads Restart to
finish with its Restart. A refusal only the reply
carries (another session acting, one already running, no answer) and a restart that didn't
start show the reply until the state moves.

## Saying it is quiet (parts/notify)

- `QuietTold` puts the `notify` topic's quiet time into words: `why` (the first hold that isn't Do Not
  Disturb, which has its own switch in both places), `waitingWords`, `missedWords`.
- `QuietNow` is that as a row with "Turn Off for Now". It keeps its last words while it folds away. The
  owner sends the command (`liftAsked`).

## Asking to restart (parts/session)

`RestartAsk` is the one way a surface restarts the computer: `ask(from)` puts "Restart now? Save
your work first." under `from` (`menu.confirm`, the owner's `Menu`) and sends `session.reboot`;
`askIntoFirmwareSettings(from)` asks "Restart into the firmware settings?" and sends
`session.reboot_firmware`. Both answer once systemctl accepted the restart; a refusal comes back
as `failed(problem)` (core's words), which the owner shows where it shows its other failures.
Update History's undo row, Secure Boot and the Store's firmware restart line use it. The session
sheet's Restart and Update History's Undo and Restart don't: the sheet is the choice, and the
undo's own dialog already asked.

## App icons (glyphs/AppIcon)

`AppIcon` is every app's icon, in one squircle, by `name`, `names` (the first the theme has) or
`source` (a file). `Icon` is only for symbolic icons in one color. An icon nobody has is `missing`
and shows `glyph` (the apps glyph when none) on the same tile; while one loads, the tile alone.
`ThemeIcon` is any other theme icon (a notification's `dialog-warning`), drawn as it is. Most are
one finished picture; Mars's own (`com.marslinux.*`) and every one in Tinted are drawn by `AppIconInk` from the inks' amounts, so a theme change only moves uniforms (`Tokens.appIcon*`).
How an icon is fitted: src/design/CONTEXT.md, "App icons".

## The dock's parts (parts/dock)

`DockIcon` is an app's icon in the dock: it sinks to `PRESS_SCALE` on `PRESS` and comes back on
`SNAP`, and draws its window marks (`DockMarks`) under it, outside its
own box. `DockEdgeLight` is the light on the slab's edge by the pointed
icon. `DockIcon.flash(address)` passes a light over the icon once (`DockFlash`, on
`SWEEP`), which lands in that window's mark (`DockMarkLight`). Both are made for the flash and gone
after it, so an icon at rest holds only empty `Loader`s, one of its own and one per mark; with Reduce motion the light only
glows around the icon and in the mark. `DockPicture` is one window in the popup: a live picture (or the app icon while there is
no frame), the accent ring for the focused window, the close button on hover, and the title.

## The window switcher's parts (parts/switcher)

`WindowPicture` is one window: live while its capture has frames, else its `WindowStill` (a small
copy of one frame, `taken` once it holds one), else a card with the app's icon. `WindowTitle` is the
app's icon and the window's title, with "Minimized" where it applies. `SwitcherIcon` is an app's icon
in the Dock design: the picked one swells from its foot and its neighbours lean away; `resting` is
how it stands in the dock. `OrbitedWindow` flies on the ellipse `OrbitRing` draws, or sits in its
middle when picked. `PictureTile` is a picture over its title in the Pictures design.
`SwitcherShade` dims the screen behind.
How they are put together: qml/switcher/CONTEXT.md.
