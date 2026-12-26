# job

`store.run`, `store.cancel`, `store.dismiss` and the `store.job` state (STORE-BUILD.plan.md
contract §4, §5). The root half is `/usr/lib/mars/root/store-helper` (`root/etc/mars/store-helper` in the
dotfiles); its line protocol is the contract this folder follows.

- A job runs a kept plan (`KeptPlans`, by id), never a plan the UI sends back, so the packages
  shown in the sheet are exactly the ones handed to the helper.
- Plan → helper verb: repo install `install TARGET`, or `update TARGET` when the plan has
  `system_first` (behind the mirrors); an install with `ends_holds` (Install Anyway)
  `update --anyway TARGET...` (the app and the held packages it needs); an install with
  `replaces` (a driver package or the stock one it took out, plan/CONTEXT.md)
  `replace TARGET... --replacing NAME... [--system-first]` (`--system-first` when behind the
  mirrors, as for `install-built`); remove `remove TARGET`;
  Update all `update`; repair `repair`. `--anyway` stays under `update`'s polkit action on
  purpose: `update TARGET` already installs a held TARGET (pacman takes a named package past
  IgnorePkg under `--noconfirm`), so the flag only ends the holds, once the upgrade has
  succeeded, and opens nothing new. An install with AUR builds is
  `install-built BASE@COMMIT/PKG[,PKG]... [--repo DEPS...] --target PKG... [--system-first]`,
  flags in that order: consecutive builds of one base joined, `--target` the plan's rows of
  reason `target` (repo ones first, also under `--repo`: an app installed with an AUR companion), `--system-first` when behind the mirrors. A build never runs under `update`:
  its polkit action keeps the password for minutes, while `install-built` asks every time, and
  a PKGBUILD runs as root.
- Update all with `removes` (plan/CONTEXT.md) is `update-removing NAME...`, an action that asks
  every time, as `update`'s kept password must not take software out. The names are only what the
  person agreed to: root asks pacman again what blocks the upgrade, and stops before removing
  anything when that isn't on the list or a repo has it. With AUR
  builds beside it the plan is refused (`CallError`).
- Update all with AUR updates chosen in it (`store.choose_aur`) is `update-built BASE@COMMIT/PKG[,PKG]...
  [--repo DEPS...] --system-first`, an action that asks every time; with none chosen it is plain
  `update`. A base goes once, with all its packages: the helper refuses a repeated one, and
  `aur::merged` groups them, and `aur::update_built_arguments` writes the call for the terminal too. `--repo` is only what the builds need (reasons `dependency` and
  `build_tool`): the system's own updates come with `--system-first`.
- `update-built` says `{"building": BASE}` before each build (the job's `step`, by the name in the
  sheet), and `{"changing": false}` after each finished update, so `cancellable` comes back
  between builds. A build that fails stops nothing: it is in `done.not_built`, published as
  `outcome.not_built` with the sheet's names. A cancel between builds ends `canceled` with
  `outcome.unchanged` false and the helper's words, needs no repair, and still carries
  `outcome.restart`: the system may be updated already.
- A plan with `services` (plan/CONTEXT.md) is `install-starting TARGET... --start UNIT...
  [--join GROUP...] [--system-first]` for a repo install, and `install-built` gets the same
  `--start`/`--join` after `--target` and before `--system-first`. `install-starting` has a polkit
  action of its own that asks every time: starting a daemon and joining a group can weaken the
  machine, which `install`'s kept password must not allow. The helper's `done` line then carries
  `started`, `not_started` and `joined`, which the job publishes in `outcome` (empty arrays
  when the call had none); the Store tells the person to log out and back in after `joined`.
- A plan with `services` beside `replaces` or `ends_holds` is refused (`CallError`), never run
  with the services dropped.
- `replace` has a polkit action of its own that asks every time (it takes software out). The
  helper upgrades first only under `--system-first`, then runs `pacman -S --needed --ask=4 -- TARGET...`: 4 is
  `ALPM_QUESTION_CONFLICT_PKG` (alpm.h), whose default No `--ask` turns to yes, and nothing else.
  That answer can't name packages, so for that transaction the helper writes to
  `/run/mars-store/replacing` the `--replacing` names that are installed and that it finds, from
  pacman itself (`-Sp`, `-Si`, `-Qi`), in conflict with what the transaction installs; a name that
  isn't refuses the job. pacman's first PreTransaction hook (`00-mars-store-conflicts.hook`,
  `store-lock-check replacing`, NeedsTargets on every removal) stops any pacman, while that file
  and the job lock are there, before anything changes, when it would remove a package not listed
  (and on anything it can't read). Any other conflict fails as before (code `conflict`). Without
  the hook, or a `store-lock-check` that answers `replacing --probe`, `replace` fails before
  acting. A replace that fails before its transaction began says "Nothing was replaced." and
  leaves no repair; one cut off after it began is finished by `repair`, before its upgrade,
  which runs the same transaction again (the helper's job record keeps the names from just
  before that transaction starts) or says the replace didn't happen.
- A plan with `replaces` beside AUR builds or `ends_holds` is refused (`CallError`), never run
  with the names dropped.
- The helper downloads the package lists (`pacman -Sy`) before an `install`, and before
  `install-built` when it has repo packages; the plan was made from mars-store's own fresher copy,
  so pacman's could name a file the server no longer has, or not exist. `system_first` already
  upgrades with fresh lists. A `pacman_failed` reason ends with pacman's own last error.
- A package download that was cut off (`download_failed`) goes on after 10 s, then 30 s, for as
  long as the tries bring something: two pauses in a row that brought nothing new fail the job. The
  servers `mars-snapshot` lists can't cover it: pacman asks for a package's
  signature once, only where the package came from. The lists themselves (`-Sy`) get one try, so
  someone offline hears it at once. `mars-update` does the same for its transactions.
- Install reason is the helper's: a `--target` is explicit, another built package new to the
  system a dependency, one already installed keeps its reason. So the split siblings an app
  needs go with it when it is removed.
- One job at a time per mars-store; across processes the Mars lock decides: a `flock` on
  `/run/mars-store/lock` (opened read-only, made by tmpfiles) held from before the password to
  the outcome. Firmware jobs take it too (`firmware/install`, store/CONTEXT.md); they share
  `Run` (reporting, the end reported on unwind) and `CancelSwitch`, but run no helper. Any account can open it, so it only puts Store jobs in turn. pacman's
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
  helper ignores it while pacman changes files, which is when `cancellable` is false.
- A job counts as ended the moment its published state has an end stage (`ended` is set in
  the same snapshot), so `store.dismiss` is accepted then; a new `store.run` stays `busy` until
  the runner's thread has reported `Ended`. The runner's
  thread still waits for the helper to exit and reads the live pacman data again; that read
  lands later, applied whether or not the job is still listed, and its reports are matched to
  the listed job by id. mars-store exits only once the runner has ended; a runner that stops
  without reporting its end (a panic) reports it as it unwinds: the end the helper told (`done`
  stays `done`), `failed` if it told none (a firmware job by its own rule, store/CONTEXT.md), and no live read (a read can't be risked while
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
- `error.lines` is the tail of what the step that failed printed, kept from its stage line on:
  the helper's own `failed` message only names the step, so this is the one place the cause
  (makepkg's error, systemd-run refusing the sandbox) reaches the person.
