# terminal (INTERFACE 3.1u)

Each shell's prompt and the terminal's rows of Settings > Terminal. Nothing runs while neither
topic is followed; at start the module only makes its files match settings.toml, so an edit of it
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

## Your own prompt

Found by reading the start-up files, never by running them, so a prompt set in a file that one of
those loads is missed. Asking the shell instead would run everything in them from Settings.

## Lists

`theme/prompts/*.json` are recordings of real terminals, so they hold stand-in names
(`alice@laptop`); core swaps in this machine's on publishing, which keeps anyone's real names out
of the repo while each machine's previews show its own.
