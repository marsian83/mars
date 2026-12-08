# panels/explorer: the file explorer's windows

Contract: `core/INTERFACE.md` 3.1q `explorer`; core half: `core/daemon/src/modules/explorer/`.

- `ExplorerApp` is the root of `mars-ui --app files` (app id `com.marslinux.files`), its own
  process, not the shell's. An `Instantiator` makes one `AppWindow` per window from a
  `ListModel` of keys; what each window was asked for (folder, chosen paths) sits in
  `asked[key]` and is read once at creation. A closed window's row is removed on the next tick
  (never from inside its own `closed` handler); only the removal that empties both models
  calls `leave()` (a key already gone does nothing), which says `explorer.leaving` and quits
  on core's answer. An `explorer.show` that arrives while leaving (core sent it before it saw
  `leaving`) opens nothing here: it goes back to core as `explorer.show`, which holds it and
  starts a new process once this one exits. Each close queues its own closure (`forgetSoon`):
  `Qt.callLater` folds calls to one function and would keep only the last of two windows
  closed together.
- Window tokens are `files-PID-KEY` (`ExplorerApp.tokenOf`): core keys undo stacks and asks by
  token, so a new process must never reuse an old one's. `explorer.ready {windows}` hands core
  the prefix.
- On every connect it says `explorer.ready`: the ui client subscribes its topics before it
  announces the connection, so core's events can't arrive before `explorer.events` is followed.
- `items` open one window per parent folder with those files chosen; `properties` open one
  Properties window for all of them. A `trash:` folder opens on the Trash view.
- Each window hosts the shared `panels/files/FileBrowser` in its open mode and reports the
  folder it shows with `explorer.went` (core remembers the last one). Activated files go to
  `spawn.open`. Nothing from `panels/files/picker/` or the browser's pick-side props is used.

## Clipboard

- Cut, Copy and Paste go through the system clipboard, so files move between the explorer
  and other apps both ways. `fileops.clip` gives the bytes, `Shell.offerFiles` sets them as one
  selection (plus the picture itself when one image is copied, so chat apps paste the image).
  Paste reads the file types the clipboard offers (`Shell.clipboardFiles`), asks
  `fileops.clipped` for paths, and starts `fileops.copy` or `fileops.move` into the folder.
- After a cut is pasted, `ClipboardCuts` (one per process, on `ExplorerApp`) follows
  `fileops.jobs` only while such a move runs. When it ends `done` with no problems, the
  clipboard is cleared if it still holds the same offer, whichever app made it; any other end
  leaves it, so the cut can be pasted again.
- `wl_data_device.set_selection` wants the serial of an input event the window got. Hyprland
  0.57 doesn't check it (other compositors do), so the offer is still set when core answers a
  key press or menu choice, while that serial is fresh.
- `Shell.offerFiles` marks its `QMimeData` with the types, picture path and a unique mark it
  was made from (the mark is also offered as a type); `Shell.ownFilesOffer` gives them back
  while this process still owns the selection. Leaving sends them in `explorer.leaving`, so the
  resident shell keeps the copy pasteable (core explorer CONTEXT, "Leaving with a copy"),
  unless `ClipboardCuts.moving` says this process is pasting that very cut. `leave()` runs once
  (`leaving`), however many close paths call it. It quits once core has answered every call
  sent while leaving (`askBeforeQuit`: `leaving` and any handed-back `show`), or after 2 s
  (`quitAnyway`) if core hangs.
- `ClipboardCuts.clearAfter` also says `explorer.pasting {job, types}` as the move starts, so
  core drops a kept cut once its move ends even if this process quits or crashes first.

## Name clashes

