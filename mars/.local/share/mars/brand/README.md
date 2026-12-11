# Mars mark

A disc split by a mountain ridge: light sky above, deep ground below, after Olympus Mons.

| File | Use |
|---|---|
| `mars-mark.svg` | Brand colours, 48 px and up: README hero, boot screen, about page |
| `mars-mark-small.svg` | Brand colours, 32 px and below: favicon, tray, tab |
| `mars-mark-mono.svg`, `-small-mono` | Follows the theme: `currentColor`, sky at half strength |
| `mars-mark-solid.svg`, `-small-solid` | One ink, no transparency: engraving, single-colour print |
| `mars-mark-white.svg` | On photos and brand-coloured backgrounds |
| `mars-app-icon.svg`, `-small` | Rounded-square app icon on space black |
| `mars-mark.txt`, `-small.txt` | Text-art mark for terminals (38×18 and 18×9), `$1` sky, `$2` ground: the copy sent to fastfetch's built-in logos, shown for `ID=mars` |

The text mark is a light `/` field with the ground's middle in heavier `76` digits, and the cut
between sky and ground is at least two rows of blanks. fetch spins logos in 3D and reads each
character's weight as height, so the ground stands out from the disc; a mark filled with one
character spins as a flat coin, and a one-row cut closes once fetch shrinks the logo.

The small drawings are separate on purpose. At 16 px the large drawing's cut is under a
pixel wide and the disc reads as a plain circle; the small one has a 2 px cut on the
pixel grid, a taller peak and a fuller disc. Switch at 32 px.

Colours: sky `#f47a4d`, ground `#b9341b`, space `#0b0909`. Leave clear space of a
quarter of the mark's width on every side.

Everything is plain filled paths (no masks, clip paths or gradients), so Qt's SVG
renderer, librsvg and browsers draw it the same. Make PNG or ICO files from these
with `rsvg-convert -w SIZE` (and `magick` for ICO); don't commit the results.

## App icons

Mars's own apps wear one family of icons,
`mars/.local/share/icons/hicolor/scalable/apps/com.marslinux.APP.svg`, named in the app's
desktop entry like any other app's. The files keep these colours in every theme, and other programs
show them so; inside the shell the bone takes the theme's text colour and the rust its accent.
`src/mars-shell/ui/src/design/appiconpicture.cpp` looks for those two exact colours,
and an icon without both is drawn as any other app's.

- Each is an outline (8 of 128 units) in bone `#e6dacb`, filled in its lower part.
- One rust `#e0683c` planet in each, whole or half risen, as a part of the thing: the Store's
  door, the Calculator's last key.
- Fills and strokes only, no masks or gradients, as for the mark.
