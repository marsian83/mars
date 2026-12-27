# qml/settings

The Settings app (`mars-ui --app settings`; core side: modules/theme/CONTEXT.md, INTERFACE.md 3.1a). Each page sits in the folder of its sidebar heading (`look/`, `devices/`, `security/`, `system/`, `learn/`).
Facts the code can't show:

- Every page is a `SettingsPage` (design/CONTEXT.md): width, the room at the bottom (and above
  the Save bar), the error banner and `run()` are its, not the page's. A page's own state or call
  goes through `run()` (`launch()` for `spawn.*`), and a part a page hands it to takes it as
  `run` (WallpaperSection, YoursBody). Rows that share a verb (Camera's `camera.set`,
  Activity's `activity.feature`) name their own thing through `runFor`, so one row's failure
  isn't dropped by another's call. Calls left elsewhere: the wallpaper catalogs are a
  `CoreReplies` (their failure shows in the grid, not the banner), Commands' copy (logged) and
  Fingerprint's `enrol` (a failed start shows in the adding view, security/CONTEXT.md).
- What a page couldn't download is the page's `unreached`: one line (the Store's `QuietLine`)
  under the banner, never one per row. The page then follows `internet`, which alone decides
  whether the line says Offline. `askedAgain` is where a page asks again: when the network comes
  back, and while it is up and the page shows, after 5 s and then twice as long each time, up to
  5 min (it may have come back before the failure was told, or the server itself is down).
- `FontRow` asks again with a new `#N` on the address: Qt keeps a font per URL for the life of the
  process, a failed one too, and never requests the same URL twice.
- A setting that is one of a few named choices is a `Segmented` (one track, the chosen one
  slides). A longer list of named choices is rows with a check (`SettingsRow.choice`), inline
  when it is short (Camera presets), behind a › row when it is long (Sounds > Theme). Settings
  has no PillRow.
- A Switch or Segmented that sends a command does it in `act`, with `done` as `run()`'s reply, so a
  refused change shows the saved value again; a question before it is the Switch's `asks`.
  Any other pick that shows as chosen until the topic has it is a `HeldPick`; a call with no
  chosen value (a file chooser, a preview, a wallpaper being tried) is an `InFlight`.
- A section's page is made the first time it is shown and kept until the window closes, so a
  theme being tried keeps its page (and the Save bar) while another section shows.
- The window opens on the page named by the `settings.page` topic (`{page, opens}`, set by every
  `settings.open`) and follows it while open, so "open on Activity" works for a window that
  doesn't exist yet and for one that does. Core empties it when the window ends, so a window
  started later without a page (a toggle, the app's own entry) opens on Theme. An unknown key
  is ignored. A topic, not an event: the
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
  hidden one, else the page top, and stops. A row in a closed fold isn't there to find, so the row that unfolds names the
  titles it `holds`, and the first such row on the page is unfolded, one a search (`tools/settingsindex.py` checks that the
  titles exist, and that a title found only in a fold is held). A scroll, wheel or click, or the page hiding, stops
  it. The sidebar's search (`ListSearch`; Ctrl+F) asks `settings.search`
  on each key (`NewestCall`) and lists the results in place of the sections; Enter opens the
  selected one, opening its `row` (null for a page's own result). Arrows and Ctrl+J/K/N/P move;
  Tab leaves the field. Every row and header title a page shows must
  be in `index.json` (core's search and the launcher read it; `tools/settingsindex.py` checks
  it): a new row means a new entry, with the words people would type for it.
- Shortcuts lists `hypr.bindings` (hypr/CONTEXT.md, "Bindings"), read once when the page is made.
  Search filters by every word in the description or the key names; every row stays made and only
  hides, so typing never remakes the list. Escape clears a search first.
  A row is the name, its keys, "Off"/"Changed" and a chevron; it opens `ShortcutPage` (ADR 0012):
  the demo, "Keys" (a `ShortcutKeyRow` per combo: Change, and × while more than one is left;
  "Add other keys"), On, "Back to DEFAULTS" while the keys differ, and for your own shortcuts
  Opens/Runs and Remove. Gestures and mouse drags (`editable` false) show caps only, a family
  Change only (modifiers). An off shortcut shows its default caps faded; On is `hypr.shortcut_reset`.
- Shortcut editing: core's reply is the one source. No topic: the page asks once and takes
  `groups` from every acting reply (`set_aside` and `problem` go in the banner). The open
  shortcut (`opened`, by `key`) is refreshed from each reply, so its subpage and demo stay; a
  removed one steps the page back. The lists are remade only when rows come or go.
  Search matches rows and group headers alike on that live binding (`SearchedGroups.current`).
  Added shortcuts are pulled out of core's groups into "Your shortcuts" at the page end.
- Core names the key and decides if it may be bound (`hypr.shortcut_name`), so a refusal is the
  recording row's red sub line and the recorder stays on: the next keys are the user's next try
  (`recordingAt`: the combo being replaced, -1 for a new one; keys already on this shortcut are
  refused by the page, "KEYS is already here."). Edits call
  Core themselves, not `run()`: a `bad_request` is a refusal that belongs under the row, a
  `failed` one means the file was written but Hyprland didn't apply it. One recorder records at
  a time (`recordingKey`); the inhibitor under it is one per window, the host's (`KeyGrab`), so
  the dialog's recorder and a row's can't clash. A refusal goes when recording stops; only the
  newest key press's answer counts. Any row action ends a recording first and the row buttons
  are off while an edit is in flight, so no name answer can land during an edit. The add dialog lists `handlers.all`, not `startup.apps`,
  which leaves out apps already opening at login; both dialogs pick from `AppPickList`.
- Commands lists `settings.commands` (core modules/settings/CONTEXT.md: a command is listed by a learn block
  beside it) in the same page as Shortcuts (`SearchedGroups`), and each opens a page of its own
  (`CommandPage`): the small terminal (`CommandDemo`) plays it over its usages (`CommandUsage`), each
  with Copy and, when the shell is a zsh with our setup, Type in a Terminal, which sends the command's name and the
  usage's position to `settings.type_command`, never the text.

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

## Look & Feel and Desktop pages

Apps, Terminal, Windows, Bar & Panels, Sounds, Fonts and Pointer: their notes are in `look/CONTEXT.md`.

## Notifications

Its parts are in `notifications/`. Core decides everything (notify/CONTEXT.md); the page shows the
topics and sends choices.

- `Senders`: this week's apps, busiest first, five and then all. Nothing is drawn until `notify.apps` is
  `ready`, so "No notifications yet" never flashes by. An app's menu has the level, for how
  long, and three switches that flip with the menu open. The menu is `SenderChoices`', not the row's: a
  note that arrives while it is open sorts and rebuilds the rows, and the choice must still reach the
  app it was opened for. What was picked shows until the topic has it.
- `QuietTimes`: Do Not Disturb with its "For how long", the night (`NightRow`: its days and times beside
  the switch, under it when the text is large or the page narrow) and the three "While you" switches.
  Two of them are other pages' settings shown again (`gamemode.set`, `arrangement.choose`), as is the
  lock screen's (`idle.set`, `security/LockShowsRow`): one setting, two places, both follow the topic.
- The last day of the night can't be taken away: its switch flips back.
- At the top, `QuietNow` says why it is quiet when it isn't the user's own Do Not Disturb.

## Activity

Its notes are in `system/activity/CONTEXT.md`.

## Play (the game page)

Its parts are in `system/play/`: `PlayFacts` (what the two topics mean, in words), `PlayChanges`
(every change, with its question, install and Steam restart), `PlayQuestions` (the questions' words).

- One set of rows (`PictureRows`), for every game, for the open game and for each game in the list.
  A game opens in place under its row; what it doesn't change follows every game.
- `gamemode.games` is followed only while the page is on screen; the last one stays drawn while it
  isn't, so coming back doesn't blink.
- A choice that needs more than saving asks once, naming what it takes: GE-Proton (Upscale) or
  MangoHud (frame limit, overlay) through the page's `PlanFlow`, and Steam restarting to set games
  up or switch their Proton. The strip holds the choice with the row's spinner and the job's stage
  until the end; canceled or failed, it goes back with nothing saved, a failure's message staying
  under the row. Settings closed mid-install saves nothing; on another page the choice
  is still made when the install ends, Steam's restart with it, as agreed to. Turning the same row
  off cancels it.
- With a game open, what needs Steam restarted is refused by name ("Close NAME first"); so is a
  second such change while one runs.
- A row shows what takes effect (`PlayFacts.pictureOf`), not what is saved: Off for a frame limit
  while MangoHud is missing.
- "Set Up" shows only once somebody uses the page: a game is set up already, or a setting is on.
- The list is five games by last played above eight, then all of them with a search, forty rows at a
  time (`endReached`). Rows are made by count, not by game, so a new `gamemode.games` and
  each letter typed into the search keep them.
- Off never removes GE-Proton or MangoHud; the Store does.
- Its sidebar name is "Play", under the "System" heading after Activity.

## About

`about.read` (modules/about/CONTEXT.md) is asked each time the page is made and on reconnect;
nothing is polled. `history` gives the time of the last update and `arrangement` the screens.

- `AboutFacts` turns the answers into rows (`SettingsFactRow`): a fact that couldn't be read
  has no row. The hero (`AboutHero`) is the mark, the OS name, its version and when it was
  updated, with the commit under it only in a dev prefix. Memory is shown in GiB as "GB"
  (installed memory is sold that way), storage in decimal GB as disks are.
- Copy (`CopyWordsButton`) puts every shown line, "Label: value", on the clipboard and says
  "Copied" only once core has it.
- `ComputerNameRow` edits in place. The password prompt is core's; dismissing it puts the old name
  back without an error. A failure keeps what was typed and is said on the row; Escape
  clears it, and it stays after a click away, which ends the edit.
- `ReportProblem` is the sheet, `ReportState` its core side. Changing a choice or the words asks
  core for the text again, so what is read is what is sent. A late answer of an earlier opening
  is dropped. The form scrolls as a
  whole where the window is too low for it, so its buttons stay. A click beside the sheet closes it only while nothing is typed.

## The keyboard

Everything a mouse can do on a page, Tab reaches: a new part that takes a click takes Tab, Space and
Enter too, shows a focus ring and has an `Accessible` name. The sidebar is one stop (a `RowGroup`).
So is a list or a grid where one of several is chosen (pictures, fonts, prompts, colours): Tab enters at
the chosen one and leaves the whole list, the arrows, Home and End move inside without choosing. `PickLists`
(design/pages) finds such a list by itself: a positioner with two or more children whose first stop has the
role RadioButton. What else a pick holds (its colours, its remove button) is reached with Tab from it.
Opening a subpage with a key puts focus on its back button, and going back returns it to the row that
opened it (`PageKeys.carry`); with the mouse, focus stays where it was and nothing scrolls
to it (`byKeys`, from `KeyDriven`). On a wallpaper F is the heart and S saves it; the picture says so
while it has focus.

When the row with focus goes (a device, a picture, an app removed), focus moves to the next row in its
list, or the one before if it was the last. `KeysPlace` (design/pages) does it for every page: it notes
the row's list and neighbours while the row has focus, so a list that rebuilds all its rows works too. It
lays the list out before it looks (`forceLayout`): new rows all sit at 0 until then.
A page does nothing for it; it only calls a row's `takeKeys` to land on one it has just made. If only the
row's button goes, focus waits on the row without a ring, so a second Enter never lands on the next row's
button. Tab goes on from there (`PageKeys.goOn`): Qt would start again at the top of the window.

A page that a row of another page opens is still invisible then, its fade having not begun, and Qt gives no
focus to what is invisible: `landKeys` waits for it.

Mouse-only on purpose: the map (Date & Language; the city search does the job), the colour plane (the
hex field), a fingerprint's suggested names (the name field), zooming the Arrangement picture, Activity's
column widths, and its "Using the most" rows (the column headings sort the same way).

## Camera, Arrangement, Phones & Tablets, Keyboard & Mouse, Drivers

Their notes are in `devices/CONTEXT.md` (Arrangement's also holds the Night Light group).

## Its parts in qml/design

`FlowTile` (`flow.frag`, only while its window is active and it `OnScreen.decorates`, stepped 30 times a second
and timed from the clock: every step draws the whole window again, here and in the compositor, and
one for every frame of a 120 Hz screen cost nearly three times the processor time. It is a `Timer`
because a `FrameTicker` with an interval changes the picture inside a frame, and Qt then draws a
second one for each step;
the pointer moves its colours as a thick liquid, `Liquid` in src/design/CONTEXT.md, at the
screen's full rate, and they flow back to the plain animation in about 5 s),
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
  `DemoOsd`, `DemoDock`, `DemoPointer`, `DemoSelection`, built from `SketchLine`/`SketchSurface`) on the house
  springs, so a change of feel reaches the demos too. Windows tile as Hyprland would (`tiles()`).
  `DemoBar` is `BarFace`'s layout in miniature (logo and clock left, the workspace strip centred
  with its widening pill inking what it covers, status icons right): change it when the bar moves.
- Demo windows take their size from springs: the one exception to "never animate width/height"
  besides the room-openers, since Hyprland's own windows resize so and the four small rectangles
  lay nothing out. Their border is a `RingEdge`, so a see-through window doesn't tint with it, and
  their ground a `RoundedLayer`, so ground, border and shadow have the shell's corner.
- Each loop the scene fades and is made again (a Loader), so every spring starts from rest; the
  wallpaper (the applied file at the stage's pixel size) stays. With Reduce motion on it stands still at
  its script's `still` scene, else at the one it lingers on. It plays only while mapped; an open
  demo cost ~1.5 MB of the Settings process, back within 2.5 s of closing (3 runs).
- `ThrowDemo` (Settings > Windows, Throw windows' ⓘ) is not a shortcut script: its window is let go of with a
  speed and comes to rest where `Throw.rest` says, which is mars-fling2snap's own rule compiled in
  (`src/hypr/plugins/shared/mars_hypr/throw.hpp`: glide to the projection, else park at the edge
  crossed, a corner by its share of the edge or by overshooting both ways, the top and bottom
  stops), so the demo can't drift from what windows do. The four throws are chosen so the shortest
  carry stops short of every mark, the middle one parks at each, and the farthest turns the last
  edge into a corner. Each throw starts in a fresh window (Loader) behind the veil; the window
  moves on `THROW` seeded with the throw's speed (`DemoWindow.fling`) and grows by `demoLift`
  while held, as the plugin lifts it. With Reduce motion on nothing
  is thrown: the window is shown where the throw ends.

## Lock & Sleep, Fingerprint, Users, Firewall, Secure Boot

Their notes are in `security/CONTEXT.md`.

## Date & Language, Extensions, Update History

Their notes are in `system/CONTEXT.md`.
