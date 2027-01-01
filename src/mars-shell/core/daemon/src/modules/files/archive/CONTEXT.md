# files/archive

Archives browse as folders: `/home/u/a.zip/dir/x.txt`. Facts the code can't show.

## The system's library does the format work

- Every format is read by libarchive (the library bsdtar, pacman and the desktop's archive
  tools use): zip, 7z, tar and tar.gz/xz/zst/bz2/lz4, rar, iso, cpio, cab, ar/deb, rpm, xar.
  We never parse a format ourselves.
- libarchive is `dlopen`ed (`util/libarchive.rs`), only inside the helper child. Linking it
  into mars-core would cost the resident daemon ~1.5 MB PSS and 19 libraries it never uses.
- No crate is used: the ones that wrap libarchive open archives through a read callback,
  which makes libarchive read a zip as a stream (the whole file) instead of its central
  directory.
- The tools' text listings are not parsed: `bsdtar -tv` escapes newlines ambiguously and
  prints minutes, `7z l` turns a newline into `_`.

## Untrusted bytes stay in a child

Listing and extraction run in `mars-core helper` children (`util/helper.rs`), ops
`archives.list` and `archives.extract`. A crafted archive can crash only that child; the
listing then shows the archive's `error`. Each call gets its own child that exits with the
call (extraction changes the child's working directory, so two can't share one).

## Locale

Rust never calls `setlocale`, so libarchive runs in "C" and returns NULL for every zip name
flagged UTF-8 that isn't ASCII. The child sets `LC_CTYPE=C.UTF-8` once; names then come
back as stored. Zip names without the UTF-8 flag that aren't valid UTF-8 are CP437 (what
DOS-era and Windows zip tools wrote); other formats show them lossily. libarchive's own
`hdrcharset=CP437` option is not used: it would also re-decode the UTF-8 names Linux zip
tools write without the flag.

## Names

- Split on `/`; empty and `.` parts dropped; a leading `/` dropped (listed under the
  relative name); any `..` part, or a name under an entry that isn't a folder (a symlink
  followed by `link/x`), is skipped and counted in `skipped`.
- The same name twice: the last one wins, as tar extraction does.
- A path into an archive (`path::split`) whose inner part has an empty, `.` or `..` part is
  not inside an archive, so `files.unpack`, extract and edit jobs never see one. Inner-path
  `parent_of`/`name_of`/`joined` live in `path.rs` only.
- Folders missing from the archive are made from the paths below them.

## Single compressed files

`SINGLE_STREAMS` (gzip, bzip2, xz, zstd, lzma, compress, lz4) are not browsed: one stream has no
folder. They are unpacked, by `fileops.extract` only (never by Quick Look, thumbnails, the
picker or `files.unpack`), through the same `archives.extract` child, which gets `stream_as`:
the output name, made by the core from the compressed file's own name (`path::unpacked_name`:
`notes.txt.gz` -> `notes.txt`; the name stored inside the stream is never read; a name that
would leave nothing usable keeps its whole name, so keep-both numbers it). The child opens it
with libarchive's raw format (`archive_read_support_format_raw`, which `format_all` leaves out)
and refuses a file whose filter pipeline is empty, since raw alone would copy any file. The
size is not declared by a raw entry, so only the whole-extraction bomb limit applies. A
tar.gz and the other tars keep browsing (their canonical type is not in the list).

## Extraction safety

libarchive's disk writer with `SECURE_NODOTDOT | SECURE_SYMLINKS | SECURE_NOABSOLUTEPATHS`
refuses climbing names, absolute names and writing through a symlink an earlier entry made;
refused entries are counted (`refused`), the rest go on. Paths are rewritten relative to
the target folder by our own name rules first. Symlinks are written as links. Modes are
kept without setuid/setgid (no `EXTRACT_PERM`), times are kept.

A tar stores a hard link as a name without contents, and the listing shows it as a file. When
the picks leave out the file it links to, the archive is read a second time: the contents land
under the first picked link's name and the other links are made to that one. A link whose file
can't be found counts in `lost_links`.

