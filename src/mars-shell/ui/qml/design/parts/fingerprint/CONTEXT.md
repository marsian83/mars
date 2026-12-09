# parts/fingerprint

The fingerprint parts: Settings > Fingerprint, the lock screen and the administrator prompt
(the drawing itself: src/design/CONTEXT.md, "FingerprintPrint").

- `FingerprintMark` is every small print (Settings' row leads, the lock's field slot, the
  sheet's touch block). Its API is fixed because the lock and the sheet code against it:
  `size` (it draws in a size x size box from its own corner), `shown`, `reading`, `matched`,
  `refuse()`. One colour (fg, the accent once matched) at `markRestAlpha`, full while reading
  or matched. Matched, it is painted `markPopRoom` larger (`textureSize`) and drawn down, so the
  POP past 1 stays sharp; at rest it paints at its own size. `textureSize` is in logical pixels:
  QQuickPaintedItem multiplies it by the device pixel ratio itself. Screen readers skip it. In and out: opacity on FADE with scale `markFrom` to 1 on ENTER, back to
  `markFrom` on LEAVE; reading sinks it to `markReadingScale` on PRESS; a match tints it on
  `stateMs` and kicks a POP (`printKick`), under whatever leave is running; `refuse()` is the
  shared `Shake`. It is made at rest: a row's mark doesn't arrive with every new row.
- `PrintRing` is the adding view's picture: the print inside a ring of one `Arc` segment per
  touch, all made once `touches` is known, so a touch never makes an item. `touches` 0 means the
  reader didn't say: one plain track instead of segments, and each good touch lights
  `printStepShare` of what is left, so the print nears full without reaching it before the
  end. `share` (lit share) is what the edges guidance follows, so it never needs the count.
  `reading` (finger on the reader) is the mark's reading look: the print sinks to
  `markReadingScale` on PRESS and its ridges brighten to `markRestAlpha` on FADE. One `lit` spring
  (GLIDE) carries the share done into the lit print, the one value crossing into C++ per
  frame. The lit print is a second `FingerprintPrint` with no ink over the dim one, so a
  failure fades it (and the lit segments) by opacity, with nothing going dark piece by piece.
  Progress only climbs while a run lasts; a lower share means a new run and jumps there,
  under the failure's fade. A good touch kicks the face's scale down on POP; a bad one shakes
  it. Completion pops the last segment, fades a whole ring over the gaps, takes the print to
  `printGone` on LEAVE and pops the check from `printCheckFrom`, all at once (a staggered
  sequence would need timers between its steps). `settle()` jumps everything to the
  present state, for a view that comes back for a new run.
- `PrintRing` is a progress bar to screen readers: "3 of 8" (a share when the count is unknown),
  a missed touch said before it.
- `EnrolStage` lays out the adding view: ring, heading (the danger tone on failure), the
  message (`SwappedLine`: the new words appear and fade in, no wait for the old to leave), the
  naming block in a `Grow` made with the view and opened for naming, and the buttons. Its
  spacing is the `stage*` tokens, for any picture-over-words view; `stageAbove` is
  `emptyAbove`, so the ring sits where the empty page's print did.
- `QuietPrint` is the empty page's picture (in an `EmptyState`); `NameSuggestions` the quiet
  name choices under the naming field (`PillButton`s, left-aligned: `Flow` has no centring).
- `Enrolment` is the adding words and the last step, shared by Settings' adding view and the
  Welcome's fingerprint row: the heading and message for each `enrol` phase (the ring's
  `share` decides the edges guidance), and `finishByDefault`, which saves the new print under its
  default name (`fingerprint.name` with ""). A view that doesn't ask for a name calls it as soon
  as `naming` begins; `enrol_stop` there would leave the print without its naming step.
