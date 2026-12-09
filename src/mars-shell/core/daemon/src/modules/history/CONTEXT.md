# history

Update History (INTERFACE 3.25h): the undo points mars-undo keeps, for Settings > About, and the
two verbs that act on them. Root decides everything; this module only reads what root wrote and
starts root's verbs (src/mars-undo/CONTEXT.md).

- Source: `/var/lib/mars-boot/history.json` (`@boot-state`, mode 644), written by mars-undo's
  prepare, arm, after, undo-to, undo-cancel and uninstall. `/.snapshots` is 750, so there is no
  other way for the session to list points, and no root read path. A missing file is an empty
  list; one that isn't a JSON object is logged and shown as empty. Each point is read on its own:
  a point root's mars-undo wrote in a way this core can't read (an unknown kind, a negative `n`, a fractional
  `when`) is logged and left out, and the rest stay; unknown fields are ignored. Every path is under `MARS_SYSROOT`
  (`util::system_root`), which the tests point at a fixture folder.
- Zero idle cost: nothing is read or watched until a client follows `history`. While followed,
  `StateFileWatch`es (inotify, no timer) re-read on a change of `history.json`, `undone`,
  `undone.new` and `undo-missing` (`undo-pending`'s files, which root's verbs and `after` write
  without always touching `history.json`), pacman's `db.lck`, `/run/mars-undo/trouble` and
  `/run/mars-undo/good`; the last unfollow drops them and the topic keeps its last value until
  the next follow reads again. Both verbs re-read when they finish, while followed. A watch that
  can't be set up or fails is logged and the topic goes on without live updates (read on follow
  and after the verbs); the verbs keep answering.
- `blocked`, the first that applies, mirrors what `mars-undo undo-to` refuses, so the list can
  say why before anyone types a password. Root checks again and its line is the error either way.
  - `old-system`: the running system's polkit policy
    (`/usr/share/polkit-1/actions/com.marslinux.undo.policy`) has no `com.marslinux.undo.undo-to`
    action. The policy ships in the mars-undo package beside the script, in `@`, so it goes back
    with the script when an undo starts an older system. It beat looking for the verb in the
    script: the action id is a name kept as a contract (the polkit rules and tests name it),
    while the script's text is free to change, and the policy is a 1 KB read instead of the
    whole script. A machine without mars-undo shows `old-system` too, with no points.
  - `trouble`: `/run/mars-undo/trouble` exists (the check failed, or an update was cut off).
  - `undo-pending`: `undone`, `undone.new` or `undo-missing` in `@boot-state`: an undo that
    `after` hasn't finished.
  - `counted`: the main entry has tries left to prove. The session can't read the ESP (vfat,
    root's), so two readable facts stand for it: this boot started a counted entry
    (`LoaderBootCountPath`, UTF-16 after 4 attribute bytes, names `mars+…`) and
    `/run/mars-undo/good` is missing (the variable keeps naming the counted entry after the
    check passed); or `updated`, arm's time, is later than this boot's start (now minus
    `CLOCK_BOOTTIME`): a transaction this boot counted the entry for the next start.
  - `busy`: pacman's `db.lck` exists. The Store's `job.lock` is root's alone (0600), so root's
    own check is the only one for it.
- `changes_summary` is only the names for `install` and `remove` points, which the row
  words as "Before installing Steam". Otherwise it names at most two things: "a new kernel" when a kernel package (a
  `pkgbase` under `/usr/lib/modules/*/`) was upgraded or installed, then app names from the
  installed desktop entries (`desktop::installed_apps().app_for`, as Activity names
  processes), else package names. The Store's catalog would name more apps, but it lives in
  mars-store's cache as a packed file only mars-store reads, so it isn't cheap from here.
- `kernel_changes`: the point's `kernel` (its boot image's) differs from the running kernel
  (`/proc/sys/kernel/osrelease`): undoing to it starts another kernel.
- An `undid` point B ("Before you undid it") carries `to: N`, the point that undo went back to:
  it reverted N through B−1. Those points are left out of the topic, since undoing to one of them
  no longer means what its row would say. Only a listed B hides: walking newest first, a point a
  listed undo reverted is left out, and its own `to` counts for nothing. So a redo (an undo to
  B, which root records as a newer undid point reverting B) hides B and brings back what B had
  hidden. B's `redoes` counts the points that were listed when B's undo ran (the same walk over
  the points older than B), aren't `undid` and fall in N..B: what its Redo brings back. A redo
  of a redo brings back no update and says 0. A B without `to` (written before root kept it)
  hides nothing and redoes 1. Every other row's `undoes` counts the listed points from it to the newest that aren't
  `undid`: each stands for one transaction after it.
- `history.undo_to` runs `pkexec /usr/lib/mars-undo/mars-undo undo-to N`: the fixed path is
  what the policy's `exec.path` names, and N is checked here as a positive JSON integer so
  nothing but digits reaches argv (root checks it again against its own list). One runs at a
  time: a second while the first hasn't answered is `busy`, so no second pkexec (and password
  ask) starts. The password
  comes through core's polkit agent (`polkit` module). pkexec's 126/127 (dismissed, refused)
  are `canceled`; mars-undo's exit 3 is `refused`, anything else `failed`, both with the last
  stderr line, `mars-undo: ` taken off. It has no timeout: it waits on a person.
- `history.cancel` starts `mars-undo-cancel.service` with `--no-ask-password`: the polkit rule
  lets the active seat start it; anyone else gets systemctl's refusal as the error.
- Both verbs are refused by an observing core before anything runs.
