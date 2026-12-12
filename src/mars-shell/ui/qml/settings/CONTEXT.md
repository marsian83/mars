# qml/settings

The Settings app (`mars-ui --app settings`; core side: modules/theme/CONTEXT.md, INTERFACE.md 3.1a). Each page sits in the folder of its sidebar heading (`look/`, `devices/`, `system/`, `learn/`).
Facts the code can't show:

- Every page is a `SettingsPage` (design/CONTEXT.md): width, the room at the bottom (and above
  the Save bar), the error banner and `run()` are its, not the page's. A page's own state or call
  goes through `run()` (`launch()` for `spawn.*`), and a part a page hands it to takes it as
  `run` (PresetRows, WallpaperSection, YoursBody). Rows that share a verb (Camera's `camera.set`,
  Activity's `activity.feature`) name their own thing through `runFor`, so one row's failure
  isn't dropped by another's call. Calls left elsewhere: the wallpaper catalogs are a
  `CoreReplies` (their failure shows in the grid, not the banner), Commands' copy (logged) and
  Fingerprint's `enrol` (a failed start shows in the adding view, devices/CONTEXT.md).
- A Switch or PillRow that sends a command does it in `act`, with `done` as `run()`'s reply, so a
  refused change shows the saved value again; a question before it is the Switch's `asks`.
  Any other pick that shows as chosen until the topic has it is a `HeldPick`; a call with no
  chosen value (a file chooser, a preview, a wallpaper being tried) is an `InFlight`.
- A section's page is made the first time it is shown and kept until the window closes, so a
  theme being tried keeps its page (and the Save bar) while another section shows.
- The window opens on the page named by the `settings.page` topic (`{page, opens}`, set by every
  `settings.open`) and follows it while open, so "open on Activity" works for a window that
  doesn't exist yet and for one that does. An unknown key is ignored. A topic, not an event: the
  window isn't subscribed yet when core starts it, and events are not replayed. Only an `opens`
  unlike the last one seen moves the window: the topic also changes when core restarts (stale,
  then a fresh core's empty snapshot), and that must not take the user back to an old page. Core
  counts `opens` from 0 again when it restarts, so the last one seen is kept with the core
  session it came from (`Core.session`, new with each core) and forgotten with it. Not
  `Topic.ready`: it only drops after the link has been down a second, and a core restart can be
  quicker.
- Apps' "Default apps" follows the `handlers.defaults` topic, so a default an app sets for
  itself shows while the page is open, with no notice (owner's choice); rows in core's order, the page only names the roles it
  knows, made by index so a republish doesn't remake a row mid-pick. A pick holds in a
  `HeldPick` until the topic has it; each role's failure is its own `runFor` thing. The pick
  menu shows each app's icon (SettingsRow pick options' fourth item). A role's app shows even
  when it isn't among the choices (a chosen terminal that is NoDisplay); one with `installed: false` reads "Not installed"; no
  app and no choices is "None installed", disabled. A role whose other types open elsewhere (`elsewhere`) says
  "Some images open in X" (one app) or "… in other apps", and its menu ends with "Use X for all
  images": `handlers.set_role` with the current app, held (a second `HeldPick`, on "`elsewhere`
  is empty") until the topic shows no other app or the call fails, so the line never flashes back.
- A section with `needs` (a state topic, as in its first index.json entry) is in the sidebar
  only while that topic's `listed` is true (`needsMet`) or it is the page shown. The sidebar
  makes a row for every section and hides the unlisted ones (`listed`), so a section coming or
  going never rebuilds the list or loses its scroll.
- "Finish setting up" with its count sits above the sections while the `welcome` state's stage is
  `after` and rows are left (a machine set up before the Welcome is `finished` and shows none).
  It is not a page: it asks core `welcome.open`, which opens the Welcome's one page in the shell.
- `settings.page` may carry `row`, a row's or header's title as shown (`SettingsPage.reveal`).
  Each tick after layout it looks for the first visible item with that title; found, it scrolls
  there and flashes it once, then keeps it in view while the content's height still changes
  (topic data arriving above it) until the height holds for a few ticks. Not found once the
  height holds (hidden or conditional row), it scrolls to the nearest visible group holding a
  hidden one, else the page top, and stops. A scroll, wheel or click, or the page hiding, stops
  it. The sidebar's search (`ListSearch`; Ctrl+F) asks `settings.search`
  on each key (`NewestCall`) and lists the results in place of the sections; Enter opens the
  selected one, opening its `row` (null for a page's own result). Arrows and Ctrl+J/K/N/P move;
  Tab leaves the field. Every row and header title a page shows must
  be in `index.json` (core's search and the launcher read it; `tools/settingsindex.py` checks
  it): a new row means a new entry, with the words people would type for it.
- Shortcuts lists `hypr.bindings` (hypr/CONTEXT.md, "Bindings"), read once when the page is made.
  Search filters by every word in the description or the key names; every row stays made and only
  hides, so typing never remakes the list. Escape clears a search first.
  A row opens into its demo (below), one row at a time (`RowAccordion`, shared with Sounds);
  opening scrolls the row and its demo into view, allowing for a row above that is closing at the
  same moment.
- Shortcut editing: core's reply is the one source. No topic: the page asks once and takes
  `groups` from every acting reply (`set_aside` and `problem` go in the banner). A reply that
  keeps the same rows only refreshes each row's `binding` (by `id`, else group + description),
  so an open row and its demo stay; the lists are remade only when rows come or go. Search
  matches rows and group headers alike on that live binding (`SearchedGroups.current`). Added
  shortcuts are pulled out of core's groups into "Your shortcuts" at the page end.
- Core names the key and decides if it may be bound (`hypr.shortcut_name`), so a refusal is the
  row's red sub line and the recorder stays on: the next keys are the user's next try. Edits call
  Core themselves, not `run()`: a `bad_request` is a refusal that belongs under the row, a
  `failed` one means the file was written but Hyprland didn't apply it. One recorder records at
  a time (`recordingKey`); the inhibitor under it is one per window, the host's (`KeyGrab`), so
  the dialog's recorder and a row's can't clash. A refusal goes when recording stops; only the
  newest key press's answer counts. Any row action ends a recording first and the row buttons
  are off while an edit is in flight, so no name answer can land during an edit. The add dialog lists `handlers.all`, not `startup.apps`,
  which leaves out apps already opening at login; both dialogs pick from `AppPickList`.
- Commands lists `settings.commands` (modules/CONTEXT.md, "settings": a script or alias is listed
  by a `learn:` tag beside it). Same page as Shortcuts (`SearchedGroups`: search, error line,
  groups, one open row); a row opens into its usages (`CommandUsage`), each with a copy button
  (`clipboard.copy`), under "Runs …" when the row is an alias.

- A pick applies to the whole system at once through core's trial (`theme.try`,
  `wallpaper.try`, `wallpaper.strength`/`follow` with `try: true`); `theme.trying` is on while a
  tried choice is in effect, and the Save bar shows then. Save is `settings.save`; Cancel and
  Escape are `settings.revert`. Closing the window needs nothing: core reverts when the
  process exits. Going to another page reverts too (`SettingsApp.open`): the rest of the shell
  shows only what is saved, and another page's own trial would share the one Save bar.
- The preview stays pinned at the top (about `previewShare` of the window) while the schemes and
  wallpapers scroll under it. It is the shell's own parts on a scene the size of this window's
  output: the wallpaper file, an editor, terminal and inbox window laid out as a desk,
  `BarFace`, and `MediaCard`, `WifiCard` or a toast `NoteCard` hung where the
  live panel hangs (centred under its bar module, as `Popover.hang`; toasts at the top corner on the logo's side, as `Toasts`).
  They read `Theme` and live topics, so they look as the shell does; the scene is disabled, so
  nothing in it reaches a module or sends a command. A card's topics are followed only while
  its panel shows in the preview.
- The compare: while a choice is tried, the "Saved" side is the same scene drawn live in the
  saved look (`SavedLook`, src/design/CONTEXT.md) from `theme.saved` and `wallpaper.saved`, same
  View, Panel and camera, so both sides line up through every reframing. Its engine lives only
  while the preview is on screen (another page drops it; ~60 MB while drawn). A try is sent at once.
- The desk's windows tile as Hyprland would: gaps and border from `hyprGapsIn`, `hyprGapsOut`,
  `hyprBorder`, `hyprRounding`. The gaps follow the `windows` topic's `spacing` (Hyprland's own
  values, so Settings > Windows reaches the preview); the other two are looknfeel.lua's values.
- Layout: the preview sits flush with the column's left edge with the title and the View and
  Panel lists beside it; when the window is too narrow for two lists beside it, the title, the
  switches and then the preview stack, still on the column's left edge. Each of View and Panel is
  one `ListOrSegmented`: a list beside the preview, a `Segmented` strip when stacked. The title is the page's own (`title`, `glyph` from the section list), drawn by
  the preview section since the page is `titled: false`.
- Wallpaper rows live in a ListModel that each page is appended to (cleared on a tab or
  collection change); a JS array model would remake every tile per page, which stalled the
  coast and made it leap. A row holds only the picture's URL; its tile reads the picture from the
  grid's `rows`, a copy of `pictures` taken right after the model is cleared (so a new
  `pictures` never reaches a tile about to go), and the thumbnail from the grid's
  `CoreReplies` by URL, so a reply rebinds tiles and never remakes a row. Thumbnails are
  `wallpaper.thumb` files (sent only the picture's URL; core finds its sha and decides where
  the thumbnail comes from), asked for by each
  tile's `AskWhenNear` once it comes within
  `wallpaperSeenAhead` of view (design/calls/CONTEXT.md: retries, reconnect, a lost file);
  the page asks for more through ScrollBox's `reach`/`endReached`. A catalog lost to
  `disconnected` is not shown as an error, and on reconnect the catalogs are fetched again.
  Core deletes a thumbnail unused for 7 days, or the least recently used past 10 MB, while
  Settings keeps its path: that is the lost file a tile asks for once more.
- Favourites are kept by core per scheme as picture URLs only. A toggle shows at once and is
  undone if core refuses; core publishes the list before it replies, so the reply ends the
  override either way.
- What is made for which scheme, and whether a pick is recoloured, are core's: each picture row
  carries `origin` and `made_for`, a tile shows recoloured as the `wallpaper` topic's
  `recolours` says for its kind, and a pick sends only the picture (core decides the recolour).
  The colours the preview and the tiles are recoloured to are the `theme` topic's `palette`.
- Every failed call shows its message in one line pinned under the preview, so it is in view
  wherever the pick was made; a core without a command answers `unknown`, which shows too.
- There is no current-wallpaper card: the preview shows it. Follow stays as saved.
  Strength is the placed picture's: only the Yours editor has a slider, and a tile or a scheme
  pick sends none, so core places it at its default. That default is the `wallpaper` topic's
  `default_strength`: the tiles draw at it and the slider starts at it for each picture.

## Apps

- Theme apps is here, not on Theme: everything on Theme is tried and then saved, and this
  switch saves at once (`apps.theme_apps`). The browsers and terminals don't go by it.
- The browser switches sit under "Browsers": they theme the Firefox family (Zen, Firefox,
  LibreWolf, Floorp, Waterfox), whichever is the default; Chrome and its kin follow only GTK.
- A switch saves and applies at once (`apps.browser`), as Sounds' picks do; no trial, no Save bar.
  The switch holds the flip until the topic has it (`HeldPick`).
- Translucent is Zen's alone (the others' windows stay solid), and its words say the window
  changes fully only at Zen's next start: Zen makes its see-through window when it starts; its
  colours follow at once.
