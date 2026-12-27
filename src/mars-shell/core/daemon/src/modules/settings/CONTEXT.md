# settings: search, row links and commands

The window and its process are in modules/CONTEXT.md ("theme, wallpaper, settings"). This file is
about finding a setting and about the terminal commands.

- The index is `ui/qml/settings/index.json`: data kept beside the pages it names, installed as
  `$MARS_PREFIX/share/mars/settings-index.json` (`src/mars-shell/Makefile`) and read by core
  from there. The UI never reads it.
- One entry per row title and section header of every page, as shown; a page's first entry
  is the page itself (its sidebar name), which is how core knows each page's name. `words` are
  what people type for that row ("timezone", "wifi password"). `tools/settingsindex.py` (run
  by `tools/check`) fails when a page's literal row or header title is missing from the index,
  or an index title is on no page, so the index can't drift from the pages. Rows drawn as a
  note (a secondary-coloured title) and caption/sub/note headers are not settings and stay out.
  So do the words on a page that stands for many things (a shortcut's "Keys", a command's
  "Examples"), where a result would lead nowhere: they are the page's properties, not literals.
- A row is matched on its title, then its words, then its page's name (lower weights), so
  typing a page's name lists the page first and its rows under it.
- The settings module owns the parsed index (`SettingsIndex::current`): read on first use and
  again only when index.json's mtime changes; a failed read is logged once per change. The
  search and the launcher both take it from there. Titles forgive typos in the search; the
  launcher refuses them, like its other sources (launcher/CONTEXT.md, "matching").
- A page shown only on some machines names a state topic in its first entry's `needs`
  (`"fingerprint.reader"`): while that topic's `listed` isn't true, `settings.search` and the
  launcher leave out every entry of the page, as the sidebar leaves out the page. It is checked
  as each search matches, never baked into a kept copy of the index, so a reader plugged in
  after the launcher read its sources is found at the next keystroke.
- Search results carry `row`: the title to reveal, or null for a page's own entry.
- `settings.page.row` is one-shot: an open without a row and every toggle drop it, so a window
  started later never reveals an old row.
- In the launcher (`launcher/settings_links.rs`) settings rows rank below apps: without
  "settings" in the query only word-start matches or better show, at most 3, from 3 letters
  (the rule shortcuts use, `launcher/asked_source.rs`), and a one-word title ("Terminal",
  "Blur") matches only through its `words`; "wifi settings" or "settings wifi" lists every
  match, weighted up beside apps. Enter runs
  `settings.open {page, row}` (no `row` for a page's own entry).

## Commands

`settings.commands` lists the terminal commands worth learning (the Learn > Commands page). A
command is listed only when its own file says so, so its words live beside it and nothing else
names it. A learn block (`learn_block.rs`) is a line `learn: GROUP: SUMMARY` and the lines right
under it indented by two spaces or more, and ends at the first line less indented:
- `NAME ARGS`, two spaces, then what it does, is a usage. A word in capitals is a blank for the
  person to fill in, shown in lower case. A line that starts with neither the command's name nor a
  word below carries on the one above.
- `search: WORDS` finds the command by words its texts don't have ("battery" for `mars-power`).
- `sample: COMMAND`, `prints: LINE` and `ends-in: FOLDER` are what the page's small terminal plays:
  lines the command really prints, cut short where it prints a lot, with demo names in them;
  `[blue TEXT]`, `[green TEXT]` and `[dim TEXT]` colour a part. Without one it types the first usage.
- `runs: WORDS` says what stands behind an alias; `program: NAME` lists a program that has no file
  of ours, only while it is installed; `unlisted` keeps the block (it still decides the script's
  `/usr/bin` link) and leaves the command off the page.

Where a block stands:
- In a script in `$MARS_PREFIX/lib/mars/bin`, in a `#` comment or its docstring. Only the first
  one counts, so internal subcommands stay below a line like `# Also:`.
- Right above an alias in the alias files, or on its own with `program:`. An alias of a script with a
  block takes the script's row under its own name, and the usages may start with either name.
- `learn-keys:` in the alias files is the terminal's keys, `KEY+KEY`, two spaces, what it does.
  Each was checked with `bindkey` or in the terminal: change it with the zsh setup.

Groups come in the order of `GROUPS`, any other after them.

`settings.type_command` opens the chosen terminal with a command typed on its prompt and not run.
- The caller names a command and the position of a usage, never a text: core reads the text from the
  learn blocks again, up to the first blank.
- The text waits in a file in core's own folder (0700, in the runtime folder). The terminal's shell
  gets only its path, in `MARS_TYPED_COMMAND_FILE`; our zsh setup (`zsh/.zshrc`) puts the text on the
  prompt with `print -z`, then removes the file and the variable. The text itself in the variable
  would come back in every pane of a tmux server started by that shell, and a terminal that splits
  its arguments again would run the text's second word.
- A shell's own prompt is the only place that takes text without running it: a terminal's start-up
  input would run a line that holds a newline.
- Only our zsh setup reads the variable, so `settings.commands` says whether the person's shell is a
  zsh whose `~/.zshrc` surely loads it (`zsh`, `util/zsh_setup.rs`), and the page offers neither
  typing nor the keys without it.
- The shell is started through `env`, so Ghostty doesn't see a zsh and leaves out its shell
  integration (finished-command notices, a new tab in the same folder) in that one window.
