# Building pointer themes

`build` turns one pointer theme (the author's drawings plus their ready-made Xcursor files, or
the vendored `shapes.toml`) into one icon-theme folder holding both formats: `index.theme`,
a hyprcursor theme (`manifest.hl`, `hyprcursors/*.hlc`) and Xcursor files (`cursors/`).

## Xcursor files

- Little-endian words. File header: `Xcur`, header size (16), version `0x10000`, entry count,
  then 12-byte table entries (type, subtype, position). Images have type `0xfffd0002`; their
  subtype is the nominal size. Comments (`0xfffe0001`) are skipped.
- Image chunk: header size (36), type, nominal size, version (1), width, height, click x,
  click y, delay in ms, then width x height pixels as premultiplied ARGB (`0xAARRGGBB`, so the
  bytes are B, G, R, A). Sides are at most `0x7fff`.
- An animated pointer is several images with the same nominal size, in table order.
- The image size can differ from the nominal size, so click spots are kept as fractions of the
  image and placed again on every image written.
- In a theme's `cursors/` folder the real files are the shapes; symlinks are other names for
  them (often chains, and some point at hashes). Links must resolve to a file in that same
  directory. Shape names become filenames and lines in hyprcursor metadata.
- External themes can come from the user's icon folders or archives. The reader bounds the
  table, pixel count and image count, including repeated references to the same image.
  A bitmap may grow when scaled to the requested size and double it, so the 32 MiB per
  shape and 128 MiB per theme limits also apply to the resized output.
- libXcursor picks the image set nearest the asked size; writing size and size x 2 covers
  1x and 2x screens.

## hyprcursor themes

From hyprcursor 0.1.x (`libhyprcursor`, `hyprcursor-util`, `docs/MAKING_THEMES.md`):

- A theme is a folder under `~/.local/share/icons` (or `~/.icons`, `$XDG_DATA_DIRS/icons`)
  with `manifest.hl`. It is found by the manifest's `name` or by the folder name, so both are
  the request's name. `cursors_directory` names the subfolder of `.hlc` files.
- Each `.hlc` is a zip of one shape folder: `meta.hl` plus its images.
- `meta.hl`: `resize_algorithm` (bilinear, nearest, none), `hotspot_x`/`hotspot_y` as fractions
  (placed at `round(side * fraction)`), one `define_override = NAME` per other name, one
  `define_size = SIDE, FILE[, DELAY_MS]` per image. Several images with the same side are an
  animation; a delay must be above 0 or it is ignored.
- One shape is all SVG or all PNG, never both. For SVG the side is ignored (written as 0) and
  every frame is its own file; the library renders it at the asked size. For PNG,
  `bilinear` lets it scale from the nearest larger side when no side matches.
- Folder and file names must match `[A-Za-z0-9_.-]+`; images are written as `frame-N.svg` and
  `SIDE-N.png` for that reason.
- `hyprcursor-util --create SRC --output OUT` writes `OUT/theme_<manifest name>/`. When that
  folder exists it asks on stdin before deleting it, so `OUT` is always a new folder and stdin
  is closed. It only checks that each shape's first image exists.

## Choosing drawings or bitmaps

- A shape's candidates are the drawings named for it or any of its other names, in this
  order: numbered frames in a subfolder of that name, numbered files `NAME-NN.svg` /
  `NAME_NN.svg` beside it, the single `NAME.svg`, then each numbered file alone, highest
  number first (size versions such as `default_32.svg`). Frames sort by number.
- Only candidates with the ready-made frame count are tried. A single SMIL-animated SVG or a
  still drawing standing in for an animated pointer therefore falls to bitmaps.
- A candidate is used when every frame, rendered (and recoloured) at the largest ready-made
  image's size, matches that image's alpha. Alpha only: a Custom colour compares recoloured
  drawings with ready-made images in another colour.
- Match rule: summed alpha difference at most 10 % of the alpha covered by either image, and
  no pixel off by more than 115 of 255. Measured on Bibata Modern Classic v2.0.7 against its
  SVGs: correct redraws differ by 1-3 % with the worst pixel at 0.40 (at 24 px) and 0.26 (at
  96 px); the closest different drawing (hand1 against hand2) differs by 23 %; the same
  drawing moved 2 px at 96 px differs by 7-14 %.
- The pixel limit catches marks that change little area. Phinger draws its click spot into
  every SVG as a 1-unit `#FF3DFF` square at 50 % opacity in a group `id="hotspot"`, which its
  own build leaves out; so does `marker.rs`, before the likeness test, the hyprcursor files
  and the cards. Kept in, it sent the arrow and 12 other shapes to bitmaps (blurry when
  shaken) and showed as a tinted pixel where it lay on the art. Without it Phinger dark is
  42/44 drawn (the two spinners are bitmaps).
- Alpha can't tell some pairs apart (zoom-in and zoom-out share an outline); the names decide
  those.
- With `ReadyMade::Shapes` there are no bitmaps to fall back to: a shape without a usable
  drawing is an error.

## Recolouring

Stand-in colours in the authors' SVGs (Bibata, macOS): `#00FF00` fill, `#0000FF` outline,
`#FF0000` Bibata's busy ring. They appear as uppercase 6-digit hex; any case is accepted and
longer hex runs (`#00FF00AA`) are left alone.

## Putting the theme in place

Everything is written in `.NAME.<8 hex>.building/` beside the target folder (random, so a
build that outlived its caller never shares or deletes another's), then swapped in with
`renameat2(RENAME_EXCHANGE)` (a plain rename when nothing is there yet), so readers see the
old theme or the new one, never half of one. Every file and folder of the theme is fsynced
before the swap: an installed folder is never checked again, so after a power loss it must not
hold empty files (ext4 orders data before a rename only when it replaces a file, not for new
files in a new folder). hyprcursor and libXcursor don't see the work folder: its manifest and
`cursors/` sit one level down. Callers still build one at a time per name (`build_claim.rs`),
so two swaps into one folder never race.
