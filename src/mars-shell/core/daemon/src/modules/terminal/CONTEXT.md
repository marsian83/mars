# terminal (INTERFACE 3.1u)

Each shell's prompt and the terminal's rows of Settings > Terminal. Nothing runs while none of its
topics is followed; at start the module only makes its files match settings.toml, so an edit of it
by hand shows at the next login.

## Who reads what is written

- `~/.config/mars/theme/ghostty-terminal`: Mars's Ghostty config loads it after the person's own
  values would be read, so it wins. It holds a line for every row in settings.toml and nothing
  else. A pick that is the person's own value takes its key out of settings.toml, so a later edit of
  their file counts again.
- `~/.config/mars/theme/bash`: the picked bash prompt's id, read by `bash/prompt.bash` when a
  shell starts. `ghostty-bash` beside it, there only while a bash prompt other than bash's own is
  picked, has Ghostty load `ghostty-prompt.conf`, which runs that script.
- fish: two files under `$XDG_DATA_HOME/fish/vendor_*`. Their first line is how Mars knows them;
  a file without it belongs to somebody else and is left alone. They are written only while fish is
  the login shell; suggestions switched off for fish are on again once it isn't.
- zsh: mars-theme renders the pick and the two switches into `~/.config/mars/theme/zsh`.

## What applies without our file

`ghostty +show-config` prints only what differs from Ghostty's defaults, so it is read over
`+show-config --default`. Once our file exists it is hidden behind `/dev/null` with `bwrap`,
since Ghostty has no option to leave one file out. The answer is kept only while the `terminal`
topic is followed: the page may have been closed for an edit of the person's file.

Asking takes 0.1 to 0.35 s, so it runs beside the module's loop. The topic first has the values of
the last answer (Mars's own before any), then the new ones; only a pick of one of Ghostty's rows
waits. Without an answer the pick is written whatever it is, since nothing says it is the person's
own value. A query can also be ended by the SIGUSR2 meant for open windows, as it has their name.

## Which lines are missing (`terminal.lines`)

For people whose own Ghostty or zsh file doesn't load Mars's. In doubt nothing is said: a wrong
sentence is worse than none.

- Ghostty: `+show-config` names every file it loaded, each as `config-file = ?/full/path`. It is
  asked only when the person's config doesn't name Mars's, so on most machines nothing is started.
- Only the small file of a page is offered, never Mars's whole config: Ghostty reads the files a
  config loads after the config's own lines, so the whole one would overrule theirs.
- Two things of the person's stay in the way of those files, so a line that undoes them goes along,
  only when they are there, and the page says so. A font is a list in Ghostty: one of the person's
  own stays first and ours only fills its gaps, until `font-family =` empties the list. The prompt
  draws a cursor of its own unless `shell-integration-features` has `no-cursor`; the line keeps the
  other features. Neither is offered once the file is loaded: keeping one's font is then a choice.
- zsh: `util/zsh_setup.rs` follows the `source` lines of `~/.zshrc`, three files deep, without
  running them. A path it can't work out (a loop's variable, `$(…)`) in a file of the person's home
  is `Unsure`, except in well-known plugins, which load only parts of themselves. So is a
  `ZDOTDIR`. The line offered is Mars's whole setup: its parts need each other's order. It goes at
  the top of the file so that what the person sets after it wins.
- The folders of those files (and of the files they link to) are watched while the topic is
  followed, so a pasted line shows by itself, a moment after the save: an editor empties the file
  first. Ghostty's open windows are then told to read their files again, as they are after a pick.

## Your own prompt

Found by reading the start-up files, never by running them, so a prompt set in a file that one of
those loads is missed. Asking the shell instead would run everything in them from Settings.

## Lists

`theme/prompts/*.json` are recordings of real terminals, so they hold stand-in names
(`alice@laptop`); core swaps in this machine's on publishing, which keeps anyone's real names out
of the repo while each machine's previews show its own.
