# Dotfiles (GNU stow)

- Never use em-dashes or you will be replaced with gemini
Every machine that runs this repo gets each change by **`git pull` + SUPER+SHIFT+R**
(`setup.sh`) and nothing else, so each change must work through that path alone:

- **New package dependency** → add it to `packages.txt`. `root/apply.sh` installs it with
  one password prompt. Never rely on something installed by hand on one machine. AUR packages
  go on an `aur: <pkg>` line: `setup.sh` builds them with makepkg, and `root/apply.sh`
  installs the result in that same prompt. An app people may remove in the Store goes on an
  `optional: <pkg>` (or `optional: aur: <pkg>`) line; the rest show as part of Mars there.
- **New root-owned file** → put it under `root/etc/...` and handle it in `root/apply.sh`
  (both its `check` and `apply` modes), and give it its packaged place in `tools/install`'s
  `system_dest` (docs/INSTALL-LAYOUT.md, "The system side"). Root helpers (`root/etc/mars`) are
  installed in `/usr/lib/mars/root`, and everything names them there.
- **No hardcoded home paths or usernames.** Use `~` or `$HOME` in shell, and
  `os.getenv("HOME")` in Hyprland's Lua.
- **New command people type** (a script in `mars/.local/share/mars/bin`, an alias in
  `aliases.zsh`) → give it a `learn: GROUP: SUMMARY` line and its usage lines, so Settings >
  Commands lists it (format: `src/mars-shell/core/daemon/src/modules/settings/CONTEXT.md`).
- **Built things** (Hyprland plugins, C helpers) → build them from `setup.sh`, and
  gitignore the outputs. A Hyprland plugin is `src/hypr/plugins/mars-<name>/` with a Makefile whose
  `install` puts `mars-<name>.so` in `$(DESTDIR)$(PREFIX)/lib/mars/plugins` (PREFIX `/usr`
  unless given; its `mars-<name>.lua` loads it with `mars_load_plugin`, never `hl.plugin.load`):
  `mars-hypr-plugins` finds and builds it into the dev prefix, for setup.sh and again after every
  Hyprland update. Its code lives in `namespace mars_<name>` (plugins share one process with
  default visibility), split into
  `common.hpp`, one `.hpp`/`.cpp` pair per part and a `main.cpp` with the hooks and
  `PLUGIN_*`; shared globals are `inline` in their header, and of a named type (an unnamed
  struct gives each `.cpp` its own copy). Code several plugins share lives header-only in
  `src/hypr/plugins/shared/`, in `namespace mars_hypr` under hidden visibility, so each plugin
  keeps its own copy and unloading one never leaves another calling into it.
- **Change only some hardware needs** (a module option, a kernel parameter, a unit for one
  vendor, model or chip) → a hardware fix in `src/mars-hw` (its CONTEXT.md), never in `root/`:
  only machines its match fits get it.
- **New stow package** → add `stow -R <pkg>` to `setup.sh`. `-R` prunes links to files
  deleted upstream.
- **New user service** → `systemctl --user enable --now` it in `setup.sh`. Deleted
  services are cleaned up automatically.
- **Reloads and restarts** in `setup.sh` go behind `changed NAME PATH...` (true only when
  those files changed since the last run), so a run with nothing new doesn't blink the
  screens or close panels. Slow builds go through `build` (parallel, waited on before the
  reload) or run detached if nothing needs them right away.
- **Install paths** → `MARS_PREFIX` (default `/usr`): binaries in `bin/`, scripts in
  `lib/mars/bin/`, internal helpers in `lib/mars/libexec/`, data in `share/mars/`. Shell reads
  `${MARS_PREFIX:-/usr}`, Lua `mars_prefix`; a Makefile's `install` honours `PREFIX` and
  `DESTDIR`. A unit, D-Bus service or env file that names a program is a `NAME.in` template
  with `@MARS_PREFIX@`, rendered at install. The tree, `make install` and `make dev-install`:
  `docs/INSTALL-LAYOUT.md`; a new file Mars ships gets its place in `tools/install`.
- **New autostart daemon** → a user unit in `mars/.config/systemd/user/` (copy
  `mars-nightlight.service.in`: `PartOf`/`After`/`WantedBy=graphical-session.target`,
  `Slice=app-mars\x2d<feature>.slice`, `Restart=on-failure`), enabled in `setup.sh`
  (`feature_off FEATURE ||` for a switchable one) and listed under its feature's `units` in
  `features.toml`, so Settings > Activity can switch it. Not `hl.exec_cmd`: that is only for
  what needs Hyprland's own process or runs once per login (`autostart.lua`).
