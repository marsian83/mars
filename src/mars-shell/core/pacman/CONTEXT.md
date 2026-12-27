# mars-pacman

What more than one part of Mars reads of pacman, read one way: `vercmp` (pacman's version
order, checked against pacman's own test table), `Relation` and the repositories' packages.
Its users are the drivers module and the Store.

- `configured_repos`: `pacman-conf --repo-list`, in pacman.conf's order, each name once.
- `config_files(PACMAN_CONF)`: pacman.conf and every file its `Include` lines name, followed
  into included files. A glob `Include` is expanded as glob(3) does (`*`, `?`, `[..]` with `!`
  or `^`, `\` escapes, a leading `.` only matched by a pattern that starts with one), in its
  folder parts too; each folder a glob part lists, and each folder passed after the first glob, is
  in the list as well. Callers stamp these files' times to know when `configured_repos` would
  answer differently: a new matching file changes its folder's time, and a stamp too many only
  costs one more run of `pacman-conf`.
- `Relation::of("NAME[OP VERSION]")`: a depends, provides or conflicts entry split into name,
  `Bound` and version; `allows(version)` compares with `vercmp`.
- `for_each_desc(archive, each)`: every package's `desc` text in a sync db, read from a tar
  that is plain or compressed with gzip, zstd or xz, told apart by the first bytes (repo-add
  writes any of them; `.db` is a link to the `.db.tar.EXT`). Every gzip member, zstd frame
  (`ZstdFrames`, skippable frames passed over) and xz stream is read, not only the first. zstd is
  read by `ruzstd`, xz by the system's liblzma; libarchive is not used, because loading it sets
  the process's locale, and no other compression is read (none has a decoder in the build). An
  entry's name comes from a GNU long-name (`L`) entry or a pax `path` record before it when there
  is one, so a desc under a path over 100 bytes is still found. A tar that ends cleanly between
  entries (no end blocks) keeps what it read; one cut inside a header or entry is an error, and so
  is no bytes at all (`DamagedArchive::Empty`: an empty repo is still a tar of end blocks). The
  caller's error type takes `DamagedArchive` by `From`, so a reader with its own failures (the
  Store's desc fields) stops on them too.
- `desc::sections(desc)`: the `%KEY%` parts of a desc text, local or sync, in their order.
- `Record::of(desc)`: what Storage and Settings > Apps read of an installed package (version, size,
  reason, needs and provides by name); `answers_to` is its name and what it provides.
- `OwnPackages::read(pacman_db, list)`: what Mars is made of, `needed` and `optional`: from the installed `mars` package, else from
  the list a checkout wrote. Names only, without versions.
- `versions_in(db, wanted)`: name -> version of the wanted packages in one sync db
  (`SYNC_FOLDER/REPO.db`, `db_file`), through `for_each_desc`. A repo never synced is
  `is_missing_file`. Every byte of the db is read; callers keep the result while the files'
  times stay the same.
- `fixtures` (feature `test-fixtures`, and this crate's own tests): `sync_db` builds a plain
  sync db tar from names and versions, `desc_tar` one from whole desc texts, `long_named_desc_tar` one desc
  named by a GNU long-name entry or a pax record, for tests elsewhere.
