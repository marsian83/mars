# Icon swaps

How one icon turns into another on a button. `SwapGlyph` (glyphs/) is the only thing a control draws
its icon with when that icon can change; everything here is what it loads for the change.

## Using one

- `glyph` is the icon shown now. `swap: GlyphSwap { among: [Tokens.glyphMic, Tokens.glyphSend] }`
  makes its changes animate and names every icon it can show, so the button keeps the width of the
  widest. A button with two jobs is one button whose glyph changes, never two buttons shown in turn.
- Without a `swap` a glyph cuts when it changes. A list hands its rows other data all the time, and
  those must not animate, so a control asks for the animation.
- A control that draws an icon takes a `swap` and hands it to its `SwapGlyph` unread: a new setting
  goes on `GlyphSwap` and reaches every control.
- `feel` is the spring, `Feels.swap` unless the use has a reason. Any feel works: each drawing is a
  pose for a place between 0 and 1, past either end included.
- `busy` turns the icon into the `Spinner` and back.
- `drawing` is a drawing of the use's own, for when why the icon changed matters: the composer hands
  over `SendOff` when a message goes, and leaves it out when the text is only deleted. It runs from
  the icon that leaves (0) to the one that comes (1). Left out, `IconSwaps` picks by the pair.
- An icon that changes while hidden, or from or to none, changes at once.

## Adding a drawing

- Every new pair of icons gets a drawing of its own: one file here and one line in `IconSwaps`. Until
  it has one it melts (`Melt`), which suits two solid shapes and turns fine detail into a blob.
- Say what the thing does, not how a shape becomes another: a mic's stand folds into wings, an eye
  narrows as the slash goes through it. A squashed glyph is not a drawing: draw the part that moves.
  Something should lead and something follow: `at` is the spring, `after` the same spring chasing
  it, `speed` what a flinch or a stretch is made of (0 at rest, so the end pose is exact).
- The line is written in one direction. `SwapGlyph` runs it backwards for the other, and turns it
  round where it is when the icon changes back halfway. Once it has arrived, a change back starts a
  drawing of its own, so a message sent right after its last letter still flies off.
- A drawing works in the icon font's 24 units to the em, 0,0 at the glyph's middle. At 0 and 1 it must
  lie over the font's glyph. The glyph's outline (fontTools) gives the points: x is
  (x - advance / 2) / 41.6, y is (355 - y) / 41.6, where 355 is the middle of the font's line.
- Drawn opaque into one layer, `reach` units wide, that carries the ink's alpha: parts may overlap
  without showing. What leaves the layer is cut.
- `gallery swaps slow` (qml/dev) shows them all.

## At rest

The font's glyph alone. The drawing is loaded when the icon changes and dropped when it stands
still; only a `busy` one stays, since a new `Spinner` would start its turn over.

A drawing can't end on the glyph's exact pixels: Qt moves plain text onto whole device pixels, and a
layer at 1.6x is often a rounding error off the grid, which stretches it by a pixel. Swapping one for
the other hopped by up to a pixel, seen most on the camera. So once a drawing stands still it fades
into the glyph, drawn as text beside the layer. The two opacities are chosen so what lies under both
keeps the ink's alpha.

Reduce motion: every pair crossfades on `FADE` (`Melt` without its blur).
