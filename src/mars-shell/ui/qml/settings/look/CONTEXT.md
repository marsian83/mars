# qml/settings/look

The Look & Feel and Desktop pages. What every page shares is in `../CONTEXT.md`.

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
- An extension is switched in two places, Settings > Extensions and Activity (its row there is a
  feature with glyph `extensions`, which `ActivityFormat.glyphOf` names `Tokens.glyphExtensions`
  as it does every feature glyph). Both end in core's `ext.switch` and show the `ext` topic's
  `on`, so neither page keeps its own copy (system/CONTEXT.md, "Extensions").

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

- The page opens on one card: a `WindowsDesk` with Layout, Spacing and Corners beside it (the
  picks that change the picture most), stacked under it when there is less than `deskPicksLeast`
  beside. Every pick redraws it at once (each pick is a `HeldPick`, so it shows before core
  answers). Rows sit under How they sit (the chosen layout's own option, Focus follows the
  pointer), How they look (Glass, Square corners on websites while Sharp, Always solid) and How
  they move (Throw windows). Floating's sub line says when
  `layout.float_installed` is false, but its switch stays on: snapping is Hyprland's own. The
  Scrolling line names the width-cycle keys as `hypr.bindings` lists `window.cycle-width`, asked
  once when the page is made, so a rebound key reads right; nothing is named when it is off.
- Always solid's page also shows the live key for `window.transparency` (read from `hypr.bindings` like
  the column-width key; gone while that binding is off or taken), since that is the way to make one window solid.
- Custom glass (a revealed row while Glass is Custom) and Always solid (value: how many apps) are `›` subpages
  (`CustomGlassPage`, `SolidAppsPage`). Custom's page repeats the desk over the sliders; it follows once a
  slider rests, since core derives the ground from the opacity. The desk matches an always-solid app
  by name against its four stand-in windows.
- Every choice saves and applies at once (`windows.set`), as Apps' do. Throw windows is
  disabled, its sub text saying so, while the topic's `throw.installed` is false (the plugin
  failed to build or load). Spacing's pills name no
  pixels and the carry's pills no seconds: both are window-choices.lua's.
- Throw windows' ⓘ holds `ThrowDemo` in its explainer; the Distance row under it picks how far a
  throw carries and is gone while Throw windows is off. The demo throws one window (a Notes
  stand-in) every few seconds, carried by core's `throw.carry_seconds` (what Hyprland has, not a
  copy of the Lua's table).

- Glass: Custom's sliders send on settle; any of them makes core call the choice Custom. Always solid's rows and "Add app…"'s menu show the
  names core gives (`solid_apps`, and `windows.open_apps` asked on each click: Settings is a
  `ctl` client, so no `ui.shown` can gate a live list in the topic). The menu shows no icons.

## Bar & Panels

- Every pick saves and applies at once (`bar.set`), as Windows' do.
- Shape (`bar.set {shape}`) is picked as Material's looks are (`BarShapeChoices`); its bars wear the
  material in effect (the panels' numbers, the windows' blur, ground 1 while the bar is solid).
- The page is Items (editor, then the More items tray), Shape, Material ›, Workspace numbers with
  Workspace 0 icon ›, and Shortcuts in Notifications. Material, Custom look and the 0 icon are subpages
  (`BarMaterialPage`, `BarCustomPage`, `BarZeroIconPage`), as the ADR on opening more says.
