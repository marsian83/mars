# What uses code here without importing it

A search for imports misses all of these. Check them before calling anything unused.

- **Shipping lists**: `tools/install`, `setup.sh`, `root/apply.sh`, `packages.txt`, Makefiles,
  `CMakeLists.txt`, `.github/workflows`. Many are globs, so the file's name appears nowhere.
- **System files**: `*.in` templates, systemd units, timers, udev, polkit, sudoers, pacman hooks,
  D-Bus services, desktop files. Root helpers are run by name from these and from Rust.
- **Names passed as strings**: core topics and commands (Rust, QML, `mars-ctl`), D-Bus methods, serde
  field names (Rust, QML, JSON, Python), Hyprland Lua `hl.*` and plugin functions, `features.toml`,
  settings keys, icon, sound and shader names, and names built from parts at run time.
- **QML**: `onX` handlers, `Loader` and components by name or URL, properties a parent or an extension
  sets, C++ `Q_INVOKABLE`, `Q_PROPERTY` and slots called only from QML.
- **Rust**: derives, trait methods called through the trait, `cfg` profiles, features.
- **Tests**: runners find `test_*` and `case_*` by name. A test only replaces another if a check
  really runs it: `cargo test` skips the tests of path dependencies, and `tools/check` finds crates
  by glob. A copy that runs is worth more than an original that doesn't.
- **Comments a tool reads**: `learn:` lines and usage text (Settings > Commands), lint directives.
- **Other people's code**: `src/mars-shell/core/mars-ext` and the QML kit
  (`docs/EXTENSIONS-PUBLIC.md`), `theme/`.
- **Other repos**: the Mars repos checked out beside this one (packages, the Android app, device,
  store, icon and wallpaper data). If they aren't there, say that you couldn't check them.

Reasons that keep code which looks needless:

- **Other versions**: a phone, an extension, an old daemon during an update, or a file an earlier
  release wrote. Look in the release tags for whether the old form ever shipped. If it did, the user
  decides. The old git checkout layout never shipped: every machine was installed again from the ISO.
- **Security**: a root helper checks its caller again on purpose (`docs/PRIVILEGE-RULES.md`), and may
  avoid shared code or libraries for the same reason.
- **Hardware**: a strange branch may be a real quirk of a device nobody here owns. Look in
  `git log`, blame and the area's `CONTEXT.md`.
- **Recorded cases** (`goldens/`): fixed data from an earlier program. Nobody edits one to make a
  test pass.
