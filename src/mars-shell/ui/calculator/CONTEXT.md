# ui/calculator

The Calculator's engine and the window's behaviour: the QML module `Mars.Calculator`, a plugin
`.so` linked to libqalculate and JKQTMathText. Words: GLOSSARY.md "Calculator". Why a plugin: docs/adr/0004.

## Why libqalculate, and what v1 leaves out

- The pure-Rust engines each cover one part: fend-core (units, fractions, bases; no matrices or
  calculus), kalk (calculus, complex; no units), numbat (units only). Stitched together they
  give less than libqalculate, which the launcher's `qalc` already installs.
- Left out of v1 on purpose: RPN (later, behind a setting), graphing (later, drawn in Qt,
  JKQTPlotter being the candidate, never through libqalculate's gnuplot), a standalone build for
  other distros (needs a default theme without mars-core), themes, custom key layouts, sounds,
  and solving from a photo.
- Raising an open Calculator: Hyprland erases an input serial once an activation token is minted
  from it (`SeatManager::serialValid` with `erase = true`), so a token mars-ui mints works once
  per shell input. The XF86Calculator bind focuses an open window itself in Lua instead; the
  real fix is exec children getting a token in Hyprland (issue #1350).

## Where the plugin lives

- mars-ui never links it. The plugin is built into `<build>/Mars/Calculator/`, next to the `Mars`
  module, so a build-tree mars-ui finds it through the `qt.conf` Qt writes beside the binary.
  `make install` copies it to `~/.local/lib/mars/qml/Mars/Calculator/`, which main.cpp adds as an
  import path relative to `~/.local/bin/mars-ui`.
- `mars-calculator-check` compiles the same sources into a test binary (it can't link a `MODULE`
  library) and is left out of `all`, so setup.sh never builds it; `tools/check` does. Its checks
  are one class per topic sharing one `Engine` (libqalculate allows one `Calculator` per process),
  so `enginecheck.cpp` has its own `main` rather than `QTEST_MAIN`. It points `XDG_DATA_HOME` at a
  temporary folder first: storing a Variable writes the definitions file.
- `mars-calculator-tex-check` tests the TeX converter on its own, the same way.
- `mars-calculator-window-check` tests the window's behaviour (`window_sources`) without
  libqalculate. `fielddrawing.h` writes a field as text with `|` for the caret and `[...]` for
  the selection, so expected edits read like what the screen shows.

## libqalculate facts the code relies on (checked against 5.13.2)

- One global `CALCULATOR`: `Engine` is a QML singleton, one per process.
- `Calculator()` calls `setlocale(LC_ALL, "")`, the value Qt already set. `Calculator(true)` would
  switch the whole process to the "C" locale, so it is never used; `useDecimalPoint()` keeps `.`
  as the decimal sign whatever the locale.
- `loadExchangeRates()` only reads the cached files (`~/.local/share/qalculate/`), falling back
  to the rates shipped in `/usr/share/qalculate/`, dated when the package was built. Its
  `fetchExchangeRates()` (curl) is not used; see "Exchange rates".
- Abort: `startControl()` / `abort()` / `stopControl()` around a synchronous `calculate()` on our
  own thread. `abort()` from another thread only sets a flag the evaluation polls, returns at once,
  and the calculation stops within about a millisecond (integrals, factor, sum, n! measured).
  The threaded API (`calculate(..., msecs)`, `busy()`) is not used: there `abort()` waits up to 5 s
  and then cancels libqalculate's own thread, which its own message calls unsafe.
- `startControl()` clears the abort flag, so an abort sent before it is lost. `NewestRequest`
  holds one mutex around the newest serial, `startControl()`/`stopControl()` and `abort()`: a
  request starts only if it is still the newest, and an abort reaches only a running older one.
- `calculateAndPrint` and `print` given a time limit start and stop control themselves, which
  would cancel ours, so the engine formats with `MathStructure::format`/`print`.
- Brackets: libqalculate closes a missing `)` and drops an extra one without a word, so
  `brackets.cpp` finds them before parsing.
- Unknown words: with `limit_implicit_multiplication`, a name libqalculate doesn't know stays a
  symbol (`"trace"`) instead of being split into units (`tr·ace`, `foo` as femto-byte·byte). The
  check walks the parsed tree for symbols, and for units that stand bare (`a + b` would be
  are + barn): a unit counts only inside a product with a factor that has no unit (`5 ft`,
  `10 m/s`, `x m`). The part after `to` is not checked. libqalculate's messages carry no
  position, so the word is found in the text.
- Run-together units: in that mode `kWh` stays a symbol too; libqalculate has no `Wh` unit and
  reads `kWh` as `kW·h` only without the limit. A symbol is taken as units when that split is all
  units and printing them back spells the word: `kWh`, `mAh`, `Nm` pass; `foo` splits into
  `fB·B` (`o` is a second name of byte) and `trace` into `tr·a·c·e`, so they stay unknown.
- A parse warning ("Misplaced operator(s) "*" ignored") means the engine read something other
  than what was typed, so it is an error. Calculation warnings (rates age) are not.
- `ans` is ours (qalc makes its own): a non-local `KnownVariable` in category "Temporary", which
  saving definitions skips.
- `1/0` is not an error in libqalculate: it leaves `0^-1` in the result and raises only a
  warning, so the engine looks for a zero base with a negative exponent.
- `to` targets: `parseToExpression` turns the part after `to` into print and evaluation options
  (bases, fraction, sexagesimal, scientific, roman, time, polar...) and returns what is left as
  a unit conversion. `to factors` and `to partial fraction` only raise flags, which the engine
  applies itself; `to bases` and `to calendars` (several results) are not supported.
  `base_display` must be set for `0xFF` rather than `FF`.

## Drawing TeX (JKQTMathText 5.0)

- The package installs its CMake config under `lib/cmake/JKQTPlotter6/`, a folder name
  `find_package(JKQTMathText6)` doesn't search by itself; it brings Qt Widgets along. Its imported
  target defines only the RelWithDebInfo configuration.
- `useFiraMath()` returns false on this build (Fira Math isn't embedded); `useXITS()` works. Only
  the roman and math-roman fonts are set to the theme's: `useAnyUnicode` also replaces the math
  font, and `\sum` then comes out as the text font's small Σ instead of the big operator.
- `parse()` returns true for an unknown command (`\foo`) too; the error is only in
  `getErrorList()`, so a view with errors draws nothing.
- Making a `JKQTMathText` costs 8 to 10 ms of font lookups every time, so every `MathView` shares
  one, made the first time TeX is shown (not when the window opens). A view typesets on the GUI
  thread into a `QPicture`; `paint()` runs on the render thread and only replays it.
- At `title` size a stacked fraction is about 26 px tall and an integral with limits about 37 px.
  The Echo line keeps its token height and `MathView` scales the drawing down to fit it, so the
  display never changes height while typing; a drawing wider than the line loses its left part.
  `\int` stays text-sized with its limits beside it, unlike `\sum`.

## Long results

`ResultLine` measures and `ShortNumber` writes: once the whole result no longer fits at `headline`
size, a plain number (digits, grouping, an optional `× 10^n`, as libqalculate prints them) is
shown in scientific with as many significant digits as fit, counting every character as a digit
(grouping spaces are narrower, so it never overflows). Its powers follow libqalculate: a
superscript for 1 to 9, `^n` otherwise, a bare `10^n` for a mantissa of 1. Anything else (units,
fractions) wraps instead. The tip shows `full` and Ctrl+C copies `clipboardText`, never the
shortened form.

## Threading

- The `Calculator` is created, used and destroyed on the engine's `QThread` only; the GUI thread
  touches nothing of libqalculate except `abort()` through `NewestRequest`.
- Every calculation runs there. Requests queue behind the definitions load, so keys typed before
  it are answered after it.
- A Live request aborts a running Live one; a commit aborts any running answer; a Live request
  never aborts a commit, it waits behind it. `cancel()` (Esc) stops the running commit and drops
  every queued request. A live answer that isn't from the newest request is dropped by its
  serial. A commit always answers, `stopped` when it was overtaken or cancelled, so the window
  never waits on it; only a finished commit sets Ans.

## Answer

- `result` is the value in the chosen number format, with narrow no-break spaces (U+202F)
  grouping digits. `exact` is the fraction form, set only when `result` is rounded and the
  fraction is exact and at most 20 characters (`11/12` beside `0.916 666 666 667`).
- Fixed is libqalculate's "no exponent" mode with `decimals` as both the least and most
  decimals shown.
- `rows`/`columns`/`cells` are set only for a grid: libqalculate's `isMatrix()` is also true for
  a vector of equal-sized matrices (what `lu` returns), which is shown as text.
- `tex` is the Echo line (tex.cpp), set only when it draws something the typed line doesn't
  show. While the text holds a Blank nothing is calculated: a Live answer carries only `tex`, a
  commit or a store fails with "empty blank" at the first one. Blanks are quoted before parsing
  (`withBlanksQuoted`), so libqalculate keeps each one as its own symbol.

## Matrix functions

libqalculate has det, inverse, transpose, rref, cofactor, adj and `rk` (matrix rank). The rest are
`MathFunction`s added at load (non-local, so never saved and unseen by qalc):

- `trace`, `minors` (cofactors with their sign undone) and `lu`. `lu(A)` gives `[L U P]` with
  `P·A = L·U`, pivoting on the first non-zero entry since the values are exact. A list of three
  matrices has no grid in `Answer` yet.
- `eigenvalues(A)` solves `det(A − λ·I) = 0` for a private unknown assumed complex. With
  libqalculate's default (real) assumption, `solve` drops the complex roots of a cubic
  (`[0 −1 0; 1 0 0; 0 0 2]` gave only 2); quadratics give them either way. A repeated root comes
  once (`[2 0; 0 2]` gives 2). Degree 5 and up has no closed form: libqalculate's own error
  ("Was unable to completely isolate eigenvalue.") is shown.
- `rank` stays libqalculate's statistics function (ranks a vector's values); keys insert `rk(`.

## Variables

- A Variable is a local `KnownVariable` in libqalculate (category ""), saved with
  `saveVariables` into `~/.local/share/qalculate/definitions/variables.xml`, the file qalc loads.
  Only that file is written: `saveDefinitions` would also rewrite functions and units.
- A name libqalculate already uses (a unit, constant, function or one of its variables) is
  refused, so a Variable never hides a unit from qalc in the launcher. Nearly every capital is a
  unit (A ampere, B byte, C coulomb...); the free capitals are E I M O Q X Y Z. `E` as a
  Variable leaves `2E3` reading as 2000.
- M is an ordinary Variable created by the first M+ or M−; `memory` is empty while it is absent
  or zero. M+ and M− bracket what they add (`M - (2+3)`): the line on screen, its selection, or
  Ans after `=`. On an empty line they do nothing, while →x… stores Ans: M+ adds what is shown.
- No key cuts a store short; only closing the window does, and then nothing is stored, nor by a
  store still waiting behind it. It answers with
  `stored` or `storeFailed`, both naming the Variable, so the grid sheet stays open (and keeps the
  grid) until its own name is answered; any other refusal shows as the line's error.
- A drawn grid is written as a vector of rows, each cell bracketed (`[[(1/2), (2)]]`): to
  libqalculate a one-row `[1, 2]` is a vector, which has no grid and could not reopen, and
  `(2+3)` stays one entry. Trailing empty rows and columns are dropped, an empty cell inside is 0.
- A new matrix takes the first free capital other than M (M+ would then add a number to a
  matrix). Clicking a matrix Variable opens its grid rather than inserting it, so its name gets
  into the line from the sheet's Insert, from saving a new grid, or by typing it.
- The matrix keys (det, inverse, transpose, rank, trace, Shift+⊞) apply to Ans right after a
  matrix answer, and wrap a selection: a matrix can't be retyped, unlike a number, where function
  keys start fresh after `=`.
- The →x… popover is the window's `Menu` with the letters as `overChoices`, opened under the
  →x… key: `KeyBoard.keyNamed` finds the `PadKey` by its key's name (`objectName`), since a
  struck key reaches C++ as a value and carries no item. Its name field takes the keyboard when
  it opens; the Menu gives it back to the line when it closes.
- A Variable is deleted from its chip's secondary menu. `ExpressionItem::destroy()` takes it out
  of the `Calculator` (only a local known variable: a built-in name is left alone), and
  `saveVariables` writes the file without it, so qalc and the next start lose it too. Deleting M
  empties `memory`. The line is evaluated again after, so a live result that used it goes. If
  the file can't be written, `deleteFailed` shows "Variables could not be saved" as the line's
  error, as a store's does.

## Exchange rates

- `exchangeRatesUsed()` after a calculation (reset before it) says which sources it read; the
  answer carries the oldest of their dates (`ratesDate`), which the display shows as a note.
- libqalculate's own age warning is off (the note shows the date), and `checkExchangeRatesDate`
  is not used: it marks the rates checked as a side effect and always says "fetch" for a zero
  time. `ratesStale` is its age rule (older than a day and an hour); `RatesTries` keeps when each
  file was last tried, and a download starts only when the rates are stale and one of the files
  wasn't tried in the last day. A try counts whether it worked or not, so a failure isn't
  retried that day, and one currency use downloads once.
- `fetchExchangeRates` blocks for up to 5 s per source, writes the calculator's own members and
  posts its failures as messages, so it can run neither on the engine thread (every answer would
  wait) nor beside it. `RatesDownload` fetches the files instead with Qt's network access, all in
  parallel, 5 s without data ending one. `exchangerates.cpp` copies what libqalculate 5.13.2's
  fetch knows: the file names and URLs (`getExchangeRatesFileName(n)`/`getExchangeRatesUrl(n)`),
  except source 3, whose four sites (jsdelivr, pages.dev, mycurrency, floatrates) only its fetch
  lists, tried in order until one gives a good body; and each site's marks: a body is taken only
  when it holds one mark of every group (`Cube` for the ECB) and is at most 1 MB (a bigger reply
  is aborted). A taken body is written whole (`QSaveFile`), so a failed source keeps its old file.
  Not copied: its retry of mycurrency with its own User-Agent after a "Bad Gateway", and fetching
  source 4 only after mycurrency.
- libqalculate dates a downloaded ECB file by its modification time (the bundled one by its
  `time`), so the ECB file takes the reply's `Last-Modified` before it is committed. libqalculate's
  fetch means to do the same (`CURLOPT_FILETIME` + `utime`) but never reads the time back from
  curl, so its own files are dated when written. The other files keep the time they were written,
  as libqalculate's do. On a reload, an ECB file no newer than the rates already loaded is dated
  today by libqalculate ("checked, nothing newer").
- Qt's network uses the system proxy settings by default (qt6-base is built with
  `system_proxies`, through libproxy), as libcurl honoured `https_proxy`; an application proxy
  (the check's) replaces them.
- One download at a time, gone when it ends. An ask while one runs starts nothing and marks no
  try. When any file was written, the engine thread runs `loadExchangeRates()` and answers again
  the newest request whose answer used rates: a live one through `answered` (dropped if no longer
  newest), a commit through `commitRenewed`, which reads the Ans from before that commit,
  sets Ans and replaces the committed answer on screen (`Entry::renewed`, only while that line is
  still committed) without a history line.
- `mars-calculator-check` turns fetching off (`setFetchesRates(false)`) except in `RatesCheck`,
  which routes Qt's network through a local proxy (`QNetworkProxy::setApplicationProxy`) that
  holds, refuses, or answers each host's tunnel with a throwaway certificate: no check touches
  the network. Its checks share one engine and its tries, so each uses sources no earlier check
  tried (EUR, then BTC, then ARS) and they run in that order.

## Words (autocomplete and browse sheets)

- The engine lists every active, visible unit, function and known variable with all its names
  (abbreviations, plurals, completion-only names), the reference name first. Prefixed units
  (`km`, `kg`) are not items in libqalculate, so they are never suggested. Unknowns (`x`) and the
  "Temporary" category (`ans`) are left out; a local known variable is the user's Variable.
- The list is sent again after every store, so a new Variable is suggested at once.
- Tab accepts a suggestion while some are shown and otherwise moves between Blanks; Esc first
  hides the suggestions (until the text changes) and only then is AC. Enter always commits.

## History

- One JSON object per line in `$XDG_STATE_HOME/mars/calculator/history.jsonl`, oldest first, so
  a new line is an append. A torn last line (a crash mid-write) is skipped on load.
- The newest 1000 lines are kept in memory. The file is rewritten to those only once it holds 200
  more, so most commits stay a single append. Reads and writes go through one single-thread pool
  in order; the loaded lines join any recorded before the load finished.
- Newest first, under day headings, unlike the mock's tape (newest at the bottom): the column and
  the popover then show the latest line without scrolling, and a new line arrives at the top.
- A result is inserted, and copied, without its digit grouping. libqalculate also writes U+202F
  before a unit, and ordinary spaces between the digits of a binary number and the entries of a
  matrix, so only a space between two digits goes, an ordinary one only outside brackets, and
  every other U+202F becomes an ordinary space, which other programs read. A fraction or a
  negative result is bracketed when inserted, since a leading `−` right after `=` would continue from Ans.

## The window's behaviour

The key tables, the arrangement, Shift and the input's edit rules are C++ (`Keypad`, `Entry`),
and QML only draws and wires them. Untyped QML JavaScript couldn't be unit-tested, and Qt's JS
engine lacks newer methods: `Array.prototype.flat` in the key grid made no key draw at all.

- `Entry` never touches the text field. It reads `text` and the selection through bindings and
  asks for `TextChange`s (`changeAsked`); `CalculatorDisplay.apply` performs them with the
  field's own `remove`/`insert`/`select`, so Ctrl+Z stays the field's. A line replaced after `=`
  is one change, applied as a remove and then an insert, so `text` changes twice.
- `Entry` talks to the `Engine` only through signals (`evaluateAsked`, `commitAsked`,
  `cancelAsked`) and `answered()`, so its checks need no libqalculate. Esc and the AC key both
  cancel a running commit; its `stopped` answer is dropped because editing cleared `pending`.
- Keys reach QML as value types: a `KeyBlock` holds a `QList<Key>`, and a `Repeater` over it
  gives each delegate a typed `key` as `modelData`. A struck key travels back to C++ whole
  (`chosen(key)` into `Entry.press`), including the fields QML can't see (`command`, `insert`).
- The ⌫ and ⊞ labels are Nerd Font codepoints in `keytable.cpp`; `PadKey` picks the glyph font
  from the codepoint.
- The double-press time for Shift comes from QML (`Application.styleHints`): `window_sources`
  link no Qt Gui (only `MathView` does), and the checks set it to 0 or an hour to force a slow or
  a double press.
- Typed keys the field handles itself (digits, letters, Backspace while editing) are left to it:
  `Entry.typed` returns false. Operators (`+ - * / ^`) always go through `insertion`.
- An operator (`+ − × ÷ ^ mod`) struck with no selection replaces the one before the caret, so a
  line never holds `+++`; `−` after `× ÷ ^ mod` is a sign instead, and `−` after `+` replaces
  it. With nothing to its left (line start, `(`, `;`) only `−` goes in. The pad's ⌫ deletes a whole function name (`sin(`, ` mod `), the
  keyboard's Backspace one character.
- ± flips the sign of the number (or `Ans`) before the caret. A `+` or `−` that joins it to
  something before it is turned over instead: `2−3` becomes `2+3` and back. Right after `=` it
  gives `−Ans`.