- `ClashQuestion` reads `ExplorerJobs.askingIn` and asks about the oldest job of this window (`window`
  is the window's token, matched by `ExplorerApp.asksIn`) that is `asking` with a `clashes` ask: one `WindowDialog` per job,
  as the shell's other in-window questions look. Skip / Replace / Keep both answer `all`;
  Stop (leading side, beside Compare…) and Escape send `fileops.cancel` (nothing is written
  before the answer). A press outside does nothing (`scrimDismisses: false`): a stray click
  must not end a job. In the Compare list Escape and Cancel go back to the question. It closes itself when the job leaves `asking`, and the next asking job opens it again.
- Keep both is the first focus and the one primary (filled accent) button; Replace is plain.
  Enter on a question that appeared under the pointer must not send files to the Trash, and
  the button that looks like the default is the one Enter presses.
- One clash names the file in the heading (the row's `name`, relative to the source folder)
  and shows both sides' size and date under it ("Here: … · Incoming: …", newer marked).
- It follows `fileops.clashes/JOB` while it shows (the heading needs to know whether every row
  is a name the drive can't hold; then Replace goes and Keep both reads "Change names").
- Compare widens the same dialog into `ClashCompare`: each row ticks Existing and/or Incoming.
  Existing only is `skip`, Incoming only `replace`, both `keep_both`; unticking the only ticked
  side moves the tick across, and a row that isn't `replaceable` can't drop Existing. The first
  ticks: Incoming when the incoming file is newer, else Existing. Continue sends `each`.
  A tile that takes keyboard focus scrolls its row into view.
- Clash `modified` is in ms, as on file rows. Pictures: the browser's own row when the
  path is listed in the window (its `thumb`), else the file decoded by `FilePicture` for the
  formats file rows mark `image`, else the kind's glyph.

- A question of a closed window moves to the newest open window of the process
  (`asksIn`: a token with this process's prefix that no open window has). With no explorer
  window left, it waits for one while Properties windows keep the process; when the process
  leaves, core cancels it (fileops CONTEXT "Clashes and answers").

## Keys

- The window's file keys (Ctrl+C/X/V, Ctrl+Shift+C, Ctrl+N, Ctrl+Enter, Ctrl+Z, Delete,
  Shift+Delete, Alt+Enter, Ctrl+P) are
  `Shortcut`s with explicit sequences, all off while `keysTaken` (the confirm, clash or
  password dialog or the window's menu is up). Ctrl+N, Ctrl+Enter and Ctrl+Shift+C are also
  off while a text field has focus (`typing`): a field keeps Ctrl+Enter as Enter and Ctrl+N
  as a list step. Ctrl+P is also off in Columns, where the menu
  shows Preview pane disabled. Not `StandardKey`: on Linux Cut also means Shift+Delete, Copy
  Ctrl+Insert, Paste Shift+Insert. A dialog is an item, not a modal popup, so nothing else
  stops a window shortcut under it.
- Shift+Delete asks `DeleteForever`'s question in the `ConfirmDialog` anywhere a Delete could
  trash: `fileops.purge` in the Trash view, `fileops.delete` elsewhere. Delete goes through
  `fileBrowser.trashChosen` → `trashes` → `trashOrPurge`: `fileops.trash` with the window, or in
  the Trash view the same purge question.

## New windows and paths

- Ctrl+N opens a new window on the shown folder (the Trash view as `trash:`; Recents, which has
  no folder, as `FileBrowser.homeFolder`); Open in New Window (Ctrl+Enter, offered when every
  chosen item `FileBrowser.opensInNewWindow`: a folder, not in an archive or the Trash view) one
  per chosen folder; a middle-click (`NewWindowTap`) on such a folder in the list, grid or
  columns, or on a sidebar place, opens it in one (`FileBrowser.newWindowAsked`, which the
  picker leaves unanswered). All go through `ExplorerApp.openFolders` → `show`, so a request
  while leaving still goes back to core.
- Copy Path (Ctrl+Shift+C, the menu, Properties' copy glyph on Where) is
  `ExplorerApp.copyPaths`: one path per line through `clipboard.copy {text}`, the folder's own
  path on the background. Text is `Shell.shownPath`: the path itself when it is UTF-8, else its
  display form (U+FFFD for bad bytes), which may not name the file. Not offered in the Trash
  view or inside archives; disabled on the Recents background (no folder). No "copied" note:
  the window has no toast.

## Properties

- `PropertiesWindow` is its own `AppWindow`, one per request (Alt+Enter, the menu's last item,
  `explorer.show {properties}`), kept by `ExplorerApp` beside the browser windows; the process
  leaves when both lists are empty. Its min and max size are equal and set before mapping
  (Hyprland reads size hints only then): the size is fixed (`propertiesHeight`, or
  `propertiesSeveralHeight` for several items) and the page scrolls when text zoom needs more.
- The facts are fixed `PropertiesFact` rows, each hidden while its value is empty, so a
  `props.size` tick (every 250 ms during a walk) changes only the value texts.
- `props.details` is asked again after every change: the window shows the file as it is, not
  the choice made. `files.details` gives the kind text and picture size; `props.size` streams
  the size while the window shows (the walk stops when it closes). Its `folders` counts what is
  inside the named folders, not the folders themselves.
- Access is edited for one item only (several items show facts only), and only for the
  user's own files; links show no access rows (`props.permissions` skips them). The ui never
  reads or builds mode bits: core sends `kind`, each class's `access` level and `runnable`,
  and takes a level (`set {who, level}`) or `runnable`. The rules (folder execute follows
  read; running goes to the owner and whoever reads) are core's (props CONTEXT).
- "Apply to everything inside" asks first in the window's own `ConfirmDialog` with the count
  from `props.size` ("Change access for 4,212 items inside “src”?", "everything" while
  counting), then starts a `fileops.permissions` job tagged with the opening browser window's
  token, so it shows with that window's jobs and has the job's undo. It sends the folder's
  three levels; core gives files those levels (files that ran keep running) and folders
  execute wherever read is. While the job runs, a `JobRow` under the Apply row shows its
  progress and Stop (`PropertiesAccess` follows `fileops.jobs` only then); its end replaces
  the row's sub ("Applied to N items" or "Stopped before the end", then "; N items couldn't be
  changed" when some were refused).
- A trashed item (rows from the Trash view, which carry `trash`) shows its original name as
  the title, "Was in" (`original_folder`, full path on hover) and "Deleted" in place of Where
  and Opened, and no access rows.
- The title is a `WrappedName` over two lines, cut in the middle so the extension stays.

## Menu

- `ExplorerMenu` builds no file menu: it is the window's verbs, handed to `FileMenu` as the
  browser's `fileVerbs` (files/CONTEXT.md), plus the view menu (`moreChoices`).
- Open with reads `ExplorerApp.openWith` (`OpenWithApps`, one per process). Right-clicking one
  file asks `handlers.list` for its type (the answer stays until another type is asked, so the
  same type shows its apps at once); `handlers.all` is fetched only when the answer's
  `apps_stamp` differs from the stamp of the list held (first use, or the installed apps
  changed: core rereads `.desktop` files when an `applications` folder's mtime moves). Nothing
  is fetched while no menu opens.
- Rename is offered only while `browser.canRename` ("Rename N Items…" while `canRenameMany`); Paste only while the folder can change
  and the clipboard holds files; Cut and Move to Trash are off in a folder that can't change
  (Recents and search rows, whose folders vary, keep them).
- Compress (“NAME” for one, N Items for several) is one `fileops.compress` job: a zip beside
  the chosen items. Offered in a folder only (not Recents, search or inside an archive, where
  the chosen items may span folders) and off where the folder can't change.

## Drives

- Drive rows are `PlaceRow`s (panels/files), so a copy to a drive shows its arrival ring.
  Eject (or Disconnect, also on a right-click or the Menu key) turns the row's eject glyph
  into a `Spinner` until core answers.
  `busy` asks in the window's `ConfirmDialog`: "“USB” is in use", naming `detail.apps`, with
  Try Again; other refusals go to the notice line.
- A window whose folder is on a drive that leaves `drives.list/all` (or stops being mounted)
  goes Home and its status line starts with "“USB” was disconnected" until the next move.

## Servers

- `ServerConnect` is the window's one sheet for network shares, opened three ways: Ctrl+K and
  the sidebar's "Connect to Server…" row (always under Network) show the address page
  (`ServerAddress`, with `drives.servers` as Recent, followed only while that page shows); an
  address typed in the path field (`files.resolve`'s `address`, through `FileBrowser.connects`)
  starts the connection at once.
- One connection per window: the sheet sends `drives.connect` with the window's token and
  follows `drives.connecting` only while it waits, showing the row whose `window` is its own.
  The row's `ask` picks the page: `login` (`ServerLogin`: the fields the ask names, a guest
  check when it takes guests, the Remember choice when gvfs can keep the password),
  `question`, or the spinner while gvfs works. A rising `failed` shakes the card.
- A `question` shows gvfs's own choices as its buttons (the first one primary), in place of
  Cancel. Cancel, Escape and the window closing send `drives.cancel {window}`: by window, not
  id, so a sheet dismissed before its first row arrived still ends its connection. A press
  outside dismisses only the address and connecting pages, never one with a password or a
  question on it.
- Remember starts on Always (core's own default, for a caller that says nothing, is never).
- The reply moves the window into the share's folder and closes the sheet, unless the sheet
  was dismissed meanwhile; a refusal puts the address back in the field with core's message
  under it; `canceled` says nothing.

## Drops

- `FileDrops.actionFor` gives `""` when the drop would change nothing (onto itself, a move into
  its own parent) and `refused` when the target won't take it (into its own inside,
  an archive into itself, the Trash for a copy-only drag or a trash). Copy and move also need
  the target to take files: the window's own folder by `canChange`, an archive by
  `archiveWritable`, any other folder by `files.check_name {folder, name: ""}`'s `writable`,
  asked once per hovered target. A refused target doesn't light up (the window sets the
  browser's `refusedOver`, which `FileCarry.hot` leaves out) and the drop does nothing.
- The drag says nothing about move or copy: the drag picture is fixed when the drag starts and
  a window-drawn sign trails the compositor-drawn picture by a frame or two, so there is no live
  action sign. The lit target is the only hint.
- Alt and Ctrl+Shift (Qt's link keys) can't be told from a plain drag: `FileCarry` proposes
  Link as its "let the target decide" default, so the plain drag's action applies.

## Trash view

- Restore, Delete forever and Empty Trash act on the view's rows (`trash`, `trash_name`,
  `device`, `inode`, `born` from 3.1n). Restore clashes come back as the job's `clashes` ask, so the
  window's `ClashQuestion` answers them as for a copy.
- Delete forever (menu, Delete, Shift+Delete) and Empty Trash (footer, background menu) ask
  first through `DeleteForever` in the window's `ConfirmDialog`: neither has an undo.

## Archives

- A chosen archive (`browsable` rows) gets Extract here (disabled where the folder can't
  change) and Extract to…, one `fileops.extract` per archive; progress, clashes and undo are
  the job's, as for a copy. Extract to… asks the shell's picker (`files.pick` mode `folder`,
  starting beside the archive) and extracts on its answer; a cancel says nothing.
- Inside an archive the menu is Open, Open with, Copy and Extract to… (the background: Extract
  all to…, Show hidden files). Open and Open with run `files.unpack` first and hand the
  unpacked paths to `handlers.open`. Cut, Trash, Properties and Paste are not offered and their
  keys do nothing there.

## Archive passwords

- `PasswordQuestion` is the window's sheet for `files.archive_password` prompts: one with a
  `window` (an extract job's) shows in that window; one without (browsing, `files.unpack`) in
  every window whose folder is inside that archive. It follows `prompts` only while the window
  is inside an archive or has an extract job running.
- Unlock sends `prompt.answer` and clears the field at once; the text is never kept or logged.
  A rising `failed` shakes the card (`WindowDialog.shake`) and core's `error` shows in red.
  Cancel, Escape and a press outside send `prompt.cancel`; the sheet closes when the row goes.

## Progress

- `JobDetails` answers the browser's `progressAsked`: the window's `Menu` with `overChoices`
  holding `panels/fileops/JobList`, under the progress line or ring that was tapped. A row asks
  for its job; a ring for every running job whose `into` is one of that place's destinations.
  The asked job stays while it runs or waits for the user (`JobList.runsOrWaits`: an ended row
  with an `outcome`), so a copy that ends with problems shows them and Try Again in place; the
  card closes when the job is gone or ends clean.
- `ExplorerJobs` (one per process, on `ExplorerApp`) is the only follower of `fileops.summary`
  (the rings' `destinations`) and the windows' only follower of `fileops.jobs`, which it
  follows only while `summary.active` or `summary.troubled` is above 0. Windows read views of it (`askingIn`,
  `extractingIn`, `live`). `ClipboardCuts` and `ForeverOffer` follow `fileops.jobs` on their
  own while they wait for a job's end: the last row of an ending job can come after `active`
  drops, and `Topic` shares one subscription per name, so this costs nothing extra.

## Undo

- Ctrl+Z calls `fileops.undo {window}`: core picks the newest undoable action of this window
  (jobs, and New folder and New file, which `FileBrowser.makeHere` sends as
  `fileops.new_folder`/`new_file` with its `windowToken`). Nothing is kept in the ui.
- `ExplorerUndo` hands its own undo jobs and the trash jobs `ExplorerMenu.trash` and
  `FileDrops` start (`trashStarted`) to a `ForeverOffer` (panels/files), which follows
  `fileops.jobs` only while one runs (through `JobEnds`). When one ends with a `forever` token (`no_trash_here`
  items: a network, FUSE or virtual place, which has no Trash), `DeleteForever` asks in the
  window's `ConfirmDialog` ("Delete “NAME” forever?" / "Delete N items forever?", N =
  `trashless`, "It can't go to the Trash here."). Delete Forever spends the token: `fileops.undo {undo: forever, window}` (core deletes only
  items still the same, once, for this window only). Plain `no_trash` refusals (already in
  the Trash, holds the Trash, read-only drive, no mounted drive) stay row problems and are
  never offered for deletion. Two questions at once queue in `ConfirmDialog`.
- `FileDrops` offers no Move to Trash for a listed trash, anything inside one, or a folder
  holding one (`trash.summary/all` `trashes`, via `TrashPlace.trashes`).

## Rename many

- 2+ chosen and Rename (menu, F2) opens `RenameMany`, a `WindowDialog`, through the browser's
  `renamesMany`. It is offered where Cut is (`canRenameMany`): a folder that can change,
  Recents, search; not inside archives or in the Trash view. The paths come in the window's
  order, which is the order numbers count in.
- Core works out every new name (INTERFACE `files.renaming`). The dialog follows
  `files.renaming/ID` and `files.renaming_state/ID` only while shown, to the end of its leave so
  the card doesn't empty as it fades (ID: window token, `-rename-`, the opening's count) and sends `files.renaming_set` `renameSettleMs` after the last
  change. The client subscribes on the next tick, so the call at open can reach core first; core
  keeps the rule and starts on it when the topics are followed. `Topic.ready` notifies on every
  change, so nothing may send from its change handler (that looped once, thousands a second).
- The field's `pieces` are the rule's pieces as sent (a pill's entry holds the contract's keys and
  defaults, from `freshPiece` only, which an emptied number box falls back to; empty runs are
  dropped). `hidden` is the window's show-hidden setting.
- Rename waits for a ready state for the rule last sent, with no bad row, error or cap and
  something changing, and no refusal in the footer: a refused `renaming_set` leaves the last
  rule's preview up, so it would rename by a rule nobody saw. `fileops.rename_many` sends the
  preview id and the `revision` of the state on screen, so core runs exactly the names shown,
  and the window token, so Ctrl+Z undoes the whole batch.
- Enter while a preview is still owed (the settle wait or an unanswered send) sends it at once
  and runs when it settles (`runWhenShown`), unless it then shows a bad row; any further edit
  drops the wish. Dropping Enter until the preview caught up made people press it twice. Its start clears the choice (those paths are
  gone) and closes the dialog; a refusal stays in the footer line until the next change is
  answered. The button counts what the ready preview changes, so typing doesn't flip its label.
- A pill opens the dialog's `pieceMenu`: a `Menu` whose `overChoices` are the piece's settings
  (`PieceSettings`) and whose one choice is Remove. The date's "Looks like" is a second Menu over
  it; it is first opened after the piece menu, so it stacks on top. The popover shows a copy of
  the piece (`pieceShown`), so Remove doesn't swap its contents while it fades. Escape closes the
  top menu, then the dialog. Enter in a settings field puts the popover away.