Bomb guard: an entry stops past its declared size; the whole extraction stops past
`unpack::bomb_limit` (1000x the archive's size), the one limit `files.unpack` and extract
jobs both pass: `bomb`.

## Lifetime (zero idle cost)

- The index is built when the first folder inside an archive is followed, shared by every
  topic on that archive, dropped with the last. The archive's folder is watched while the
  index lives; a write or rename of the archive's name re-reads it.
- tar.* must be decompressed whole to list (a 263 MB tar.gz: 4.7 s; zip of the same files:
  0.7 s, 7z: 0.16 s): `files.place.archive.loading` with `fraction` meanwhile, and each note
  from the child is added to the index at once, so the folders met so far list while it reads.
- The child sends entries in notes of up to 2,000 (or every 250 ms), each entry a short
  array `[name, kind, size, modified_ms, encrypted]` (keys per entry nearly doubled the bytes
  the core parses).
- Every note of every archive op (list, extract, rebuild) is one `ArchiveNote` (note.rs):
  `fraction` (share done, 0-1), plus `entries` and `format` when listing. Child and readers
  both go through it, so a renamed key can't split them; a note that doesn't parse is
  logged (`fraction` defaults to 0, so a listing note never loses its entries). Extract
  notes the share of the archive file read, the 7z tool path the percent 7z prints with
  `-bsp1` (stdout holds only progress, `-bso0`; only the first word of each `\b`/`\r`
  update counts, so a name like `50% off.pdf` isn't one). Both go through `note::Ticker`:
  at most every 250 ms and only when the share grew, ticked per entry (skipped ones too) and
  inside a long entry. Both end with 1.0.
- Measured (release, 83k entries): first rows 0.11-0.27 s for every format; whole index zip
  0.65-0.8 s, 7z 0.45-0.6 s, tar.gz 3.5-4.1 s, tar.zst 1.4-1.6 s; building the index in the
  core ~0.25 s of that. Child PSS while listing 9-35 MB; the child is gone right after.
  Keeping the index in the child and serving folders on request would save ~0.3 s once per open
  but keep a 20-35 MB process alive while the archive is browsed, so the index lives in the
  core and only while followed.
- `files.unpack` copies one entry to `RUN/IDENTITY/` under one of the two roots in "Where copies
  land" (IDENTITY is `Fingerprint`'s `DEV-INO-BORN-SIZE-MTIME`; read-only file) for apps,
  previews and Quick Look. It is unpacked into a fresh
  `.unpacking-N` folder beside it and renamed into place whole, so a second unpack of the same
  entry never hands out a half-written file; the staging folder goes on every exit. The copy
  folders made are kept per archive (`Archives::made`) and removed when the index is dropped,
  when the archive is written to (any watch event besides ATTRIB, e.g. CLOSE_WRITE: all of them
  go at once, even if the mtime was put back), when a re-read's listing names a new identity, or,
  for an archive no folder follows, at the next folder close. An ATTRIB-only change (chmod,
  xattr) keeps them; touch changes the mtime, so the name, and drops them. An entry that
  already has its copy makes no staging folder. An app that reopens the file after that finds it gone.
- Leaving an archive's folder or re-reading it drops its `Reading`, which kills the listing
  child (and so its `7z`) instead of letting it decompress to the end; an unpack's child dies
  with its future the same way (`StopsOnDrop`).

## Passwords

- libarchive reads ZipCrypto and WinZip AES zips with a passphrase; it can't read encrypted 7z
  (neither encrypted headers nor content). Those go to the `7z` tool (`sevenzip.rs`), chosen by
  the file's 7z signature, only once a password is known. The tool's listing (`l -slt`, run with
  `TZ=UTC0` so times read as UTC) turns a newline in a name into `_`; that loss is accepted for
  this one case. Its extraction lands in `.unpacking-HEX` (random, so no entry can have the
  name) and the picks are moved out; that folder is removed on every exit. Bomb guard: `RLIMIT_FSIZE` caps each file (the tool dies of
  `SIGXFSZ`), and a watcher thread sums the bytes under it every 250 ms while `7z`
  runs (and once after; a walk that takes long spaces the next one out to 4x its time; an
  unreadable folder is skipped) and kills it past the limit: `bomb` either way. `7z` rewrites a stored
  absolute link `/etc` to `<into>/.unpacking-HEX/etc`; links are put back to the stored target
  after the moves, at their landing places, so a move never resolves through a restored link. `7z` runs with `stop_with_core`.
- The password reaches the child in the call's arguments (the helper's pipe) and `7z` on its
  stdin, never a command line: `/proc/PID/cmdline` is readable by every user here.
- Browsing: an `encrypted` listing or unpack adds a `files.archive_password` prompt owned by
  `files`; the answer lives in that archive's entry in `Archives` and is dropped with its index.
  A wrong one asks again with `error` and a rising `failed`. Unpacks wait on the prompt.
- Asked once: a password that opened the listing or an unpack is also put in `Unlocked`
  (`unlocked.rs`), the one in-process map `files` and `fileops` share, keyed by the archive's
  `util::fingerprint::Fingerprint` (read through links; the child reads it while listing, so
  the core never does) and found by `unchanged`, so a rename or chmod keeps it. It leaves with the index (or a re-read: a changed archive is a new identity). An edit job's rebuild moves an entry to the new
  identity (`carry_over`) only when one is still there, so a closed archive's password never
  outlives its index. Extract
  jobs look there first and ask (prompt owned by `fileops`, with the job's `window`) only when
  it isn't there or no longer opens the archive. It never reaches a client or the disk.

## Where copies land

`unpack::CopyRoots`: an entry the index says is at most 64 MiB goes under
`$XDG_RUNTIME_DIR/mars/files/archives/RUN/` (tmpfs, RAM); a bigger or unknown one under
`$XDG_CACHE_HOME/mars/files/archives/RUN/` (disk), so a large file never fills the runtime dir
Wayland, PipeWire and D-Bus share. Dev and test profiles use `--dir`'s `memory/` and `disk/`.
The index's size is not trusted: an extraction into memory is capped at 64 MiB, and one that
trips the cap runs again on disk with the usual limit (`too_big` only for a preview past its own);
its empty memory folder goes, and a later request routed to memory takes the disk copy if the
disk run has one. A memory run that can't be claimed sends the unpack to disk too.
- RUN (`PID-NANOS-N`, never reused) is claimed on first use: made as `.starting-RUN`, its lock
  created as `lock.new`, `flock`ed, renamed to `lock` (so `lock` is never seen unheld), then the
  folder renamed into place, so a run folder always has a held lock while its core lives. A
  failed claim isn't kept: the next use tries again. The lock, not the pid, says a run is alive (pids are reused, and the
  disk root outlives a reboot).
- At start a one-shot thread removes, in `files/archives/` only, every folder whose `lock` it can
  take or that has none (a dead run, the old `DEV-INO-SIZE-MTIME` layout). Held locks,
  `.starting-*` folders without a `lock` yet, a `lock` that isn't a regular file (opened
  `O_NONBLOCK`, so a FIFO can't hang it), files, links and anything it can't open stay. Each
  root is swept once per process (`Run::swept`); the first claim waits for it.
  Staging folders `.unpacking-N` live inside the run folder; a taken number is skipped.

## Edits (rebuild.rs, op `archives.rebuild`)

- The system's tools write every format: `7z` for zip and 7z, `bsdtar` for tar.*. Both run in
  the helper child (background slice) with `stop_with_core`, so killing the helper on cancel
  kills the tool. Writable is one answer, `Tool::writing`, made in the child from what
  libarchive read: its format code (zip, 7z, tar family) and filter codes (none, or one of
  gzip, bzip2, xz, zstd, lz4, lzip, lzma, compress). The listing's `done` carries it as `tool`
  (null: read-only); the place's `writable` and the edit job both read it, and admission
  doesn't judge the kind. An unknown filter (lrzip, uuencode, ...) is read-only, so a tar is
  never rewritten with another compression. rar has no free writer; iso, deb, rpm, cpio and
  cab stay read-only. Signed packages (apk, jar, xpi, ipa, aab, by suffix) browse but list with
  `tool` null: a rebuild would break their signature. cbz and epub stay editable.
- The child opens the archive without following links and refuses with `changed` unless its
  `Fingerprint` is `unchanged` from the one the job read.
- 7z: `d`, `rn` and `a` change their archive in place (a temp file renamed over it), so the
  child first copies the archive into the work folder (with progress) and runs them on the
  copy. Peak disk use is the copy plus a temp of the new size, so the job asks for twice the
  archive plus twice what it adds (staged copies too); tar needs once the archive. `-spd` keeps
  names from being wildcards, `--` keeps them from being switches, `-snl` stores links as
  links. The password goes on stdin, three times (7z asks once to open encrypted headers and
  again for the new entries); `-p` with no value would mean an empty password. New zip entries
  get AES-256. A 7z with encrypted headers keeps them.
- tar: one `bsdtar -c -P` reading the old archive as `@-` (the checked fd on stdin), the
  filter the listing read, threads on for xz and zstd. `-P` keeps every old name as stored
  (absolute ones too). `--exclude` would also
  drop added files of the same name, so removes, renames and the staged folder's prefix are
  all `-s` rules: removes map to an empty name (skipped), renames keep a leading `./`.
  Patterns are basic regular expressions anchored at both ends, matching any lead of `/`s
  and `./`s; `\ . [ ] * ^ $` are escaped, and `~` and `\` in the new name. Removes leave link targets alone (`HS`), renames also
  rename hard link targets (`S`).
- Edits name entries by shown name, so each index node keeps its `Spelling`: how its stored
  name differs from the shown one (`AsShown`; `Led` by `/`s or `./`s; `Altered`: doubled
  slashes, `.` parts, names not stored as UTF-8). 7z matches only `AsShown`, the tar rules
  `Led` too; an edit whose entry, or any entry below it, the tool can't match is refused
  (`failed`), a Replace of one keeps both and records a `failed` problem naming the free name
  the incoming item was added under.
- After the tool, the child lists the new archive and fails (`failed`, nothing swapped in)
  when a removed or renamed name is still there or a new name isn't: the tools exit 0 on a
  name that matched nothing.
- Progress: the 7z copy, each 7z pass and the check after are equal shares; within a pass,
  the bytes the tool has written in the work folder against the expected size (the old
  archive plus what is added); the tools' own output is not parsed.
- The listing's `done` also says `header_encrypted` (it went through the 7z tool), so a
  remembered password keeps `-mhe=on` and skips the test unpack.

## Compress (compress.rs, op `archives.compress`)

- `bsdtar -c --format zip`, not `7z a`: 7z opens a named pipe inside a folder for reading and
  hangs there for good (it ignores SIGTERM too); bsdtar leaves pipes and sockets out with a
  warning. Every name goes in as `./NAME` (a leading `@` would read another archive, a `-` a
  switch) and the `./` is dropped by an `-s` rule.
- bsdtar exits 1 when it left something out, and how much it left out depends on why. A pipe,
  socket or device the zip writer refuses is that item alone (its line says the path twice:
  `p/pipe: p/pipe: zip format cannot archive named pipes`), and so is a passed item gone before
  the start (`./NAME: Cannot stat: ...`). Any other failure can cut more than it names: a file it
  can't open (``Can't open `NAME'``) ends the whole walk, and a `Cannot stat` inside a folder
  drops the rest of that folder unnamed. So a run that exits 1 counts only when it printed at
  least one line and every line is one of those two shapes about a passed name (matched on
  bytes, since a name need not be UTF-8); each comes back in `skipped`.
- Either way the zip must end with its end-of-central-directory record (bsdtar writes no
  comment): libarchive's streaming reader lists a zip cut off before its central directory
  without an error, so a listing alone can't tell. Then it must list at least one entry.
- Under `C.UTF-8` bsdtar marks every name UTF-8 and stores one that isn't as its raw bytes:
  unzip and 7z take it back byte for byte, Python's `zipfile` refuses the archive.
- Progress is `rchar` of the tool's `/proc/PID/io` against the scanned bytes: the tool prints
  no progress of its own, and the bytes written are compressed.

## FUSE and network mounts

On FUSE and network mounts the folder read finds the archive
in its helper, and listing and unpacking run in helper children with a time limit on the
planning; an extract job splits its paths there through `archives.split`. Its own writes into
`into` still run in the job's thread. Edits there answer `read_only`.