- Websites and its per-site rows come from core's list (`apps.browser.sites`); the page names no
  site. A site row keeps its own switch while Websites is off, so turning Websites back on
  restores each site as it was. The rows are made by index, so a topic update during a toggle
  doesn't remake the switch.
- Open at login (`OpenAtLoginGroup`, core `startup`, INTERFACE 3.1o2) follows the topic
  `startup.entries`, so an app that adds itself shows while the page is open, and so does each
  of the page's own changes; it never asks for the list itself. Rows by index; a row's
  switch and Remove are its own `runFor` thing. Remove shows only for core's `removable`. Its
  dialog (`AddStartupAppDialog`) lists `startup.apps` fresh on each open and calls core itself,
  showing a failure in its own line. Mars's own daemons are not listed here: "Mars services"
  opens Activity (`settings.open`), which switches them.

## Terminal

- A prompt row is tried as a scheme is (`terminal.prompt` with `try: true`), so the Save bar
  shows and Cancel or closing puts the saved one back; mars-theme writes the pick where
  Mars's zshrc reads it, so only terminals opened afterwards show it. The Save bar, Save and Cancel
  are SettingsApp's (`theme.trying`, any page), sent through the page in view so a failure
  shows in its banner. One prompt is tried at a time: a pick while one is out is ignored.
