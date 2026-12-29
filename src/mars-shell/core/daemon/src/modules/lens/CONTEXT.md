# lens

Circle to search (SUPER+A): the system half. The ui's `qml/lens` draws the frozen screen and
sends the commands below. The topics are not in INTERFACE.md; this file is their interface.

## Topics (all state)

- `lens`: `{open: false, languages, language}` while closed. Open adds `shot {path, output,
  width, height}` (logical size; the picture is a PPM in `<core dir>/lens/`, removed on close),
  `screen` (`reading`, `ready`, `failed` + `screenError`), `selection` (`id`, `kind` area or
  words, `thumb` (empty until written), `thumbAspect`, `query`, `reading`, `text`, `empty` (the
  line shown with no text: reading, nothing found, or the error), `failed`, `meta`, `finds`),
  `translation` (the sheet's: `state` working/done/same/failed, `meta`, `text`).
- `lens.words`: `{words}`, the whole screen read, logical px, reading order, each with
  `up`/`down`/`home`/`end` (the word the keys go to) and `joins` (its highlight continues the
  word before's).
- `lens.codes`: `{codes}`, QR codes and barcodes on screen, each a find plus its logical box.
- `lens.overlay`: the screen translated in place: `state` off/waiting/working/shown, `items` with
  box, `text`, `ground`, `ink`, `size`.
- A find is `{text, kind (code, link, email, phone), uri}`; `uri` is null when nothing opens it
  (plain codes). A phone number's is `tel:` and its digits as `util::phone_number` reads them
  (`tel:+15550100`), opened by `com.marslinux.phone.desktop`, which asks before it calls.

They are separate so that a change to the selection doesn't hand the ui new words, codes and
overlay arrays: the ui's Repeaters over those rebuild every delegate when their array changes.

Notes go out as the event `lens.note {text}`: a failed or empty screen translation (it goes back
to off), a screen that couldn't be read, and paragraphs left out when only some requests failed.

## Commands

Reading ones work in a dev core: `lens.open` (grab, answer `shot`), `lens.close`,
`lens.select {x,y,w,h}`, `lens.pick {first,last}` (screen word indices), `lens.clear`,
`lens.section {x,y}` (answer `{box: [x,y,w,h] | null}`: a tap), `lens.translate {text,
language}`, `lens.translate_screen {language?}` (none: off), `lens.language {code}` (kept in
`~/.local/state/mars/lens.json`), `lens.read_picture {path}` (a PPM file: answer `{text}`, empty when
there is none; at most 64 MB, two at a time; needs no open lens, and runs beside whatever is open: Zen copies an image's words with
it, `share/mars/browser`). Acting ones (refused when observing): `lens.copy {text}`,
`lens.copy_image`, `lens.save`, `lens.search {text}`, `lens.image_search`,
`lens.open_link {url}`. Links open through `spawn.open`, notes through `notify.post`. Commands
are never merged (`latest_key` is none): a select and the copy right after it must both run, in
order; the ui keeps at most one `lens.pick` waiting instead.

`lens.open` is the `ui` role's alone (`denied` for anyone else). Its grim is core's own, which
the privacy indicator never shows, and the answer and `lens.words` hand the screen to whoever
asked: from the shell that is the frozen screen on view, from any other client a capture
nobody sees. A live core gives `ui` only to mars-ui (`daemon/src/CONTEXT.md`, Connections).

## What runs at once

- On open: the screen's OCR, its code scan and the tap finder's picture work, each its own task.
- On select: the crop is the only thing the reply waits for. The screen's words and codes
  inside the area show at once; the area's own OCR (small text is read better doubled), code
  scan and thumbnail run side by side and each lands on its own. An area OCR that finds nothing
  keeps the screen's words.
- On pick: the thumbnail is written after the reply.

## Outside facts

- The shot is `grim -o OUTPUT -t ppm PATH` of Hyprland's focused monitor, run by the capture
  module (`capture.shot`) so the privacy indicator knows it as Mars's own, asked fresh (the
  `hypr.monitors` topic can trail a focus change). PPM because core and Qt both read it
  without decoding work, and tesseract and zbarimg take it as it is. The logical size is the
  picture's over the monitor's scale. `MARS_CORE_LENS_PICTURE` (a PPM) stands in for the screen
  in tests, at scale 1 and with no output.
- tesseract: `--psm 3 tsv` on stdin, `OMP_THREAD_LIMIT=1` (its threads made a full screen
  slower, 3.4 s to 2.0 s). The picture is greyed, inverted when its median is dark, and doubled
  with Lanczos when its longer side is under 1600 px; words under confidence 30 are dropped
  (noise off icons). English only (`ocr::LANGUAGES`).
- The resampling copies Pillow's (support stretched when shrinking, normalised taps), the
  grey copies its ITU-R 601 luma, `median` its histogram median, the section finder's edges
  its FIND_EDGES kernel (the border rows kept as they were) and MaxFilter(5) (edges repeated).
  There are no goldens; the tests pin the
  behaviour.
- zbarimg's XML: data in CDATA, `format='base64'` when it isn't text; boxes are the polygon's
  bounds. It reads files only, so an area is written as `area-N.ppm` and removed after the scan.
- translate-shell (`trans`, Google's free web endpoint, no key) prints `[ Source -> Target ]`
  last, with names like `Fran\u{e7}ais`; the line is missing when nothing was translated. The
  text goes after `--`: trans reads an argument starting with `-` as its own option. The whole
  screen goes as `[1] text [2] text` chunks of up to 1800 characters, three at a time: one
  request per paragraph gets HTTP 429 from Google. Markers come back as `【1】` or `［1］` too.
  Bracketed numbers already in the text (citations) are sent as `⁅1⁆`, which Google keeps, and
  turned back afterwards. A failed chunk is tried once more after 1.5 s (a 429 passes); a
  timeout is not.
- Image search: the browser has to upload (the results link only works with the cookie the
  upload sets), so core writes a self-submitting page with the picture in it to
  `~/.cache/mars-lens/lens-upload-<ms>.html` (the user's cache, also from a dev core) and opens
  it. The browser reads it once on load, so it is removed a minute later, and the folder is
  emptied when core starts (a restart inside that minute). The endpoint is unofficial.
- Save goes to `screenshots` in the Pictures folder `user-dirs.dirs` names (`~/Pictures` when it names none), `lens-%Y-%m-%d-%H%M%S.png`,
  `-2`, `-3`... when that name is taken.
