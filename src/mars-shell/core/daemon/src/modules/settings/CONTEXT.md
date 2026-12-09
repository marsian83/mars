# settings: search and row links

The window, its process and `settings.commands` are in modules/CONTEXT.md ("theme, wallpaper,
settings"). This file is about finding a setting.

- The index is `ui/qml/settings/index.json`: data kept beside the pages it names, installed as
  `$MARS_PREFIX/share/mars/settings-index.json` (`src/mars-shell/Makefile`) and read by core
  from there. The UI never reads it.
- One entry per row title and section header of every page, as shown; a page's first entry
  is the page itself (its sidebar name), which is how core knows each page's name. `words` are
  what people type for that row ("timezone", "wifi password"). `tools/settingsindex.py` (run
  by `tools/check`) fails when a page's literal row or header title is missing from the index,
  or an index title is on no page, so the index can't drift from the pages. Rows drawn as a
  note (a secondary-coloured title) and caption/sub/note headers are not settings and stay out.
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
