# The core workspace

mars-core (the daemon), its protocol crate, mars-core-ctl and the benchmarks. Build trees live
outside the repo: run cargo through the Makefile, or with
`CARGO_TARGET_DIR=$HOME/.cache/mars/core-target` (README.md).

## The daemon's crates

mars-core is several crates (docs/adr/0011), so an edit compiles its own crate and the ones
above it, not the whole daemon:

- `kit/` (`mars-core-kit`): what every module is built on: the hub, mailboxes, the module
  contract (`Module`, `Ctx`), options, `stall` and `util`.
- `modules/NAME/` (`mars-core-NAME`): one module. It depends on the kit and on the modules it
  uses, never on one that uses it. Modules that use each other both ways share a crate:
  `mars-core-files` is files, fileops, trash, props, drives and the helper's ops,
  `mars-core-handlers` is handlers and spawn, `mars-core-arrangement` is arrangement and link.
- `modules/theme-settings/` and `modules/hypr-socket/`: the half of theme and of hypr that
  many modules read (the settings file, schemes, choice, colours and trial; the socket, monitor
  and plugins). theme and hypr hand them on (`pub use`), so `theme::settings_file` and
  `hypr::socket` are one path from every crate, and a reader depends on the low crate alone.
- `daemon/` (`mars-core`): main, the listeners, the supervisor and the registry
  (`modules/mod.rs`). No module is compiled in it.
- `testkit/` (`mars-core-testkit`): what the tests of several crates share. It depends on none
  of ours and is only ever a dev-dependency.

How they fit together:

- A file's crate is not its folder's. The kit's and the modules' sources sit under
  `daemon/src`. `kit/src/lib.rs` names its files with `#[path]`; a module crate's
  `src/lib.rs` puts `#[path]` on an inline `modules` that points at `daemon/src/modules`,
  declares its own module in it and imports the modules it uses (`use
  mars_core_idle::modules::idle;`). Every crate root imports the kit's modules by name (`use
  mars_core_kit::{hub, util}`), so `crate::util::...` and `crate::modules::NAME::...` mean the
  same in every crate. The crates made first do the same from `src/modules.rs`.
- What a module uses from the kit or from another module's crate has to be `pub` there;
  `pub(crate)` now stops at the crate. `unreachable_pub` (a workspace lint) flags a `pub` that
  nothing outside can reach.
- A crate sees `cfg(test)` only in its own tests. What another crate's tests need from the kit
  is plain `pub` (`Helper::pid`, `process_stat::lineage`) or lives in the testkit (a dead
  mount, the Steam app list's encoder).
- A test that needs a git repository makes it with the testkit's `git`, and one that starts a
  program of ours which runs git wraps it in `without_git_variables`. In a hook git sets `GIT_DIR`,
  which git follows instead of the folder it was started in: a test's `git init` and `git commit`
  would go into the repository being committed to.
- A test that runs its own binary as a child needs the child's test in every test binary that
  uses it: `helper_child_test!` (kit) and `dead_mount_holder_test!` (testkit) define it at a
  crate's root, under one name everywhere.
- State modules share is made by the registry and handed to each module that uses it when it
  is constructed (`Hooks`, `ArrivalBoard`), never through `Ctx`: the kit can't name a
  module's types.
- `tests/fixtures` stays in `daemon/`. A module crate's tests reach it from their own
  `CARGO_MANIFEST_DIR` (`../../daemon/tests/fixtures`); goldens are `include_str!`, relative to
  the source file.
- A new module: give it `modules/NAME/` (copy a small one such as `tripwire`), list it in the
  workspace and in `daemon/Cargo.toml`, and add `use mars_core_NAME::modules::NAME;` to
  `modules/mod.rs`. Using another module is a dependency on its crate and a `use` of it inside
  the crate's `modules`. When two would use each other, the shared piece moves down (into the
  kit, or the lower of the two); they share a crate only when they are one thing.

## Dependencies and why each is here

- Versions match `src/mars-inbox/Cargo.lock`, so both daemons build the same crates.
- `mars-core-proto` and `mars-core-ctl` depend on std and serde only: ctl runs from key
  bindings and timers and has to start fast.
- `serde_json` with `float_roundtrip`: a float read from a file and written back keeps every digit.
- `rustix`: inotify, pidfd, the parent-death signal, the uid; thin syscalls with no libc
  wrappers to own.
- `zbus` (+ `futures-util` for its signal streams' `StreamExt::next`): notify's D-Bus server on
  the session bus (the module's own connection), and the read-only clients elsewhere.
- `regex`: notify's one-time code detector and body sanitiser, Python's regexes ported.
- `ignore`: the files module's search walks a folder's tree on several threads (the walker
  ripgrep and fd use).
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
- `mars-places` (our own, `places/`): the cities, states and countries with their time zones,
  shared by the region module and the installer (its CONTEXT.md). `unicode-normalization` (no
  default features) is used only there, to match "sao paulo" to "São Paulo".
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