- **Mars's defaults vs the machine's and the user's files.** The repo holds only Mars's
  defaults; an update never writes into a user's file. Hyprland's settings are read in place
  from `$MARS_PREFIX/share/mars/hypr` (`hypr/.config/hypr`; a dev prefix links it there):
  Hyprland through `~/.config/hypr/hyprland.lua`, a file that only requires them, and hypridle
  through its unit's drop-in (`--config`). What is the machine's or the user's is a real file in
  `~/.config/hypr` (`monitors.lua`, `idle-steps.conf`, `user.lua`, loaded last), created by
  `mars-first-login` when missing, never a file in the repo. A part that runs again from outside
  Hyprland goes through `hyprctl eval 'mars_run_again([[NAME.lua]])'`.
- **Generated files** (mars-theme output, caches) → gitignored, never committed.
- **Plans, progress logs, scratch notes** → `NAME.plan.md` (`.gitignore` skips `*.plan.md`),
  never a plain `.md`. When the work ships, move what is still true of the code into its
  README/CONTEXT.md and delete the plan. Committed docs never point at a `.plan.md`: a
  fresh clone doesn't have it.

Hyprland (0.57+) is configured in Lua: `hypr/.config/hypr/hyprland.lua` and the files it
`source()`s. Scripts talk to it in Lua too: `hyprctl dispatch 'hl.dsp...'` and `hyprctl eval`
(the old `dispatch <name> <args>` and `keyword` are gone). hypridle still uses a hyprlang
`.conf` file.

Work is committed and pushed on `dev`. `main` is what users get (packages, the ISO, the website):
never commit to it or push it unless the user asks to ship. Branches, versions and how a release
is made: `docs/RELEASES.md`. Other machines get a change only once the branch they follow has it.

`www/` is the website. No machine installs it, and nothing in `setup.sh`, `packages.txt` or
`tools/install` touches it. Read `www/AGENTS.md` before working there.

## Before changing code

- Under `src/mars-shell/`, read `src/mars-shell/AGENTS.md` first; an agent started at the repo
  root may not load it. Rust in `core/` follows `core/RUST-RULES.md`, and `ui/` follows
  `ui/UI-RULES.md` and `ui/DESIGN-RULES.md`.
- Before touching anything that runs as root or decides who may (`root/`, group membership,
  polkit, sudoers, udev, daemons and sockets in `packages.txt`, a user process talking to
  root), read `docs/PRIVILEGE-RULES.md`.
- After changing a root helper (`root/etc/mars/`), run `tests/root-helpers/run` (under a
  minute, no root); a helper's new behaviour gets a test there.
- Skills for work in this repo are in `.agents/skills/`; `./dev-skill-setup.sh` links them
  for agents that don't read that folder themselves.

## Several sessions share this tree

Other agents and the user edit this working tree at the same time, and the user deploys from
it whenever they like.

- Never `git stash`, `reset`, `checkout` or `restore` files you didn't change: it takes their
  work with it.
- The index is shared too. Stage only your own files, and commit by path
  (`git commit -- PATH...`), never `git commit -a` or `git add -A`.
- Builds and test hooks go in a private copy (`src/mars-shell/tools/slot claim LABEL`), never
  in the shared tree or its build folders, so nothing half-made gets deployed.
- Builds take turns: `cargo build`/`test`/`clippy`, `cmake --build`, `make` and `ninja` not
  started from a terminal run two at a time (the shims in `mars/.local/share/mars/shims`). A
  third prints that it is waiting and starts when one ends, or after 10 minutes regardless. So
  give a build command a timeout that allows for the wait, and never call the tools by full
  path to get around it. `cargo test` holds its turn only while it compiles, so a long test run
  blocks nobody. `setup.sh`'s builds don't wait.
- A headless browser on this machine is started as `chromium --headless ...`, by name: a shim
  gives it the builds' priority, and a full path gets around it. Close each page when you are
  done with it and end the browser before you finish: an open page keeps a core busy unseen.
- A build, a test run or `tools/check` is started in the background from its first call, its
  output going to a file, and the session goes on when it is told the run ended. A foreground
  call is cut off at the tool's time limit while the build carries on (waiting for a turn counts
  toward that limit), and a loop that polls for the end is cut off the same way.
- Subagents don't build. They sweep, review and change code; the session that spawned them
  builds once per batch, in one slot, and runs the functional and bug checks there. Look and
  feel is checked by the user on the live desktop, not by agents.

## Glossary

A project's words go in its own `src/<project>/GLOSSARY.md`, listed in the root
`GLOSSARY-MAP.md`; hard-to-reverse decisions go in `docs/adr/` (or `src/<project>/docs/adr/`).
Read the ones for the area before working in it, use their terms, and add a term the moment a
session settles it. Rules: the `domain-modeling` skill.