- Material is the panels' glass (`windows.set` `panel_glass`/`panel_*`; core's `windows.panel_glass`),
  Windows' `GlassRow` led by Follow windows (the windows' glass in effect), its samples in the chosen shape,
  on the Material subpage with the Solid bar switch (`bar.set {solid}`, hidden while the glass is Solid).
  Custom look (shown only while Custom is picked) opens the sliders, Windows' Custom rows without Blur (panels and
  preset samples take the windows' blur), Opacity starting at core's `least_ground`.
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
- More items (`BarTray`, inside the editor's card under the caption) lists `bar.off`: the ids taken off
  the bar, named and glyphed by `BarStandIns` (a chip is `BarTrayChip`, the Chip look in a carried
  frame). Taking off is `bar.set {items, off}` in one call (`BarMoves.takenOff`: the runs without the id and
  `off` with it), adding is the runs with the id at the end of the end run and `off` without it
  (`putOn`); the logo and the strip are not items and cannot be taken off (`BarMoves.removable`).
  Dragging a bar piece down onto the tray (the pointer inside it, the piece dims, the tray takes the
  accent) and letting go takes it off; while a piece is carried the tray is outlined as a target.
  Dragging a chip up to the band adds it at once (`enterBar`), and as soon as its piece is laid out
  the editor carries it (`finishEntering`) exactly as a bar piece, so the drop logic, glide and
  Escape (which takes it off again) are the same. A click or Enter on a chip adds it at the end;
  Delete or Backspace on a focused piece takes it off. A piece taken off is hidden at once (`hidden`,
  cleared when core answers), so its neighbours close the gap on the layout's glide, and a chip-looking
  ghost (`leavers`) shrinks and fades into the tray on `LEAVE` while the chip pops in (`BarTrayChip.pops`,
  `ARRIVE`); the piece is never glided home first, except when core refuses. Every id has a chip glyph
  (`BarStandIns.chipOf`: the item's own, else `chipGlyphs`, else the extensions glyph). Reset (`bar.reset_places`) clears `off` too.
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

## Sounds

- A theme or pick applies and saves at once through core (`sounds.theme`, `sounds.pick`); no trial
  and no Save bar. A dev core answers `denied`, which shows in the error line.
- The page is a sound board: the theme as a strip of pills, then one `SoundTile` per alert
  event under Notifications and System (the event's `group`, the Sound panel's two volumes),
  then Keys and Clicks as rows. A tile plays its sound on click, never on hover; its name line
  is the theme it plays from, with a dot when picked by hand. Choosing a theme pill plays that
  theme's Notification.
- A tile's Change, or a Typing row, opens the `sound` subpage with that event's choices. Key and
  click packs (catalog themes whose only events are typing ones) are no theme pills; they are
  offered only there.
- An event with `follows_theme` false (Login, Keys, Clicks) offers no "Theme's own"; its "None"
  is the unset pick. "Theme's own" names and plays what following the theme gives, from
  `sounds.defaults` (INTERFACE.md 3.1c).
- Choosing a theme clears every pick of an event that follows it (core), so "Use the theme's for
  all" is `sounds.theme` with the theme in use.
- One preview is followed at a time (`playing`, event and id): every play button for that sound
  spins until core answers, and a newer preview takes over (core plays only the latest).
- The system sounds' two volumes (Notifications, System) live in the Sound panel, not here.

## Fonts

- No preview of a desktop: Settings follows the text font and Text size live (`Tokens`), and so
  do the bar, panels and apps behind it, so the window is the preview. Each font is a `FontRow`:
  its name at `specimen` size in its own face, the catalog's first, then the files you added
  (`fonts.yours`, newest first, × removes one through `fonts.yours_remove`), then a `DropZone` that
  opens the file chooser or takes a dropped file (`fonts.choose` with `path`). The font in use is
  marked by a filled radio dot (a tick at the far end was missed) and open, showing a paragraph
  and a line of letters and digits in its face; a thumbnail-sized sample was too small to tell
  fonts apart. Words typed in the Text group's field replace
  every name, the name moving to the row's value, to compare fonts on a sentence.
- A pick applies and saves at once through core (`fonts.set`, `fonts.choose`), as Sounds' do; a dev
  core answers `denied`. The header spins when `fonts.busy` is that kind and the pick came from
  elsewhere. One call per kind at a time: a pick or a file choice while one is out is ignored.
- Text size is a `SliderRow` over the indexes of `fonts.size.steps` (the stops aren't evenly
  spaced): `fonts.size.preview` while it rests mid-drag, `fonts.size` on release, saved at once.
- A row loads its catalog `preview` URL with `FontLoader` straight from the network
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

- Install from file and a file dropped on the page both try an Xcursor archive
  (`pointer.import`). The button asks `pointer.choose` for the path first. A cancelled chooser
  leaves the current trial alone. Save keeps a new theme and Cancel discards it.
- Installed themes are the `pointer.themes` entries with source `installed` or `imported`.
  Their one colour needs no swatch. A single line scrolls with the page. A longer list makes
  only the lines near its own view, so a large collection never asks for every preview on open.
- A pointer theme, a colour dot, Custom colours and the size are tried (`pointer.try`), so the
  Save bar is SettingsApp's; Shake and Press in where you click save and apply at once
  (`windows.set`), as Windows' switches do, each greyed with its sub line saying why while
  `windows.shake.installed` / `windows.press.installed` is false.
- The size slider's range is the `pointer` topic's `sizes`.
- Only the chosen theme's card shows its colour dots; the others say how many they have, so the
  grid no longer reads as eight rows of dots. Shake and Press explain themselves in an ⓘ
  explainer with a demo (`shake`, `press-in` scripts) instead of a sub line.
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

## Theme

- A pick applies to the whole system at once through core's trial (`theme.try`,
  `wallpaper.try`, `wallpaper.strength`/`follow` with `try: true`); `theme.trying` is on while a
  tried choice is in effect, and the Save bar shows then. Save is `settings.save`; Cancel and
  Escape are `settings.revert`. Closing the window needs nothing: core reverts when the
  process exits. Going to another page reverts too (`SettingsApp.open`): the rest of the shell
  shows only what is saved, and another page's own trial would share the one Save bar.
- Automatic switching uses the same Save and Cancel as the other Theme choices. Day starts
  and Night starts share Night Light's half-hour menus (`ScheduleTimeRow`), including a saved
  time between half hours. Sunrise to Sunset uses Night Light's place even when its service
  is off. A manual scheme pick lasts until the next switch, which waits for any trial to end.
- Profiles lists `theme.profiles` only when opened and after saving, importing or deleting.
  A profile is a snapshot of the saved look. Trying one returns to Theme for the same
  comparison, Save and Cancel as a scheme pick. While trying, another profile can't be
  saved or tried. Export includes the picture and refers to fonts and pointer themes by
  name so the other machine can use its own installed copies. The schedule stays local.
- A scheme's `accents` replace the usual eight swatches when present. An older choice can
  still match by colour when its role has no dot of its own (Catppuccin's `accent_dim`
  and `accent_alt` are both Blue). The saved role stays intact when the UI shows that dot.
  The terminal preview uses the rendered `terminal_*` colours on each side of the comparison
  because the scheme's own ANSI colours don't include the chosen accent.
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
  coast and made it leap. A row holds the picture's URL and row; its tile reads the thumbnail
  from the grid's `CoreReplies` by URL, so a reply rebinds tiles and never remakes a row. Thumbnails are
  `wallpaper.thumb` files (sent only the picture's URL; core finds its sha and decides where
  the thumbnail comes from), asked for by each
  tile's `AskWhenNear` once it comes within
  `wallpaperSeenAhead` of view (design/calls/CONTEXT.md: retries, reconnect, a lost file);
  the page asks for more through ScrollBox's `reach`/`endReached`. A catalog lost to
  `disconnected` is not shown as an error, and on reconnect the catalogs are fetched again.
  Core deletes a thumbnail unused for 7 days, or the least recently used past 10 MB, while
  Settings keeps its path: that is the lost file a tile asks for once more.
- The tabs are Made for <scheme>, Favourites, Recoloured, Your pictures, each only where it
  applies. Until the user picks a tab, the page opens on the tab holding the picture in effect,
  checked in this order: the scheme's Default shown, or no picture picked → Made for; a `file:`
  origin → Your pictures; a picture made for the scheme (a favourite row's `made_for`, else found
  in the scheme's catalogs, which are fetched for this whatever the tab; while they load, Made
  for) → Made for; a favourite of the scheme → Favourites; any other → Recoloured. In that tab
  the picture in effect is the first tile (before Default, unless Default is it): a reordering of
  the list, nothing fetched. Both are held from the user's first act in the section (a pick, a
  tab, a heart, a file), so a pick never moves a tile or the tab; another scheme lets go of the
  hold and of a picked tab, unless it is Your pictures, so the page follows the new picture.