- The preview is the page's `head`, so it stays put while the list scrolls, as Theme's does.
- Laid out as Fonts is: rows of name + sample. A row shows only the theme's final prompt (from
  the prompt's `last` line); the whole recorded session shows once, in the preview above the
  list, for the pick. The preview is a fixed `promptPreviewRows` tall and shows a recording's
  last rows, as a terminal scrolls, so picking never moves the list (reserving the tallest
  recording's 13 rows left most themes floating in empty space). The pick is the chosen ring
  around its row's preview (`CardFace`, as every `ChoiceCard` shows its own), not the
  row tick: next to a picture the tick read as detached from it. Both draw at a fixed text size (`promptPreviewPixels`, `promptRowPixels`), not
  fitted to the width, so they read like the terminal itself.
- The previews are `theme/prompts/prompts.json`, recorded from real terminals by
  `theme/prompts/record`; the page draws whatever it lists. A cell's colours are palette slots
  (`terminal_0`..`15`, `terminal_fg`/`bg`/`cursor`/`suggestion` in colors.css), painted with
  the live theme, so a tried scheme shows in them too.
- `TerminalPicture` draws the cells on a grid of the coding font's cell, so runs in other fonts can't drift. A run with a recorded `face` uses the coding font when it
  has every glyph and that face otherwise: Ghostty's own fallback, where `JetBrains Mono` is
  the font built into Ghostty, shipped here as `ui/fonts/PromptSymbols-*.ttf` (only those
  glyphs). A colour emoji takes two cells; the recordings hold no other wide characters.

## Windows

- Layout leads the page: `LayoutChoices` (Tiling, Scrolling, Floating) and one nested row with
  the chosen layout's option, from the topic's `layout`. Floating's sub line says when
  `layout.float_installed` is false, but its switch stays on: snapping is Hyprland's own. The
  Scrolling line names the width-cycle keys as `hypr.bindings` lists `window.cycle-width`, asked
  once when the page is made, so a rebound key reads right; nothing is named when it is off.
- Every choice saves and applies at once (`windows.set`), as Apps' do. Throw windows is
  disabled, its sub text saying so, while the topic's `throw.installed` is false (the plugin
  failed to build or load). Spacing's pills name no
  pixels and the carry's pills no seconds: both are window-choices.lua's.
