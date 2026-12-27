# panels/files: the browser shared by the file picker and the explorer

Contract: `core/INTERFACE.md` section 3.1l `files`. The picker window itself is `picker/`.

- `FileBrowser.folder` "" is Recents (`files.recent/FILTER`); any other value is a path and
  follows `files.place/PATH` and `files.folder/ORDER/HIDDEN/FILTER/PATH`. A search replaces
  the listing with `files.search/FILTER/PATH/QUERY` (PATH: the folder, `homeFolder` from Recents),
  sent 50 ms after the last key; nothing is followed while the browser isn't made, so a
  closed picker costs core nothing. The empty search field in focus follows
  `files.search/FILTER/PATH`, which has no rows: it has core read the names before the first
  letter. `settled` keeps the last query's rows on screen until the next query's are ready; it
  is let go when the query is cleared, so it never shows another folder's rows.
- `FileBrowser.home` is the places' row with `home` true (SaveBox and the path bar's Home
  crumb use it; nobody matches a glyph or title), `homeFolder` its path (else `/`); `pinned`
  is the paths of the section with `kind` "pinned". `opensInNewWindow(row)`: a
  folder outside archives and `elsewhere` places; `NewWindowTap` (middle button) on list,
  grid and column rows and sidebar places emits `newWindowAsked(folder)` for one. The
  explorer opens a window; the picker ignores it.
