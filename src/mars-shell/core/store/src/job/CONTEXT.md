# job

`store.run`, `store.cancel`, `store.dismiss` and the `store.job` state (STORE-BUILD.plan.md
contract §4, §5). The root half is `/usr/lib/mars/root/store-helper` (`root/etc/mars/store-helper` in the
dotfiles); its line protocol is the contract this folder follows.

- A job runs a kept plan (`KeptPlans`, by id), never a plan the UI sends back, so the packages
  shown in the sheet are exactly the ones handed to the helper.
- Plan → helper verb: repo install `install TARGET`, or `update TARGET` when the plan has
  `system_first` (behind the mirrors); an install with `ends_holds` (Install Anyway)
  `update --anyway TARGET...` (the app and the held packages it needs); remove `remove TARGET`;
  Update all `update`; repair `repair`. `--anyway` stays under `update`'s polkit action on
  purpose: `update TARGET` already installs a held TARGET (pacman takes a named package past
  IgnorePkg under `--noconfirm`), so the flag only ends the holds, once the upgrade has
  succeeded, and opens nothing new. An install with AUR builds is
  `install-built BASE@COMMIT/PKG[,PKG]... [--repo DEPS...] --target PKG... [--system-first]`,
  flags in that order: consecutive builds of one base joined, `--target` the plan's rows of
  reason `target` (repo ones first, also under `--repo`: an app installed with an AUR companion), `--system-first` when behind the mirrors. A build never runs under `update`:
  its polkit action keeps the password for minutes, while `install-built` asks every time, and
  a PKGBUILD runs as root. Update all never rebuilds AUR apps: the planner gives it no builds.
- Install reason is the helper's: a `--target` is explicit, another built package new to the
  system a dependency, one already installed keeps its reason. So the split siblings an app
  needs go with it when it is removed.
- One job at a time per mars-store; across processes the Mars lock decides: a `flock` on
  `/run/mars-store/lock` (opened read-only, made by tmpfiles) held from before the password to
  the outcome. Any account can open it, so it only puts Store jobs in turn. pacman's
  PreTransaction hook refuses other pacmans only while the helper holds its own flock on
  `/run/mars-store/job.lock` (root's alone), so no account can hold pacman off. The lock
  and pacman's `db.lck` are checked every 500 ms while waiting (stages `waiting_lock`,
  `waiting_other`) so a cancel there is answered at once. A repair doesn't wait on `db.lck`:
  removing a stale one is its job.
- pkexec exits 126/127 when the password is refused or dismissed; only before the helper's
  `{"started":true}` line is that `auth_refused`, and the job ends `canceled`, not `failed`:
  a dismissed password prompt is the person saying no, so the Store shows nothing for it. A helper that ends without `done` or `failed`
  is `pacman_failed`, unchanged unless `changing` was seen.
- Cancel writes `cancel\n` to the helper's stdin (the user can't signal a root process); the
  helper ignores it once pacman has begun changing files, which is when `cancellable` turns
  false.
- A job counts as ended the moment its published state has an end stage (`ended` is set in
  the same snapshot), so `store.dismiss` is accepted then; a new `store.run` stays `busy` until
  the runner's thread has reported `Ended`. The runner's
  thread still waits for the helper to exit and reads the live pacman data again; that read
  lands later, applied whether or not the job is still listed, and its reports are matched to
  the listed job by id. mars-store exits only once the runner has ended; a runner that stops
  without reporting its end (a panic) reports it as it unwinds: the end the helper told (`done`
  stays `done`), `failed` if it told none, and no live read (a read can't be risked while
  unwinding, where a second panic aborts; the packages thread reads again after pacman's
  transaction anyway). A panic inside the end report itself is not reported again. It reports
  only after the helper has gone: the helper's process is killed and waited for as it drops
  (before the Mars lock is let go). Once pkexec has become the root helper the kill is refused
  (EPERM), an expected case, so it waits without a warning until the helper ends by itself.
- Window gone (serve's stdin closed): the job runs to its end and nothing more is written to
  stdout (core no longer reads it), then mars-store exits. The helper's stdin is a separate pipe,
  so its closing never cancels anything.
- `outcome.hook_errors` names the hook whose description pacman printed last before "error:
  command failed to execute correctly"; `pacnew` counts pacman's "installed as ….pacnew"
  warnings; `lines` keeps the first 20 warnings.