- While Throw windows is on and installed, a nested row picks how far a throw carries, and
  `ThrowDemo` plays under it: one window thrown every few seconds, carried by core's
  `throw.carry_seconds` (what Hyprland has, not a copy of the Lua's table); a new pick fades the
  throw on screen and plays it again with the new carry. Off, the row and the demo are gone, not
  hidden.

- Glass: Custom's nested sliders send on settle and show as Throw's carry row does; any of
  them makes core call the choice Custom. Always solid's rows and "Add app…"'s menu show the
  names core gives (`solid_apps`, and `windows.open_apps` asked on each click: Settings is a
  `ctl` client, so no `ui.shown` can gate a live list in the topic). The menu shows no icons.

## Bar & Panels

- Every pick saves and applies at once (`bar.set`), as Windows' do.
- Shape (`bar.set {shape}`) is picked as Material's looks are (`BarShapeChoices`); its bars wear the
  material in effect (the panels' numbers, the windows' blur, ground 1 while the bar is solid).
- Material is the panels' glass (`windows.set` `panel_glass`/`panel_*`; core's `windows.panel_glass`),
  Windows' `GlassRow` led by Follow windows (the windows' glass in effect), its samples in the chosen shape. Its
  sliders are Windows' Custom rows without Blur (panels and preset samples take the windows' blur),
  Opacity starting at core's `least_ground`. Solid bar (`bar.set {solid}`) hides while it is Solid.
- Items are moved on the bar drawn at the top of the page (`BarPlacesEditor`): the bar itself
  (`bar/BarPlaces`, the part the live bar is made of, in the topic's shape and solid, gliding
  between them as the live bar does) over the top of the wallpaper (screen aspect,
  in a `RoundedLayer` `barPreviewRows` bar heights tall). It is laid out as wide as the screen's
  bar and scaled down as one `PreviewStage` to fit the card, so the room between the places shows as it
  does on the bar, with the wallpaper at the same scale. It is never scaled below
  `barPreviewLeastFit`: on a wider screen it is laid out narrower than the bar instead, and below
  that only when the pieces would not fit. The layer covers the whole band, so a lifted piece's
  shadow is not cut at the bar's edge. Each piece is a `BarPiece`: a `CarryChip` around the real
  item (`BarItems.of`), inert, so the drawing shows what the bar shows. An item that is not
  showing right now (nothing playing, no recording) is drawn as its dim stand-in
  (`bar/BarStandIns`) so it can still be moved.
  The piece hands the item's `BarLayout.extraBefore` and `fill` on to the layout, which sees only
  the piece.
