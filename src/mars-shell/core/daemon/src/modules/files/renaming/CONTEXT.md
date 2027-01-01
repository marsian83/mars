# files/renaming

Renaming many items at once (INTERFACE 3.1l `files.renaming*`, 3.1s `fileops.rename_many`).
The preview lives in `files`, the run is a `fileops` job; both name items with this folder's
code. Facts the code can't show.

## The run takes the plan the preview showed (shown_plans.rs)

- What the user sees is what runs. A finished preview keeps its `(from, to)` list (or its
  refusal) in `ShownPlans`, under its preview id and a `Revision`, before it publishes
  `ready` with that revision; `fileops.rename_many {preview, revision}` copies that list into
  the job. Nothing is named a second time: working the names out again at admission let a
  file added to a chosen folder in between shift every later number from what was shown.
- `ShownPlans` is one handle shared by the `files` and `fileops` modules (built in
  `modules/mod.rs`, like `trash_news`), because the plan is made in one and run in the other.
  Revisions count up across all previews; a stopped computation that finishes late never
  replaces a newer revision. A preview no longer followed drops its plan.
- Since the numbers are fixed in the plan, a chosen item gone by the run is a `gone` problem
  like any other, not a refusal.
- Rename jobs take no `retry` or `continue` (`JobKind::reruns_after_a_failure`): a rerun of
  the failed rows alone would number them differently. The user opens the sheet again.

## Names are bytes (namer.rs, checks.rs)

- Linux names are bytes, not text. `Item::name` and every new name stay `OsString` from the
  read to the job (`PlannedRename::to` goes over the wire through `wire_path`); only
  `shown_name`, rows and examples are lossy text. Case changes apply to the text runs of a
  name and step over bytes that aren't text (they end a word for title case); find/replace
  uses `regex::bytes`. Before this, a case-only change rewrote such bytes as U+FFFD.

## Ordering the run (fileops/folder_renames.rs)

- Folders are renamed after everything inside them (groups by folder, deepest first), so every
  planned path stays valid while the job runs. Within a folder a step waits while another
  step's current name is its target; chains run end first. When only cycles are left
  (a→b, b→a, longer), one item is set aside under the fileops swap name of its target
  (`.TARGET.mars-swap-JOB`), which frees its old name for the next.
- The swap mark, not `files.rename`'s `.mars-rename-N`, so a cut-off job is cleaned by the
  existing journal sweep: the folder is journaled (synced) before the first temp name goes in
  it, and on restart `.TARGET.mars-swap-JOB` goes to TARGET when free, else `TARGET 2`
  (`kept_both`). Named after the target, a cut-off cycle mostly lands on its new name.
- A step that fails keeps its name held, so steps waiting on it end as `exists`; a set-aside
  one (waiting, or failing its own last rename) goes back to its old name (or `NAME 2` if its
  partner took it). A step whose item is gone frees its name.
- Names are compared without case on vfat, msdos and exfat (mount table). A casefold folder
  (`chattr +F`) isn't detected: its case-only change meets `EEXIST` on the same dev+inode and
  goes through the temp name, as `files.rename` does.
- Undo items are `Placed {now_at, came_from, print}` with `undoes: rename`. An item inside a
  renamed folder is recorded under the folder's old path, so undo goes shallowest folder
  first. It runs them through the same executor (cycles again through temp names), touching
  only an item that is still the `same_item` (dev, inode, birth), checked before it is set
  aside too, so a partner replaced since is never hidden.

## Details (facts.rs)

- Photo facts are `files::photo::shot` (EXIF date taken, camera, size turned by orientation
  5-8), size from the PNG/JPEG header when EXIF has none. Song tags come from `lofty` with
  default features off: ID3v2 frames stored compressed aren't read (they need flate2).
- Only regular files whose name says image or audio are opened: a fifo named `.jpg` would
  block the reader.
- The cache (path, mtime, size) lives with the preview session and is shared with its running
  computation: a stopped computation may still finish a read while the next one starts.
- Examples for pieces the rule doesn't use read at most 8 files of their kind, so the Insert
  menu shows "Pixel 9" without reading the whole selection.

## Preview publishing (preview.rs)

- Every row is listed from the first publish; rows not named yet carry their old name. A list
  that grew as names streamed in jumped on every rule change while details were read.
- While a rule is worked out, the state is merged (`ready: false`, counts) and keeps the last
  `examples`/`have`, so the Insert menu doesn't empty while typing.

## Joining pieces (namer.rs)

- Joining works on the pieces, never on the joined string. A piece that is missing or comes out
  empty takes the typed separator beside it (spaces and `– - _ ,`) with it; typed spaces at
  either end of the whole name go; text from the old name is never trimmed. This beat a
  whole-string tidy run only when a piece was missing: the same typed space came out
  differently depending on whether a file had a camera, and the tidy rewrote the old name's
  own spaces and dashes.

## Name checks (checks.rs)

- Drives with Windows name rules: vfat, msdos, exfat, ntfs, ntfs3 and fuseblk (ntfs-3g).
  exfat-fuse shows as plain FUSE and gets none, as in fileops/CONTEXT.md "FAT targets".
- On those drives a device name (`util/windows_names.rs`) is a warning, not a bad row: Linux
  writes it fine and only Windows can't open it, so a name the list gets wrong costs a
  warning, never a refused rename.
