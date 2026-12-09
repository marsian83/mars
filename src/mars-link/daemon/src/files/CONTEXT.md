# Files (`files/`, and `../send_command.rs`)

The daemon's side of `../../../files` (see its CONTEXT.md for the wire and flow control).

- Every link message goes through `FileTransfers::on_message` first (features.rs). Offers are
  accepted at once from any paired device, unless the download folder's filesystem lacks the
  total plus 64 MiB: refused with the free bytes, and a notification says so.
- Received files land in `$XDG_DOWNLOAD_DIR`, else `XDG_DOWNLOAD_DIR` from `user-dirs.dirs`,
  else `~/Downloads`, in `mars-link/`. Each is written as `.mars-link-<transfer>-<index>.part`
  and renamed with `RENAME_NOREPLACE` to its name, or "name (2).ext", "(3)" ...: never over
  another file. Unfinished parts are deleted.
- Notifications (the daemon's one `Notifier`, `../desktop_notice.rs`): a progress one (suppress-sound, `value` hint)
  once a transfer has run 2 s, every 2 s, replaced by the end: "Sent 2 photos to Tab", "Saved
  boarding-pass.pdf" with an Open default action (`xdg-open` the file, or the folder for
  several), "Couldn't send ... " with why. Canceling here just closes it. Wording in `words.rs`.
- `mars-link send [--to NAME] FILE...` (`send_command.rs`, the same binary): finds the one
  linked device (or NAME, case-insensitive, or a key prefix), calls `SendFiles`, shows progress
  on a terminal, prints the end; Ctrl+C cancels. Exit 0 sent, 1 not, 2 usage, 130 interrupted.
  The binary is installed as `lib/mars/libexec/mars-link`; the `mars-link` people type is the
  script `mars/.local/share/mars/bin/mars-link` (its `learn:` line), which hands it the words.

## Updating the app (`app_update.rs`)

The app tells its versionCode on every link: `appVersion` in its `mars.capabilities`. On each
one the daemon reads `mars-link.apk.version` (`versionCode=`, `versionName=`, `sha256=` lines;
read every time, so a new APK from a pull is pushed without a restart) and, when the device runs
a lower versionCode, hashes the APK, and only if it matches the file, sends it as an app update
(`../../../files` CONTEXT.md, "App updates": low priority, `app` on the offer, no notification or
`Transfers` row here). Once per version per device per run: a done or refused one is not
offered again until a newer build or a restart; a canceled one is offered again on the next
link, a failed one also 5 s after it fails if the device is linked then (up to 3 times per run:
a direct-group restart drops the link a second into the push, and the relink comes while the
dead transfer still counts as running). The app's "Check for updates" sends `mars.update.check`
with `appVersion`: the daemon forgets this run's done/refused mark for that device (unless one
is running), offers as above, and answers `mars.update.latest` with the build it has
(`versionCode`, `versionName`; `{}` without a version file). No `appVersion` (an app from before), a version file missing or unreadable, an equal or newer
app: nothing. An app update offered to the laptop is refused. Nothing on D-Bus yet: the
`Devices` rows have no slot for it.