- Row ids: a folder's rows are keyed by name, Recents and search rows by path (`rowId`).
  Ids and paths are opaque strings (a name that isn't UTF-8 comes as NUL + `%XX` bytes, core
  INTERFACE "Paths"): pass them back as they came, show `name`, never join a name onto a folder.
  `Shell.fileUrl`/`Shell.localPath` turn them into and out of `file://` URLs byte for byte (also
  `DropZone`). Compare paths with `Shell.parentPath`/`Shell.pathWithin` (bytes, never string
  slices or `startsWith`), show them with `Shell.shownPath` (`Format.baseName` does). A save
  answer sends the folder in `paths` and the typed name as `name`; core joins them. PathJump
  puts the shown form in its field; Tab remembers the pick's exact path and resolves what follows
  its shown form `under` it, so a pick is never re-read from text. `files.resolve` maps a typed
  U+FFFD name to the one entry it stands for and picks nothing when two share it, and folds
  `..`/`.` so every folder shown is the clean path the file lands in. A typed file path goes to
  its folder through `goToFile`: the file is chosen at once and gets the cursor and is scrolled
  into view when its row lists (`revealing`). `pickable` needs a listed row for every chosen
  path, so a hidden or unloaded file never turns Open on; the save box fills its name from
  `chosenFiles` (once per file, `namedAfter`), so it fills when the row appears.
  PathJump opens four ways: `~` or `/` typed in the list (`show`, the key as its text), and
  Ctrl+L anywhere in the browser (`FileKeys.anywhere`, from the browser's own key handler, so it
  also works from the search field and the sidebar), a tap on the path bar's empty space after the crumbs, or the
  explorer's More menu (`showHere`: the shown folder's path, selected, so typing replaces it; the
  home folder from Recents and other places, the archive's folder inside one). A search text
  starting with `/` or `~/` is no name search (a name holds no `/`): the search clears and the text
  moves to PathJump. Enter waits for the answer to the text in the field (`goesWhenAnswered`), so
  a pasted path followed at once by Enter never goes where the text before it pointed. A path
  whose end isn't there goes to the deepest folder that is and says what it couldn't find in `notice` ("Couldn't
  find", not "There's no": an unreadable folder or two names differing only by case also end here).
  A server address (`sftp://…`, answered with `address`) shows one "Connect to" row and Enter
  hands it to `connects`, which only the explorer sets; the picker shows no such row.
  `showChosen` clears search and edits even in the current folder. A plain visit keeps them.
  `goToFile` waits for `onFileCountChanged`: the row arrives one binding before the count.
  The empty-space tap keeps the default `DragThreshold` policy: a press that moves still moves
  the picker's window.
  Closing it focuses the list, not the browser scope: the scope's remembered focus item is the
  card's own field, hidden by then, so keys would go nowhere. Its field keeps its selection
  without focus (`persistentSelection`): a menu holds the keys while it fades after "Go to
  Path…", and the selected path must still be replaced by what is typed next.
  Recents and search may end with a status row `{id: ""}` (`partial`: a drive was too slow;
  `walking`: core is still reading the names; `capped`: the walk stopped early; `closest`: that many rows of more that match). `fileCount`
  leaves it out; it is never chosen, drawn or walked by the keys, and `endNote` words it under
  the view.
- Core always sends Pinned, even empty (its pin hint needs it); save and folder modes start
  with a Recent section, the folders picks were last answered in. The ui adds no sections.
- `folder` is where the choice lives, in every view: `rows`, `chosen`, the cursor and `canChange`
  are its, so rename, Shift, Ctrl+A, Delete and drags need no word about the view. In columns one
  chosen folder is also shown open as the next column: `opened` (derived from the choice, never
  set). `target` is `opened` or else `folder`: what the breadcrumb, title, sidebar, search, paste,
  New folder and a save act on (`targetState`, `targetCanChange`, `targetArchive`). The view once
  moved `folder` into a clicked folder and kept the clicked column on the side: every key then
  acted on the wrong column, and each click made the window forget and reload its place.
- A move never empties what the window already knows: until core answers `files.place`,
  `placeState` is `expectedPlace` (crumbs cut or grown by one, the same view and rights),
  `crumbs` changes only when its content does, and `RowChoice.holding` keeps the chosen rows. An
  empty state in between blinks the path bar, every column's marks and the preview.
- The columns view follows one `files.folder` topic per `trail` entry (`crumbs` and `opened`), the
  same topics the browser follows, so the hub shares them and row indices match. Columns are kept
  in a ListModel synced by common prefix; the first that differs is given its new path in place,
  so the ones before it are never rebuilt. `arrange` runs once per event loop turn (`arranging`),
  since a move changes several properties on the way. Every column is full: one shared width
  (`FileBrowser.columnWidth`, per picker session) unless its `ColumnGrip` gave it its own;
  Alt-drag sets the shared width, a double-click fits the longest name through `ColumnFit` (C++,
  measures only then).
- Beside the active column the strip keeps one slot (`besideActive`), as wide for the preview as
  for a column, so going between files and folders slides nothing. It scrolls only when that slot
  or the active column is out of view: it glides (`GLIDE`) after a tap, keys and other moves jump.
  Mouse drags never scroll the strip; they lift files.
- One click opens a folder in columns; Up/Down step as in a list, Right enters the open column,
  Left chooses the folder just left in its own column. Double-click opens files only. A click on an
  earlier or open column's empty space goes to that folder. `FolderView.key()` is how a view
  takes keys first.
- A right-click in another column than the active one goes there first and opens its menu once the
  folder's `files.place` state is in (`menuOnArrival`), so what the menu enables is that folder's.
  It opens only while that choice still stands, and after the columns are laid out and slid, since
  a menu keeps the point it opened at.
- Rows in every view drag, and lifting one never changes the choice: a chosen row takes the whole
  choice along, any other lifts alone. Choosing it would close the opened column, often the very
  folder the drag is headed for. The columns follow a change through `BeforeFrame`, in the frame
  that draws it: a zero timer runs a frame late, with the preview beside the column it replaces. A drop on an
  earlier column's empty space goes into that column's folder; the deepest column's falls
  through to the body's drop target, like the other views.
- The browser owns the drag (`LiftedFiles`): Qt parents a drag to the item that starts it, and a
  folder opened under it destroys the row it was lifted from. `DragPeek` opens the folder a drag
  rests on, also one that refuses the files, as the way on may lead through it. After one opens
  the pointer must move before the next does, or a still hand falls through several; until then a
  drop goes into the opened folder, not into a row that appeared under the pointer.
- A press on an unchosen row's picture or name, or anywhere on a chosen row, lifts; elsewhere it
  arms the selection box (`BoxDraw`, only with `multiple`, so there a picker's blank list draws
  and doesn't move the window). Empty space clears the choice on click, not on press: the box
  starts from the choice before it. While `drawing`, `opened` and the preview slot stand still
  and `chosenFiles` waits for the release; `chosen` is live.
- `history` (`FileHistory` over C++ `PlaceHistory`) notes what the browser shows after each event,
  so nothing calls it to record a move. A change that isn't the user's goes through
  `history.unrecorded(() => ...)`; a reply touches only its own paths (`letGo`, `RowChoice.replace`), as
  the user may have moved on. `place()` and `restore()` are the one record of where the browser is;
  a restored choice loses what is no longer listed once the rows are in (`finishReturn`). A
  drag looks into a folder with `history.peekAt(path)` and must end with `history.endPeek(stays)`.
  Arrowing through one folder's columns is one step (`RowChoice.madeByStep`). The mouse's side buttons are taken
  by one handler above the whole browser, under `PathJump`.
- `chosen` holds only what is lit, as Delete, Cut and drags act on it: a path without a row (a
  restored choice, a new file, a hit the list let go) is only wanted, inside `RowChoice`, and chosen
  when its row comes, unless the user chose something first. A renamed file is its old row, while that
  row stands unchanged, until the new one comes. A row is a path's own only when its whole path matches.
- Rows are chosen by path (`chosen`); the keyboard cursor and the start of a Shift range are paths
  too, so rows arriving above or a new order don't move them. All are held by `RowChoice` (C++,
  `tests/rowchoicecheck.cpp`); a choice from anywhere (a column, a reply) starts a range.
  Shift keeps the rows picked before that start, and a shrinking range lets go of its own only.
  Ctrl+arrows move the cursor alone (`roam`) and Ctrl+Space toggles the row under it, as Ctrl+click
  does; `roaming` rings that row until the next plain choice, since the cursor may then be on a
  row that isn't chosen, or on one of many that are. Alt+Up goes to the parent folder, and only
  Enter opens: Ctrl+Down once did, and launched apps by accident.
  Escape in the list clears the choice where `escapeClearsChoice` (the explorer), before a search.
  A tap gives the keyboard to the list, not the row, and so does a view switch.
  A row the list hasn't shown yet (Just now, another column) is kept by `chooseRow` until it has, so
  the preview and accept see it. Delegates ask `isChosen(path)` (`RowChoice.has`, a hash;
  reading `chosen.length` makes the binding follow changes), never `chosen.indexOf` or a JS
  `Set`: both scan, and with thousands chosen a scan per visible row froze each change.
  Ctrl+A is `chooseAll()` in C++ (10k paths through JS cost ~200 ms). `FileCarry.paths` (the whole selection as URLs) is made
  only while a row is lifted. `FileItem` is every list, column and grid entry: tint, tick hit box
  (`tickReach`), drag (`FileCarry`), taps, menu, arriving line (`arrivingBox`) and the rename slot
  (`nameSlot`); `FileRow` and FolderGrid's cell only arrange the picture and name in it. Rename is
  the browser's one `InlineEdit` (`renameEdit`), moved into the `renaming` row's `nameSlot` by
  `renameIn` when that row exists or is made; no row holds a field of its own. `FileLook` asks `files.details`/`files.peek`/`files.page` once
  for the previewed or quick-looked file; both panes read it (`pictured` swaps a PDF's
  first page in as its picture). Text-ness is core's: a peek is asked for a row's `textual`
  at once and for `details.textual` (unknown types) when it comes; `details.kind` (by
  contents) wins over the row's, so a video named `.log` plays. Non-matching rows stay
  listed, dimmed, and can't be activated. The chosen tint is the neutral `selected`.
- One chosen row shows only the tint. `ticking` (multiple, 2+ chosen) swaps every matching
  row's picture for a `RoundCheck`, and a tap on it toggles the row. Touch: a long press
  toggles a row (a single-choice picker's opens the menu), and while ticking a tap anywhere on it
  toggles. No tick on hover.
  A mark springs only when a tap changed the choice (`tapping`, set around `choose`/`toggle`);
  keys (Shift+arrows, Ctrl+A), replies and column steps set it at once (`RoundCheck.springs`).
- Space (and the menu's Preview) opens `QuickLook`, a `Lightbox` over the output with the
  first chosen file large, its name, kind, size and dimensions; Space, Escape, a click or
  focus moving to a window that isn't the shell's (`FocusAway`) closes it. A file with pixel
  dimensions that doesn't play is shaped to them and takes up to `pickerQuickLookOfOutput` of
  the output (`Lightbox.room`), never more than its own pixels; text, media and glyphs stay at
  `pickerQuickLook`. The shape is kept until the next file's details arrive, so stepping with
  ← and → doesn't fall back to the small square in between. It grows from the
  centre, not from the row: the picker is an ordinary window, and Wayland never tells a client
  where its window sits, so a row's place on the output can't be known. It reads `showing`,
  not `isOpen`, so the content stays put while it fades out. The preview pane stays; it shows
  one file, a fan of several ("N items" with no total size once a folder is among them), or a
  hint, and why a dimmed row can't be picked. It hides while it would leave the list under
  `pickerListLeast`. Long names wrap in `WrappedName` (design), cut in the middle.
- Quick Look keys: Lightbox hands every key but its close keys to `keyPressed`; the browser
  takes plain arrows only, after + / − / 0 (zoom). ← and → step to the previous and next item in
  the folder's order (`step`), in every view: the views' own ← and → leave or open folders.
  ↑ and ↓ go through `BrowserBody.moves` (the view's own `key`, then `FileKeys.handle`), so they
  move the choice as with Quick Look closed. `quickLookFollowsChoice` swaps the shown file in
  place (`QuickLook.swap`; no new entrance). With 2+ chosen when it opened (`quickLookSet`), ←
  and → cycle those paths, wrapping, and the choice stays; ↑ or ↓ drops the set. A
  folder can be shown once reached by arrows; Space on a folder still doesn't open it.
- `FileShow` is what both show for one file: the picture, the peek, or `MediaLook`. Both pass
  the one row before and the one after (`FileBrowser.beside`) as `nearby`, decoded ahead
  (`design/pictures/CONTEXT.md`); not while hidden or inside an archive (rows there are
  unpacked on demand). While a picture is still loading no glyph shows. In Quick Look the picture zooms
  (pinch, Ctrl with the wheel or two fingers, double-click, keys) and decodes at
  `viewerDeepest` only once zoomed; a click on it doesn't close Quick Look (`keepsOpenOnClick`),
  so a double-click or a pan can't. Animated GIF/WebP/PNG
  (`details.animated`) play through `AnimatedImage` while on screen (`OnScreen.shown`), after a
  click with Reduce motion on.
- A photo's EXIF (`details.photo`) adds Taken, Camera, Lens and Exposure to the pane's
  Information and to Properties, both from `Format.photoFacts`, so the two never differ.
- `FileLook.shown` is the file whose contents are drawn, `file` the one asked for; they differ until
  the first answer, at most for `Pending`'s wait, so stepping doesn't flash the glyph.
- `FileShow` reads `text.height`, not `implicitHeight`: the first read of a Text's implicit size lays
  it out and signals inside the binding.
- `FileBrowser.measurable(row)` alone says which folder may be measured, and only the explorer has
  `measuresFolders`.
- Text: the preview column shows the first `pickerPeekLines` of the peek, like a thumbnail; Quick
  Look (`FileLook.whole`) asks for up to 256 KiB and shows it as one selectable `ReadText` in a
  `ScrollBox`, the case Qt's TextEdit draws large text for (only the blocks in view), with a
  caption when the file goes on. TextEdit lays the whole text out on open: 256 KiB took
  ~0.15 s, 512 KiB ~0.35 s (2026-11-28). Big text parts in a ListView scrolled blank on the
  live desktop. Markdown (`peek.markdown`) comes from core as HTML and shows
  through `ReadText.markdown` (its `pageStyle` sets spacing, headings and the code font); the
  column clips it to `pickerPeekLines` lines' height, since `maximumLineCount` doesn't apply to
  rich text. Links open through `spawn.open`, relative ones against the file's folder. No
  syntax colours for code (the user's call).
- Video and audio: `MediaLook` imports QtMultimedia and is made only by `FileShow`'s
  `Loader.setSource` (a url, not a type, so the module and FFmpeg load at the first media
  preview, never before). It is unloaded when the file changes, the pane hides, the window
  hides or Quick Look closes. The pane shows the paused first frame with a play button and
  plays on click; Quick Look plays at once with `PlayControls`. Not inside archives (no unpack).
- Lightbox's layer takes keys `OnDemand`, so a click in another window (another output too)
  moves focus and `FocusAway` closes Quick Look; `Exclusive` held the keyboard and it stayed.
- The columns view always shows the preview as its last column (`inColumns` keeps
  `FileLook.wanted`); the explorer's Preview pane toggle is for list and grid only. That last
  column takes all the width the folder columns leave (never below `pickerColumnsPreview`), so
  it never floats in empty space; its picture is top-aligned and shaped from `details`
  width/height, as wide as the content column up to `pickerPreviewPictureMost` tall.
- Place glyphs are words from core (`Tokens.placeGlyph`); timestamps are ms (`Format.modified`,
  `Format.dayGroup`, `Format.since`).
- The Just now strip shows the `fresh` rows of `files.recent/FILTER` above an open-mode list
  or grid; it is the same topic Recents uses.
- Arriving rows (`row.arriving`, a copy still writing it): the row's picture, name and columns
  dim to `disabledAlpha` and a `ProgressLine` (a `Loader`, made only for arriving rows) sits under the name; the modified column says
  Copying, or Waiting before its first byte. A tap still chooses the row and also asks
  `progressAsked(line, job, "")`. The ring by a place comes from `arrivals` (the explorer feeds
  `fileops.summary`'s `destinations`; the picker leaves it empty and follows nothing): a place
  whose `place` matches gets a `RingButton` with the mean of their fractions, and a tap asks
  `progressAsked(ring, "", place)`. Who shows the details is the window's business.
- `PlaceRow` is the one sidebar row: the places, pinned, the explorer's drives and its Trash.
  It draws the glyph and name, the arrival ring for its `path`, a `Spinner` while `busy`, a
  `trail` (eject button, Trash count), takes drops on `into` (its path while `opens`), opens a
  new window on a middle-click, and offers its `choices` (Unpin, Eject) on a right-click or
  the Menu key. `here` (selected) is its path being the folder shown, outside search.

## picker/

- `Picker` is an `AppWindow` with `cardOnly`: it maps at the browser's
  size (the prompt row's `width`/`height`, else `pickerFirst`; clamped to `pickerMin` and 90% of
  the focused output)
  plus `shadowRoom`, sets min/max once before mapping, and never changes its own size. It maps as
  "File Picker" (the window rule matches that) and takes the request's title once it first has
  focus. Hyprland applies a commit only when its buffer is ready, so a title set after the first
  frame can still land before the map and the rule misses. Hyprland
  sizes the first configure from rules that match before the map; `initial_title` is empty then,
  so the rule also needs a `title` match for float, or the client gets a tiled size.
- Main opens the slot with the first `files.pick` row of `prompts` whenever the slot holds no
  picker; the slot lets go at once (`releaseMs: 0`), so a queued pick gets a new window at its
  own size, never the last one's remembered size. The picker closes when its row is gone
  (answered, cancelled, or the portal's `pick_cancel` when the asking app goes away); a window
  closed any other way cancels. Focus moving to another window never cancels: the picker waits
  for Cancel, Escape or the accept button (focus follows the pointer here, and a drag from
  another window starts by focusing it).
  Every answer and cancel carries the folder it ended in and the browser's size, which core
  remembers per app. A refused save shows in the save box's note line; other refusals in the
  browser's error line. Core refuses an answer with a code and `detail.path`;
  `Picker.answerRefusal` words every answer code in one place (the file's name, never a path),
  else falls back to `msg`. Other verbs share some codes (`read_only`, `missing`) with other
  meanings, so `FileBrowser.run` and trash show core's `msg` as before.
  `open()` starts clean: no footer question (`confirm.forget()`), no ForeverOffer jobs, no
  toast, no notice.
- Dragging: `FileCarry` lifts rows when the browser `lifts` and takes drops onto folders and
  places only when it `carries` (the explorer). The picker lifts and never carries, so a row
  drags onto the Pinned section or out to another app, while a drop from elsewhere still falls
  through to the card's `DropArea` and is picked; a row dropped back on its own picker is ignored.
  A press that moves on blank card moves the window (not on the list of a `multiple` one).
- Save box notes, one line, most urgent first: a refusal; a typed path (`~/x/a.txt`, `/tmp/a`,
  or `sub/a` under the folder) resolves its folder part with `files.resolve` and says Saves in
  “x” or There's no folder ~/x; Enter or Save then moves the folder there and saves the last
  part. Then a folder that takes no files (`check_name`'s `writable`, known as soon as the
  folder is chosen: the same words as core's `read_only`, Save off), a name problem, a folder of
  that name, a replace. A name starting with a dot gets a quiet "hidden" line. Folder menu and
  Folder button add the parent (“src — app”) when two listed folders share a name.
- Footer: Cancel and the accept button sit right (accept capped at `pickerAcceptMost`, eliding
  in the middle); the filter menu (2+ filters) or the one filter's name takes what's left, and
  after it the app's `choices` (portal options such as an encoding list or "Open read-only"),
  each an `AppChoice`: a `CheckLine` for a check (no options), else a quiet label and a menu
  button (the filter menu is an unlabelled `AppChoice` too). They wrap into more lines in a
  `Flow`, each line one button high; the footer grows and Cancel/accept stay on the last line.
  The picker keeps the values (`choiceValues`, from each row's `value` at `open()`) and every
  answer (open, save, save_many, folder) sends `choices: [[id, value]]` when the app gave any.
- Search says where it looks: Search “Downloads”, Nothing in “Downloads” matches “x”. The
  whole Pinned section (header, rows, caption) is a bare `DropZone` that pins a dropped
  folder and lights while a drag is over it; an empty Pinned shows one caption saying how. In
  the explorer a pinned row takes the drop itself (a move into that folder), so there the header
  and caption are what pin. Names
  in rows and the sidebar set `AlignLeft`, so a right-to-left name keeps the list's edge.
- Save mode grows the card, not the window: the Glass's size switches between the save box and
  the browser, its springs (`fitFeel`: `FIT` out, `LEAVE` back) draw it held at the top centre,
  and only while `folding` (`fitsContent` is on just for the grow or collapse; at rest the card
  is the window's size, so a hand resize never makes it chase),
  and the browser, laid out at full size from the first frame, fades in under it. The name
  field sits above everything that changes, so it never moves; the Folder row is the box's last
  line, so fading it out moves nothing. With Reduce motion the card has its new size at once, so the
  browser comes and goes at once too (`resizesCard`), or it would fade outside the small card.
- One footer for every mode, at the drawn card's bottom edge: in save mode it rides the card's
  springs. Its questions (Shift+Delete's delete forever, save's replace) go through its
  `InlineConfirm` (`footer.confirm`), which swaps in for its buttons; Escape answers Cancel
  first, and the footer grows when the question wraps.
- Saving over an existing name always asks “NAME” already exists in FOLDER. Replace it?, with
  Cancel the default (back to the name field, stem selected); only Replace sends `replace:
  true`, and core refuses an existing path without it (`exists`, which also asks). The save
  box submits only on a `check_name` answer for the current name and folder (`checkCurrent`;
  Enter or an activated file before it arrives waits for it), and a new save target
  (`savedTo`: save's path, save_many's folder) withdraws the question.
- save_many asks the same way, from core's `exists` and its `detail.names`: “a.png” already
  exists in Pictures. Replace it? for one, “a.png” and N more already exist in Pictures.
  Replace them? for several; Cancel goes back to the list. Folder names come from
  `FileBrowser.placeName` (the place's name, else the base name). Activating a file (Enter,
  double-click, the menu's Replace) fills the name and submits, so it asks too.
- Open mode: with one folder chosen the accept button enters it, as Enter and double-click
  do; a choice that mixes folders and files can't be accepted.
- Escape in the search field clears the search and hands the keyboard to the list; Escape from
  the list cancels. Up/Down there move the list cursor; Enter acts on the cursor row when it is
  the chosen one, else chooses the first result and hands the keyboard to the list (an Enter
  typed before the results arrive, or with the field empty, does nothing, so a stray Enter never
  picks a file).
- `FileMenu` is the one file menu (right-click, the Menu key, the background) for the picker and
  the explorer. `choicesFor(file)` joins groups in one order: opening, unpacking, clipboard,
  changing, removing, properties; empty groups drop out, lines go between the rest. Without
  `fileVerbs` it is the picker's menu (Open/Choose, Preview, Rename, Pin, New folder, Trash,
  Delete Forever…). The explorer sets `fileVerbs` to its `ExplorerMenu` (the verbs: open, cut,
  paste, trash with undo, Open with, Properties…) and the same function adds its entries, by
  view (Trash, other views, archive, folder). Show in Folder uses `goToFile` on a search result
  or Recents row. A folder's menu offers New file beside New folder
  (explorer only): a plain "New text file" while `files.templates/all` is empty, else a "New file"
  list of "Text file" and the templates. Every label and hint comes from one builder and
  the `keys` table; `Menu.keyed` makes a hinted choice. `hiddenEntry` and `keyed` also serve the
  explorer's view menu. A lone folder's menu offers Pin in both. `crumbChoices(path)` is a path
  bar crumb's menu (Open in New Window, Copy Path, Pin, Properties; Pin alone in the picker;
  nothing for a crumb inside an archive or one with no path). A crumb with a menu also lifts as
  its folder (`FileCarry`, never chosen) and, unless it is the current folder, takes drops. A
  right-click on the preview pane is the chosen files' menu; its `MouseArea` keeps presses from
  the body's, which would clear the choice.
- Tab walks sidebar (`PlacesSide` is a `RowGroup`), path bar (Back, Forward, Up, crumbs, view buttons, New
  folder, search), list (`BrowserBody`, the default), footer; Shift+Tab out of the list or the
  sidebar leaves it whole. The Menu key and Shift+F10 open the file menu at the cursor row
  (else the first chosen row, else the folder's menu) through `showMenu`, as a right-click does;
  on a sidebar row they offer its `choices` (Unpin on pinned rows). The rename field keeps every key: Enter commits,
  Escape cancels, nothing reaches the list (the renaming `FileItem` takes every key; so Enter never opens and Ctrl+Enter never accepts).
  Ctrl+Enter in the list emits `acceptAsked`: the picker presses its accept button (Folder
  mode's keyboard accept; Enter still opens the folder). The explorer's window `Shortcut` takes
  Ctrl+Enter before the list sees it (Open in New Window). Rows and cells carry
  `Accessible` name, kind and selected state.
- Every acting verb goes to `fileops` with the browser's `windowToken` (`picker-ID` in the
  picker, the window token in the explorer): Delete is `fileops.trash` (`trashPaths` emits
  `trashStarted(job, paths)`), Delete Forever `fileops.delete`, New folder
  `fileops.new_folder`, New file `fileops.new_file` (no name: core picks it). `JobEnds` follows `fileops.jobs` only while a job it was handed runs
  and calls back once with the ended row. The picker hands each trash job to `TrashToast`
  and `ForeverOffer`: the toast ("Moved to the Trash" / "Moved N items…", N = paths minus the
  row's problems) shows when the row ends with an `undo`; Undo sends `fileops.undo {undo,
  window}` and, when that job ends, chooses the put-back paths again (a problem, e.g. a taken
  name, becomes the notice; that item stays in the Trash). A `no_trash` problem (already in
  the Trash, holds the Trash, read-only drive) is a plain notice, never a deletion offer;
  `no_trash_here` items (network, FUSE, virtual) leave a `forever` token that `ForeverOffer`
  offers through `DeleteForever`; Delete Forever spends the token (`fileops.undo`), never
  paths. `ForeverOffer` is the one follower for the explorer too. The ui never guesses
  mount kinds; core's answer drives it. Every picker job's problems show in the picker's
  notice (core posts no notification for `picker-` windows): `JobEnds.trouble(row, unless)`
  picks the words (first problem not of code `unless`, or a failed row's outcome) for the
  toast, its Undo and `ForeverOffer.deleted` (each delete for good it starts, token or
  Shift+Delete through `followDeleting`; the explorer ignores the signal).
- `DeleteForever` is the one question before deleting for good, in the picker (on the
  footer's `InlineConfirm`) and the explorer (on its `ConfirmDialog`): "Delete “NAME” forever?"
  for one item, "Delete N items forever?" for more, then why (It won't go to the Trash / It
  can't go to the Trash here / nothing for Trash rows) and "This can't be undone."; the
  action is Delete Forever (Empty Trash: "Delete all N items in the Trash forever?", Empty
  Trash). Both confirms focus Cancel and draw the action red.
- Changes the explorer makes its own way come in as functions the picker leaves at their
  defaults: `trashes(paths)` (`fileops.trash` via `trashPaths`; the explorer purges in its
  Trash view), `renamesMany(paths)` and `renamesPacked(path, name, answered)` (inside archives, which only the
  explorer enters). Delete and rename call them, never a verb name.

## Zoom

- The window holds a `TextZoomKeys` (explorer window; the picker does not). A browser's row
  height, picture, tick, grid cell, detail columns, column limits and Just Now tile go through
  `FileBrowser.zoomed(size)`, so they follow `TextZoom.factor` with the text. `FilePicture`'s
  default size follows it too. The side column, path bar and preview pane keep their sizes.
- Per window, gone when it closes (as the preview pane's state), not remembered.

## Archives

- A row with `browsable` (a zip, 7z, tar.* ... file, not a link) opens as a folder where the
  browser has `entersArchives` (the explorer; the picker leaves it off, so it never answers a
  path inside an archive): double-click, Enter and the columns' one click `goTo` its path, and
  the columns view gives it the folder chevron. Only "Extract here" / "Extract to…" unpack it.
- Inside, `files.place.archive` is set (`inArchive`), `writable` is false (so `canChange` is),
  rename and trash refuse, folder rows take no drops, and rows drag with Copy only (a copy out
  becomes an extract job in core). The path bar gives the archive's crumb the archive glyph.
- With 2+ chosen, `startRename` (F2, the menu's "Rename N Items…") hands the paths, in the
  window's order, to `renamesMany` while `canRenameMany` (explorer/CONTEXT.md, "Rename many");
  the picker leaves `renamesMany` null.
- Rename (`startRename`, F2) works only while `canRename` (one chosen row, not searching, a
  folder that can change); menus disable Rename on the same flag. A new folder or file from core's
  reply is chosen, scrolled to once listed (`revealing`), and its row opens the inline name
  field (text, focus, selection) whether the row existed before the reply or arrives after it.
  The field selects the stem of a file, all of a folder's name. It saves on Enter and on focus
  out (a click elsewhere, a scrolled-away row, `goTo`/`goElsewhere`, which go through
  `renameAt("")`), sends nothing when the name is unchanged (so Enter right after New folder
  is free), and keeps `renaming` until core answers: a refusal shows in `notice` and leaves the
  field open in the error state (closed if the save came from leaving). Every start goes
  through `renameAt`, which saves an open rename first.
- `loading` is the folder's or the archive's; while it lasts with no rows, `FolderState` (the
  views' one empty state) shows, after `Pending`'s delay, a `ProgressRing` with the archive's
  `fraction`, or a `Spinner` when there is none (big folders). Archive errors are its failures
  in the danger tone.
- `FileLook` (`packed`) asks `files.unpack {preview: true}` before details, peek and page, and
  only for `image`, `textual` and PDF rows (core refuses past 64 MB): the rest show the row's
  facts without unpacking. `pictured`
  hands the pictures the unpacked path. `unpacked(paths, then)` is the same step for opening.
