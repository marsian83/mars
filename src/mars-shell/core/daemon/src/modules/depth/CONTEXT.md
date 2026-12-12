# depth

Keeps the model that `mars-depth` (crate `core/depth`) runs: Depth Anything V2 Small, fp32,
99 MB. The model is not a package, so deleting it needs no root (ADR 0008). Wallpaper depth
maps themselves are the wallpaper module's: it follows the `depth` topic (`off` is the switch,
`ready` lets it run `mars-depth`) and asks this module for the model's path, so the switch has
one reader and the depth module knows nothing of wallpapers. A core where this module only
observes (a dev core) makes no maps, even if the wallpaper module may act.

## The model store

- `$XDG_STATE_HOME/mars/models/depth-anything-v2-small-fp32.onnx`. Its stem is the model's id:
  `mars-depth` writes it into a map's facts, and the wallpaper module runs again any map whose
  facts name another, so a new model gets a new file name.
- `model-pin` (one line: `FILE BYTES SHA256 URL`) is the one place the model is named; the store
  reads it at build time and derives the part, marker and lock names from FILE. mars-iso's
  `build-image` reads it too and puts the file in the ISO's state seed, which the installer copies
  into the new account's `~/.local/state`, so a fresh install has the model before its first start.
- With Depth effects on and the file missing, it is downloaded at once from Hugging Face at the
  pinned revision, into `.onnx.part`, checked against the pinned sha256 and renamed into place.
  The part file is synced to disk before the rename, so a power cut can't leave an empty model.
  A wrong hash removes the part file and answers `failed`. The present file is trusted if its
  size is the pinned size: it is never hashed again (that would cost 0.3 s at every core
  start).
- The download may take 30 minutes (the shared download's 120 s would fail a slow link), and
  gives up after a minute below 1 KiB/s.
- `offline` (curl couldn't resolve, connect, or keep data coming) is what Settings > Activity
  reads to say "Connection needed" in the feature's row (activity's `detail.rs`).
- `offline` and `failed` from the transfer itself (an HTTP error, a reset) both wait for
  whichever comes first, then try again:
  - systemd-networkd's `OnlineState` changing to `online` (a `PropertiesChanged` signal on
    `org.freedesktop.network1`; Mars configures links with networkd, iwd only joins Wi-Fi);
  - a timer, 1 min after the first failure, doubling to 1 h, back to 1 min after a switch off.
    It covers what the signal can't: networkd already online while the host is unreachable, a
    flaky server, a machine without networkd. Nothing checks the network in between;
  - the next switch.
- A wrong sha256 (or a file over the size) waits for the next switch on or core start.

## The switch

- The feature's `core_modules` is `["depth"]`, so Activity keeps `$XDG_RUNTIME_DIR/mars/depth-off`
  and tells `depth.switched` on every change. The module reads the file then; it never watches
  it.
- Switching off during a download kills curl (the future is dropped) and removes the part file.
- While off, `depth-anything-v2-small-fp32.unused-since` sits beside the model, made when the
  feature first goes off and removed when it comes on. Its modification time is when the model
  went unused; the mars-cleanup job deletes the model, and the file, a day after it.

## The lock shared with mars-cleanup

- mars-cleanup's `[[unused_file]] depth-model` job takes a non-blocking flock on
  `depth-anything-v2-small-fp32.lock` (beside the model) across its re-check of the marker and
  both unlinks, and skips the run when the lock is held. The store takes the same lock,
  blocking, around removing the marker and checking the model, and around making the marker.
  So the job never deletes a model core has just taken back into use: either core finds it
  gone and downloads it, or the job finds the marker gone. A note that fails publishes `failed`
  and waits for the next switch, since a model the job may still delete must not be `ready`.
- The lock is never held while downloading and never deleted (a deleted lock file lets two
  holders lock different files). It is opened without following a link and must be a plain
  file, as the job checks too. The wait is microseconds (the job's two unlinks), but it is a
  blocking flock, so it runs in `spawn_blocking`.
- The folder, the model, marker and lock names are repeated in `mars/.config/mars/cleanup.toml`
  (the job's `folder`, `file`, `marker`, `lock`): change them together.