- The screen is the item's own (`Screen`, attached). `Window.window as Window` is null in an app
  window (a plain `QQuickWindow`), which left the workspaces without a screen to follow.
- The rules are core's (bar places, item runs): the page never makes `places`. A drag or an arrow
  key works out only what was asked (`BarMoves`: the logo's end, the strip's place or the two item
  runs) and sends it with `bar.set` when it differs from the topic (a neighbour crossed, a
  threshold passed), never per pixel. What was asked is compared with what the bar will show once
  the calls in flight land (`expected`), so a step back or an Escape before core answers is still
  sent, and key repeat steps on from the last step. A change core refused is not asked again until
  another one is. The logo's end, the strip's place and an item's side of the strip change one
  `controlGap` past their line, so a pointer resting on a line does not flip them. Escape puts back
  only the choice the carried piece changes. A piece is lifted once the pointer has moved
  `Carry`'s threshold, so a click lifts nothing, and the stage keeps its scale while one is
  carried. When `places` arrive during a carry the pointer's place is worked out again. Pieces go
  where core's `places` put them (`BarLayout`), and the live bar moves with the drag. The carried
  piece is the layout's too: `hold(key, x)` draws it at the pointer while its slot stays laid out
  (the `LandingSlot`), `letGo(key, speed)` sends it home on `landFeel` (kept if `places` change before it is home), and `settled(key)` ends
  its place above the others. Reset is `bar.reset_places`, enabled while the topic's `moved`.
  Pieces are in visual order (Tab follows the bar), and a move never remakes one.
- A carried item passes a neighbour when its leading edge crosses the neighbour's centre (its
  right edge going right, its left edge going left), so a wide item held at the bar's inset still
  gets past a narrow last one. Its run, with the strip in the middle, is the side of the strip its
  centre is on.
- The carried piece is held 1:1 within its limits (not past the logo; an item not past a strip at
  an end) and resists past them (`Tokens.resisted`). With the strip at an end the two runs keep
  their boundary: a piece dropped on it stays in the run it came from.
- `lift(id)`, `carry(centre)` (stage coordinates), `drop()`, `cancel()` and `step(id, way)` are
  the editor's whole interface, used by pointer and keys alike, so a rig can drive it.

## Activity

Its notes are in `system/activity/CONTEXT.md`.

## Play (the game page)

- Every switch saves and applies at once (`gamemode.set`), as Apps' do; the
  switch follows the `gamemode` topic, and a refused call shows in the error line.
- Upscale and Performance overlay are disabled, with their sub text swapped for the missing tool's
  name, when the topic's `upscaler_installed` / `overlay_installed` is false. Render scale is a
  nested row of three pills (0.5, 0.67, 0.77) shown only while Upscale is on.
- Upscale and the overlay only reach games whose Steam launch options are `mars-game %command%`;
  "Use for every game" sets that for all installed games (`gamemode.launch_options`), hidden when
  the topic's `steam` is null. Steam must close for it, so the switch asks first in a
  `ConfirmDialog` (`Switch.asks`, `askWithAnswer`) and springs back on Cancel, Escape or a press
  outside; after that the flip holds until the topic has it. The page calls `gamemode.recount` on open, as
  games installed since then have no launch options yet.
- Its sidebar name is "Play", under the "System" heading after Activity.

## About

