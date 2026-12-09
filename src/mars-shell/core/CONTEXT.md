# The core workspace

mars-core (the daemon), its protocol crate, mars-core-ctl and the benchmarks. Build trees live
outside the repo: run cargo through the Makefile, or with
`CARGO_TARGET_DIR=$HOME/.cache/mars/core-target` (README.md).

## Dependencies and why each is here

- Versions match `src/mars-inbox/Cargo.lock`, so both daemons build the same crates.
- `mars-core-proto` and `mars-core-ctl` depend on std and serde only: ctl runs from key
  bindings and timers and has to start fast.
- `serde_json` with `float_roundtrip`: Claude's seen times are compared as floats with what the
  Python wrote.
- `rustix`: inotify, pidfd, the parent-death signal, the uid; thin syscalls with no libc
  wrappers to own.
- `zbus` (+ `futures-util` for its signal streams' `StreamExt::next`): notify's D-Bus server on
  the session bus (the module's own connection), and the read-only clients elsewhere.
- `regex`: notify's one-time code detector and body sanitiser, Python's regexes ported.
- `jiff`: local time (`/etc/localtime` and the system zoneinfo), e.g. notify's "Mon 14:05".
- `num-bigint`, `num-integer`, `num-traits`: the launcher calculator's big integers, as
  Python's ints (the big-integer crate is `num-bigint`).
- `sha1`, `sha2`: media's cache file names (sha1, as Python's hashlib names them) and
  SponsorBlock's privacy prefix (sha256); both already in the inbox's lock.
- `md-5`: thumbnail cache names, the md5 of the file's URI (files module).
- `png`, `zune-jpeg` (from the offline registry; std only): decoding covers for media's accent
  colour. The `image` crate would bring every format and a resizer whose numbers differ from
  Pillow's; the resize and quantizer are ported from Pillow instead (media/CONTEXT.md).
- `toml_edit` (parse + display, already in the lock as a build dependency): settings.toml and
  the theme files. Not `toml`: a write must keep the tables, keys and comments core doesn't own.
- `mars-picture` (our own, `picture/`): the PNG and JPEG decoding, box resize, cover and
  encoding that `mars-recolour`, `mars-depth` and `mars-wallpaper-thumbs` share.
- `mars-prefix` (our own, `prefix/`): where Mars is installed, `MARS_PREFIX` (default `/usr`)
  read once, and the folders under it (`share/mars`, `lib/mars/{bin,libexec,plugins,shims}`,
  `bin`). Its own crate because core, `mars-store`, `mars-cleanup` and the bench all read it,
  and `mars-cleanup` has no other crate of ours to share.
- `mars-wallpaper-collections` (our own, `collections/`): what a wallpaper collection is, the
  pictures a GitHub tree holds, made-ahead thumbnail names and the default collections, shared
  by core and `mars-wallpaper-thumbs` (`wallthumbs/`, built and run only by the thumbs repo's
  GitHub job).
- `ort`, exact pin (it is a release candidate), `load-dynamic` and no default features:
  `mars-depth` runs its model on Arch's `onnxruntime-cpu` (ADR 0007). It opens
  `libonnxruntime.so` when it runs, so the workspace builds on a machine without the package and
  a missing package fails one depth run, not the shell's build. The default features would
  download Microsoft's binaries at build time.
- `jpeg-encoder` (std only, no dependencies): `mars-recolour` writes the recoloured wallpaper as
  a q92 JPEG, a few times smaller than a PNG of a photo.
- The daemon's dev-dependency on tokio's multi-thread runtime: the notify tests talk D-Bus from
  a runtime of their own while they block on core's socket.
- The release profile keeps `panic = "unwind"`: a module's panic must end only that module's
  task.
