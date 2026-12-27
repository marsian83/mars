# bash

The bash prompts of Settings > Terminal. zsh's come with Oh My Zsh and fish's with fish; bash has
one, so these are Mars's own.

## How bash gets one

- mars-core writes the pick into `~/.config/mars/theme/bash`, and has Ghostty load
  `ghostty-prompt.conf` while it isn't bash's own. That file sets `PROMPT_COMMAND` in the shell's
  environment, and it loads `prompt.bash` before every prompt. No file of the person's is touched.
- `/etc/bash.bashrc` and `~/.bashrc` run before the first prompt, so whatever they set is there
  when `prompt.bash` looks: it draws only over the two stock prompts (Arch's and bash's). An
  environment's name in front of one, `(base) `, stays in front of ours.
- The line ends in `&& :`, because bash doesn't count a failure there: without it, a status passed
  on would end a shell with `set -e` and call an ERR trap a second time.
- `ghostty-prompt.conf` is the only place the variable is set. Other terminals keep bash's own
  prompt, because nothing sets it there. A session-wide variable would reach every program that
  starts a bash, so it would take a decision of its own.
- The same text stands in `prompt.bash` as `_mars_prompt_command`, which has to recognise its own
  entry; a test compares the two.
- `PROMPT_COMMAND=...` in `~/.bashrc` replaces ours, so it switches the prompts off (Settings
  says so). `PROMPT_COMMAND+=...` and forms that keep `$PROMPT_COMMAND` don't.

## Why PS1 never changes after the first prompt

Ghostty's shell integration wraps `PS1` with its marks and puts it back only if it is still the
text it knows. So `PS1` is set once, and what changes is in variables it names
(`_mars_prompt_mark`, `_mars_prompt_git`). bash shows a variable's value there and never runs it:
a branch called `$(reboot)` is only text. Control characters are taken out of branch names.

An open shell keeps its prompt when another is picked, as in the other shells.

## A bash inside a bash, and tmux

bash doesn't export arrays. Arch's bashrc and Ghostty add entries to `PROMPT_COMMAND`, which makes
it one, and a bash or tmux started from there would lose ours. When every entry is one we know
(ours, Arch's title, Ghostty's hook), the others move to `_mars_prompt_others`, run after ours with
the same `$?`, and `PROMPT_COMMAND` is a plain exported line again. With an entry we don't know
nothing is moved: bash-preexec and its kind look for themselves in there. A nested bash is then plain.

`sudo -s` and `su` reset the environment, so root keeps the system's prompt.

## git

- One call a prompt: `git status` for the branch and whether anything changed, untracked files too.
  `quiet` shows neither, so it asks nothing.
- It takes no lock (`--no-optional-locks`), so it is never in the way of a commit.
- `core.fsmonitor=false`: the setting can name a program of the repo's, and a prompt must not run
  one for walking into a folder. It also turns off git's built-in monitor, so a huge repo that
  relies on it is asked the slow way and meets the limit below.
- `timeout` ends git after 0.3 s, with everything it started: it runs git in a process group of its
  own and signals the group. Then a second call gets the branch alone, which reads one file, and the
  repo is remembered as slow in that shell for a minute, so the wait comes once. Outside a repo
  nothing is remembered: it would stand for every repo below that folder.

Tests: `tests/shell-prompts/run`, in real shells on a made-up home (`FISH=PATH` for fish's).