`about.read` (modules/about/CONTEXT.md) is asked each time the page is made and on reconnect;
no topic, nothing polled. The hero (`AboutHero`) is the bar's Mars mark, the OS name and the
dotfiles commit (os-release's version when there is no repo). Memory is shown in GiB as "GB"
(installed memory is sold that way), storage in decimal GB as disks are. Copy puts every shown
line, "Label: value", on the clipboard (`clipboard.copy`, logged as Commands' copy is).

## Users

- Everything is core's `users/all` (modules/users/CONTEXT.md) and applies at once; core refuses
  removing yourself or the last administrator, and the banner shows why.
- The two dialogs (Change password, Add someone) call core themselves and show a failure in
  their own line, not the page banner: the banner sits behind the dialog's scrim, and a wrong
  password clears and refocuses its field. The passwords live only in the fields until sent,
  and are cleared when the dialog closes.
- Your picture's file keeps its path when it changes (accounts-daemon's copy), so after a pick
  the page adds a round number to the URL to load it again.
- A suggested user name is the first word of the full name, until the user name is typed in.

## Sounds

- A theme or pick applies and saves at once through core (`sounds.theme`, `sounds.pick`); no trial
  and no Save bar. A dev core answers `denied`, which shows in the error line.
- Rows, their titles and sections come from `sounds.catalog`'s events (`label`, `kind`): "alert"
  rows under Alerts, "typing" under Typing. Key and click packs (catalog themes whose only
  events are typing ones) are no theme cards; they are offered only in the Keys and Clicks rows.
- An event with `follows_theme` false (Login, Keys, Clicks) offers no "Default"; its "None" is
  the unset pick.
- "Default" names and plays what following the theme gives, from `sounds.defaults`
  (INTERFACE.md 3.1c); without it, that choice has no name and no play button.
- One preview is followed at a time (`playing`, event and id): every play button for that sound
  spins until core answers, and a newer preview takes over (core plays only the latest).
- The system sounds' two volumes (Notifications, System) live in the Sound panel, not here.

## Fonts

- A pick applies and saves at once through core (`fonts.set`, `fonts.choose`), as Sounds' do; a dev
  core answers `denied`. The header spins when `fonts.busy` is that kind and the pick came from
  elsewhere. One call per kind at a time: a pick or a file choice while one is out is ignored.
- Text size is a `SliderRow` over the indexes of `fonts.size.steps` (the stops aren't evenly
  spaced): `fonts.size.preview` while it rests mid-drag, `fonts.size` on release, saved at once.
- A row (`FontRow`) loads its catalog `preview` URL with `FontLoader` straight from the network
  into the Settings process's memory (no disk cache is set, nothing is written), only once the row
  comes within `fontSeenAhead` of view (`NearView`). Settings exits when its window closes, so the fonts go with
  it. This is the one place the UI fetches from the network: the bytes are only for display, and a
  fetch in core would have to write a file to hand them over.
- `Tokens.fontText` / `fontMono` follow the `fonts` topic; an applied `file` is loaded with a
  `FontLoader` because a font installed after the process started is unknown to Qt's fontconfig
  snapshot. Icon glyphs use `Tokens.fontGlyph`, which never follows the topic: a coding font
  without Nerd glyphs would otherwise turn every icon into a fallback. Mono text (digits,
  workspace numbers, `minor` captions, mono fields, the preview desk's code) follows the coding
  font. Workspace labels mix digits and Nerd glyphs (home, other), so the bar strip and the
  overview's card labels pick per label (`Tokens.isGlyph`: a Private Use Area first character):
  Qt's fallback for a glyph missing from a loaded coding font picked a far smaller icon. A
  label from Mars Icons (workspace 0 may show the mark) is measured and drawn in that font.

## Pointer

- A pointer theme, a colour dot, Custom colours and the size are tried (`pointer.try`), so the
  Save bar is SettingsApp's; Shake and Press in where you click save and apply at once
  (`windows.set`), as Windows' switches do, each greyed with its sub line saying why while
  `windows.shake.installed` / `windows.press.installed` is false.
- The size slider's range is the `pointer` topic's `sizes`.
- A try can rebuild the pointer files, so the size slider and the colour pickers try only when
  a pick settles (let go, a full hex entered): the size row is a `SliderRow` with `settle`
  (`pointer.try`) and `preview` (`pointer.preview`, fire-and-forget, once the drag rests for
  `sliderRestMs`). Never a preview per move: each `setcursor` makes Hyprland reload the theme
  and draw every shape (~53 ms at 1.6x, the compositor frozen meanwhile), so it stuttered.
- A card's pictures are `pointer.pictures` files (SVG or PNG; core recolours them for the dot),
  asked by the card's `AskWhenNear` once it comes within `pointerSeenAhead` of view, per look:
  the dot in effect on the card in effect, the theme's first dot on the others. Retries,
  reconnect and a lost file are the shared part's (design/calls/CONTEXT.md); a card has
  loaded once all three shapes have. The Size row shows only once `pointer.sizes` has come.
- The Custom dot shows only when the pictures reply says `custom` (core finds the stand-in
  colours in the drawings; the catalog doesn't list them). Picking it keeps the Custom colours
  in effect, else starts from the theme's first dot; Reset goes back to that dot.

## Camera, Arrangement, Phones & Tablets, Fingerprint

Their notes are in `devices/CONTEXT.md` (Arrangement's also holds the Night Light group).

## Its parts in qml/design

`FlowTile` (`flow.frag` on a render-thread UniformAnimator, only while its window is active;
a moving pointer stirs the fluid: the colours near it are carried by its springs' speed and
settle back when it stops, so hover costs uniforms only),
`Segmented` (thumb edges on LEAD and TRAIL), `Pending` (true after `pendingShownAfterMs`),
`RecolourEffect` (an invisible Image is its own texture provider), `CompareDivider` +
`PictureLabel` (shared by the picture compare and the screen preview) and `ScreenPreview`: a
scene the size of the real output in a box of the output's shape, under a camera that glides
between framings, fitting the framed window whole and clamped to the scene (never a cut window). Each side's scene
is a `PreviewStage`: one layer drawn at the size it is shown (never below the output's logical
size, kept at the larger size until a zoom out settles), mipmapped, so native text is drawn once
and scaled down as a picture; the box is rounded by a second layer. Everything in the scene is
disabled. `savedScene` is the "Saved" side, clipped at the divider. `WallpaperPicture`: qml/wallpaper/CONTEXT.md. `DeskWindow`,
`DeskEditor`, `DeskTerminal` and `DeskInbox` are the preview's app windows (QtRendering text,
`DeskText`): the shell has no editor, terminal or inbox window of its own to show there.

## Shortcut demos (Settings' Shortcuts page)

- `ShortcutDemo` plays one binding's demo (the id comes from hypr's Lua, hypr/CONTEXT.md
  "Bindings"): the keys or the touchpad on the left, a small desktop on the right. Every demo is
  data in `ShortcutScripts.js`: a start scene and timed steps that press caps, move fingers and
  patch the scene. One QML file per demo would be ~70 files saying the same.
- `DemoStage` is every demo's small desktop: the applied wallpaper at the stage's pixel size,
  rounded and edged with the shell's corner, the scene laid over it.
- `DemoScreen` draws the scene from sketches (`DemoWindow`, `DemoBar`, `DemoCard`, `DemoNote`,
  `DemoOsd`, `DemoPointer`, `DemoSelection`, built from `SketchLine`/`SketchSurface`) on the house
  springs, so a change of feel reaches the demos too. Windows tile as Hyprland would (`tiles()`).
  `DemoBar` is `BarFace`'s layout in miniature (logo and clock left, the workspace strip centred
  with its widening pill inking what it covers, status icons right): change it when the bar moves.
- Demo windows take their size from springs: the one exception to "never animate width/height"
  besides the room-openers, since Hyprland's own windows resize so and the four small rectangles
  lay nothing out. Their border is a `RingEdge`, so a see-through window doesn't tint with it, and
  their ground a `RoundedLayer`, so ground, border and shadow have the shell's corner.
- Each loop the scene fades and is made again (a Loader), so every spring starts from rest; the
  wallpaper (the applied file at the stage's pixel size) stays. It plays only while mapped; an open
  demo cost ~1.5 MB of the Settings process, back within 2.5 s of closing (3 runs).
- `ThrowDemo` (Settings > Windows) is not a shortcut script: its window is let go of with a
  speed and comes to rest where `Throw.rest` says, which is mars-fling2snap's own rule compiled in
  (`src/hypr/plugins/shared/mars_hypr/throw.hpp`: glide to the projection, else park at the edge
  crossed, a corner by its share of the edge or by overshooting both ways, the top and bottom
  stops), so the demo can't drift from what windows do. The four throws are chosen so the shortest
  carry stops short of every mark, the middle one parks at each, and the farthest turns the last
  edge into a corner. Each throw starts in a fresh window (Loader) behind the veil; the window
  moves on `THROW` seeded with the throw's speed (`DemoWindow.fling`) and grows by `demoLift`
  while held, as the plugin lifts it. Reduced motion takes the overshoot out of both.

## Lock & Sleep, Date & Language, Firewall

Their notes are in `system/CONTEXT.md`.