- Wallpaper effects (the first row, its value what is on) opens a subpage (`WallpaperEffectsPage`):
  a preview of the bare desktop (`PreviewScreen` with `windows: false`: wallpaper, bar, and the
  dock while `dock.shown`, its slab drawn with input off) beside the controls (above them when the window is too narrow for
  `Tokens.effectsControlsLeast`), Darken and Blur sliders 0..100 marked Off and Strong (`wallpaper.effects`, sent once a
  slider rests, saved at once, not tried; the preview follows the drag) and Parallax, which is
  the Depth effects feature (`activity.feature {id: "depth"}`; on unless `depth.model` is `off`).
- Your pictures are core's kept copies (`wallpaper.yours`, newest first): an Add picture tile
  (the portal's chooser or a drop, then the editor), then one tile per copy, recoloured as
  `recolours.other` says at the picture's own `strength`, with × on hover or focus, and beside it,
  while `recolours.other` is on, a tune mark (or the Menu key) that opens the editor for that
  picture at its strength, or Delete (`wallpaper.yours_remove`, one call
  per picture at a time through the page's `run`; core answers one already gone as done). A tap tries it by `path`, which
  core reuses without a new copy and moves to the front of `yours`. No heart: a favourite is a URL.
  The tiles are rows of a ListModel changed by path, not refilled: while the section is held
  their order stays (a new copy enters first), so a pick or a removal moves no other tile; let go,
  they take core's order. A tile decodes its file only while the tab is shown, once it has come
  within `wallpaperSeenAhead` of view (`NearView`).
- The scheme's default wallpaper is the "Default" tile, first under "Made for" (the tab shows
  for a scheme that ships one even with no collections). It reads the `wallpaper` topic's
  `shipped` (drawn only when its `scheme` is the page's), its thumbnail is `wallpaper.thumb
  {scheme}`, and a pick sends `wallpaper.try {shipped: true}`; selected is `shipped.shown`, or
  the picture in effect having its `origin` (the collection's copy, picked elsewhere). The
  collection's copy of it is left out of this tab, so the picture shows once. It is
  its own tile before the Repeater, not a row, so a topic change never refills the grid. No heart:
  a favourite is a URL.
- Favourites are kept by core per scheme as picture URLs only. A toggle shows at once and is
  undone if core refuses; core publishes the list before it replies, so the reply ends the
  override either way.
- A catalog tile's download mark, left of the heart on hover, sends `wallpaper.save {url}`: a
  spinner while core saves, a check once it has (taps then do nothing), for as long as the
  page lives.
- What is made for which scheme, and whether a pick is recoloured, are core's: each picture row
  carries `origin` and `made_for`, a tile shows recoloured as the `wallpaper` topic's
  `recolours` says for its kind, and a pick sends only the picture (core decides the recolour).
  The colours the preview and the tiles are recoloured to are the `theme` topic's `palette`.
- Every failed call shows its message in one line pinned under the preview, so it is in view
  wherever the pick was made; a core without a command answers `unknown`, which shows too.
- There is no current-wallpaper card: the preview shows it. Follow stays as saved.
  Strength is the placed picture's: only the Your pictures editor has a slider, and a tile or a scheme
  pick sends none, so core places a web picture at its default and one of yours at its own. That
  default is the `wallpaper` topic's `default_strength`: web tiles draw at it, and a new picture's
  slider starts at it.
