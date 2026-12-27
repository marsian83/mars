# qml/lens

Circle to search (SUPER+A, `mars-shell toggle lens`). The numbers below come from
frame-by-frame recordings of the original. Core's side and the topics:
`core/daemon/src/modules/lens/CONTEXT.md`.

## Coordinates

Everything chosen is in "doc" coordinates: logical px of the frozen shot. The card's view is
`widget = doc * k + offset`, k shrinking to 0.965 as it opens and the offset carrying the pan
(LensCanvas `toDoc` / `toView`); the pills and chips are placed in widget coordinates from it.

## Timings (from a frame-by-frame recording of the reference lens)

- Opening: k and the card's corners (26 px) over `Tokens.freezeMs` 420 on OutCubic, from the
  first frame; the wash fades in with it.
- An area grows out of its middle 30% (or glides from the last one, re-circled) over
  the `reveal` spring (`Feels.reveal`).
- The rest follow first-order lags as envelopes: the wash in
  at 10/s and out at 14/s (`Feels.wash`), the area's shade and the words' highlight 16/s
  (`shade`), the pan and the laid-over translation 12/s (`shift`), the stroke 18/s once let go
  (`ink`), which first drops to 0.6. The aura turns 140°/s only while something is busy.
- The wash's drift moves about 0.3 px a frame at 120 Hz, so its ticker runs at 25 Hz
  (`FrameTicker.interval`); a still wash draws nothing.

With Reduce motion on (`CoverPose`) the card is at its size, corners and place from the start and
only fades in with the wash; the wash and the aura stand still, the sheet's spinner says it is busy.

## Behaviour

- `lowLatency` (`src/shell/CONTEXT.md`, "Frame pacing"): the stroke is drawn under the pointer,
  and without it each frame waits a refresh while the wash and envelopes animate.
- Every lens surface is opaque glass (`ground: 1`, not `blurred`): it sits over the frozen shot
  in its own window, where the compositor's blur can't reach, so a see-through ground showed the
  shot's text sharp through the search field.
- Pills: the top bar only fades (it spans the screen); the search pill grows from 0.7 at the
  bottom, the sheet from 0.96, the context pill and chips from 0.92 toward their selection.
- A loop smaller than 16 px past its 8 px pad is a tap: a word, else core's section under the
  point, else it clears. With words chosen, a drag on text changes them; a press inside a
  multi-word choice drags its nearer end; Shift moves only the focus end.
- An area's frame is dragged to resize it, in circle mode: a press within 12 px outside its line
  or a quarter of its shorter side inside (12 px at most) takes that edge, and both edges where
  the corner mark's arm reaches (`CornerMarks.arm`). The area keeps to the shot and to 24 px a
  side, or its own side when that is less. A press that moves under 4 px is the tap it always
  was (a one-line area is mostly frame).
- While an edge is held, `Choice.box` is still the area core has; only what is drawn follows the
  pointer (`resizedBox`), and core hears on release (`lens.select` crops and reads). So the
  card's slide waits too: a pan under the pointer would move the edge it holds, which moves the
  pan again.
- The card slides up so the sheet doesn't cover the choice, never pushing it under the top bar
  (84 + 50 px).
- Keys (LensKeys): Escape steps back one thing at a time; letters are shortcuts only while the
  sheet is up and no field has the keyboard; typing with nothing chosen goes into the search
  pill. A field forwards its keys first.
- The sheet's text is the user's to edit: copy, translate and search use what it holds now.

## Waiting on core

- Choice keeps at most one `lens.pick` in flight and one owed (held Shift+arrows coalesce), and
  an action asked for meanwhile (Enter, a letter) runs once the picks are through, so it acts
  on the sheet's text for the last pick.
- A tap's `lens.section` answer is dropped if the choice changed since the tap.
- A tap while the screen is still being read waits for the words (the badge for text mode
  spins, the pointer is busy), so a tap on a word picks the word, not a pixel section.
- The frozen picture failing to load closes the lens, so the next SUPER+A opens it again.
- The translation language lives in core (`lens.language`), so it outlasts the lens and the ui.
