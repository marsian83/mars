# Design and motion rules (mars-shell ui)

Read this before building or changing anything in `qml/`. It says how things should look, move
and react in this shell, in Qt Quick terms. Where it names a value, the value lives in
`feels.json` (springs) or `qml/design/Tokens.qml` (everything else); this file never adds one.
Where feels.json's `means` and a rule here disagree, `means` wins and this file gets fixed.

## 0. One place

- Look and motion live in `qml/design/` and are opted into. A panel never hand-rolls a shadow,
  blur, radius, colour, fade, slide, spring choreography another panel could want, scroll glide,
  scroll indicator or press look. If it's missing, add it to `qml/design/` (or a token) first,
  then use it.
- One way per kind of thing: every menu is `Menu`, every panel is `Popover` + `Presence`, every
  list scroll-into-view is `Glide` (an item view's is `ScrollList`/`ScrollGrid.reveal`), every
  scrolling list is `ScrollBox`, every row is `ListRow` / `SettingsRow`, every label is `Txt`
  or `Glyph`. Before adding a picker, confirm or popover, grep for the existing one and route
  through it.
- A panel may compose its own choreography (the OSD, the dictation pill) from `Spring` +
  `Feels.<name>` only. The moment a second panel wants the same move, it moves to `design/`.
- Never write inspirations into code or comments. Describe what the thing does.
- More of a setting opens in one of a few ways, picked by what is inside, never by taste
  (`docs/adr/0012-settings-open-deeper-three-ways.md`):
  - One or two rows that matter only while a switch is on are **revealed rows** under it.
  - Anything to look through or adjust (several settings, a list, a preview) is a
    **subpage**: a row ending in ›, sliding in from the right on `Pages` like a panel's pages,
    ‹ and Escape going back.
  - A few settings that belong to one row may **unfold** in it, one row at a time and never a
    fold inside a fold; the row names the titles it `holds`, so search can open it.
  - A task that ends in a decision (add, change a password, confirm) is a **sheet** with
    Cancel and Done, opened from a button, never from a › row.
  - An ⓘ opens an **explainer** while hovered or focused: a large card saying what the setting
    does, animated where that helps, holding no control. It takes the place of a sub line that
    only explains; a sub line saying the row's state stays. A strip of choices that are easier shown
    than named opens the same card for the choice under the pointer (`Segmented.preview`). Nothing
    else pops over a page.

## 1. When to animate at all

- What you touch behaves like a real thing: it has weight, keeps your speed and gives at its
  limits. What you command is simply done: speed beats realism.
- Every animation names its purpose: feedback (a press), where something came from or went
  (a panel out of its bar icon), a state change made legible (a toggle's slash), or a change that
  would otherwise jump (a row arriving, a card growing). "Looks nice" on something seen often is
  a reason to delete it.
- Frequency decides how much. Hundreds a day (keys inside a panel: arrows, Tab, page keys,
  selection moving, typing): no animation, the change is instant. Tens a day (hover, list
  sweeps): a tint at most. Occasional (opening a panel, a toast, a menu): the normal feels.
  Rare (first run, a finished long job): the only place for extra delight.
- A panel opened by a key (launcher, OSD) still gets its entrance, but it must take input from
  its first frame: typing, Enter and Escape never wait for motion.
- Data the user reads does not move for style. A number changes in place (`num`); a level
  glides only because its value really changed. Nothing counts up or redraws from zero on open.
- Decoration fades or stays still. Only the thing the user acted on, or the thing arriving,
  travels.
- When in doubt, delete the motion. A change that would jump gets the smallest bridge (a fade or
  a `Grow`), not a show.

## 2. Which properties

- Animate what the scene graph can redraw without laying anything out: `opacity`, the item's
  `transform` (`Scale`, `Translate`, `Rotation`), `scale`, `rotation`, and `x`/`y` of an item that
  is not inside a positioner or layout. `Rectangle.color` and shader uniforms are also cheap.
- Never animate `width`, `height`, `implicitWidth/Height`, anchors or margins, `Layout.*`,
  `font.pixelSize`, `radius` or `border.width` per frame. They re-polish positioners, re-shape
  text or rebuild geometry each frame. The only exceptions are the design system's room-openers
  (`Grow`, `Reveal`, `Arrive`, `Swipe`'s fold), which clip and stay short. Don't add more.
- Move with `Translate` / `shift`, not by changing layout. A dragged card is drawn moved
  (`Presence.shift`) and laid out once, on let-go (`Detach`).
- Scaled text: `Text.NativeRendering` is hinted to the pixel grid and looks wrong when scaled.
  Anything that scales text goes through `Presence` (its `layer` cache while moving) or another
  design component that does the same.
- Never scale a surface up from nothing. Surfaces start at `Presence.shrink` (0.90) or the
  menu's `from`, with opacity 0. Small things (a glyph, a reaction button) may start smaller
  (`PopIn.start`), because their travel in pixels is small anyway.
- Scale from where it came from: a panel from its bar icon (`Popover.hang` sets
  `Presence.origin`), a menu from the point it was asked at (`Menu.at`), a toast from its edge.
  Only things with no trigger (a centred sheet, the lightbox) scale from their centre.

## 3. Springs and timing

- Motion is `Spring { feel: Feels.<name> }` on the window's `FrameClock`. Pick the feel by what
  the motion means (feels.json `means`), never by how it looks in one panel:
  - arriving: `ENTER` (panel), `UNFOLD` (menu), `ARRIVE` (a row into a list)
  - a card taking its content's new size: `FIT` (Popover and Sheet cards do it themselves)
  - going: `LEAVE`; opacity with any of these: `FADE` (quicker than the scale beside it)
  - a value moving (a level, a number's bar, a scroll, a room-opener's height): `GLIDE`
  - a finger's level: `TRACK`; a page let go of: `PAGE`; the bar's pill sliding: `LEAD` + `TRAIL`;
    a strip of choices' thumb: `LEAP` + `GATHER`
  - an icon turning into another: `SWAP` (`SwapGlyph` does it); a toggle's mark: `SNAP`; an icon
    reacting: `POP`; a refusal: `WOBBLE`; a press: `PRESS`
  - a rubber band let go: `STRETCH`; something floating away: `DRIFT`
- Never `SpringAnimation`, `SmoothedAnimation` or a `NumberAnimation` with an easing for motion.
  They don't share the maths, lose speed when retargeted, and mars-theme can't read them.
- The fixed eases that exist stay the only ones: `Tokens.stateMs` (a tint or colour),
  `Tokens.slideMs` on OutCubic (a page or revealer slide), `Tokens.switchMs` and
  `switchColorMs` (the switch). No other duration in ms, and no arithmetic on these
  (`stateMs * 4` is a new duration: make it a token or don't).
- No response/damping numbers in QML, ever. A new feel is one line in `feels.json` with its
  `means` and its `MARS_FEEL` in `spring.h`; `tests/springcheck` must pass.
- The house feel is quick with a visible overshoot on arrivals: about 98% of the way in
  ~150 ms or less, and the overshoot big enough to see in pixels. Check it: overshoot fraction
  times the travel in px. Under ~1 px it doesn't exist. Simulate (springcheck's maths) before
  calling a spring bouncy or not.
- Overshoot only where the meaning has force: arriving, toggling, a band let go, a reaction,
  a card taking a new size.
  Never on leaving, values, scrolling, flights or a page let go of (damping 1).
- Smaller things need a little more bounce to read the same as bigger ones; a large card with
  a small widget's bounce looks heavy.
- Ends don't wait for tails: an arrival is done once it's within half a pixel and slow
  (`Presence._inPlace`), a leave once opacity is under 0.02 or `LEAVE_LIMIT_MS` passed.
- Nothing ticks at rest. No `Timer` that steps a visual each tick (exceptions, documented with
  them: the `Marquee`'s whole-pixel step and `FlowTile`'s slow flow). Loops run only while on
  screen (`OnScreen.shown`), not merely visible.

## 4. Interruption

- Every motion can be caught and turned around. Change a spring's `target`; it keeps its value
  and speed. `jump()` is only for starting from rest, a hidden window, or a finger that holds it.
- Never `restart()` an animation `from:` a fixed value when it can be triggered again while
  running. Pressing twice must turn it, not snap it back to the start.
- Open while leaving: it comes back from where it is (`Presence.enter`). Leave while arriving:
  same. Never queue one motion behind another.
- Input is never locked while something moves. The only thing disabled during motion is the
  thing leaving (a menu fading after a choice keeps the keyboard in its catcher and forwards it).
- Two axes move on two springs (Presence's scale and rise). One spring on a 2D distance desyncs.
- A `Behavior` is fine for a tint (`ColorAnimation` on `stateMs`). For anything that moves, use a
  spring: a `Behavior` restarts its duration and drops the speed.
- No frames coming (window hidden, output off): springs arrive at once, leaves end on their
  timer. Code that waits for a motion to finish must also be fine when it ends instantly.

## 5. Enter, exit, choreography

- One entrance per container. When the card enters, its rows are already there. No stagger on
  anything opened often (menus, the launcher's rows, lists).
- The one stagger is `PopIn` (a row of choices, `gapMs` apart). Keep the whole wave short; past
  about six items the rest arrive with the sixth.
- Leaving mirrors entering: same path back, shorter, no overshoot, all at once (never a reverse
  stagger). A detached card flies home (`Presence.setHome`).
- A menu put away by its choice fades (`LEAVE`); put away any other way (click outside, Escape)
  it's gone at once.
- A thing leaving a list gives up its room while it fades (Swipe's fold, the toasts' slide),
  not after.
- The container and what changes inside it are one motion: the same feel family and the same
  moment (a card's `Grow` on `GLIDE` with its rows).
- Direction follows the action: deeper or later comes in from the right and goes back to the
  right (`Pages`, `SlideStack` with `dir`).
- Secondary motion lands on its cause: the icon pops on the toggle, not on the hover before it.
- What stays still: the bar while panels open, a card's chrome while its contents swap,
  dividers, badges, headers, and every number being read.
- Never animate over a frost or scrim. The frost is its own layer, drawn once (`Frost`), and the
  sheet comes after its first frame.

## 6. Gestures

- Two phases. While the finger is down the thing is the finger: write the position with
  `jump()` (or `shift`), no spring, no easing. On let-go a spring finishes, seeded with the
  finger's speed (`spring.speed = v`).
- Keep the grab offset: the knob or card stays where it was taken (`Slider.grab`, `Detach.grab`),
  never re-centred under the pointer.
- A level moved indirectly (the OSD bar under a drag) may follow on `TRACK`. A dragged object
  never trails.
- The press is the control's alone: `TapHandler` with `ReleaseWithinBounds`, or
  `preventStealing` on a `MouseArea`. A drag that starts on a button doesn't move the card under
  it, and the button clicks only if let go over it.
- Decide the axis once, after a few pixels (`Swipe.axisPx`, `Detach.movePx`), then track
  1:1. The other axis goes on to the list.
- Speed comes from the last ~80 ms of samples (`Swipe.speedMs`) in px/s on `Clock.monotonic`.
  A touchpad's `WheelHandler` has no speed of its own: sample it. Its let-go is `ScrollEnd` or
  ~200 ms of silence (`letGoMs`). Mouse wheel notches step; they are not a drag.
- Let-go decides on distance or speed: far enough (`awayShare`) or flung (`flick`), and a fling
  back against the way cancels. A flick never needs to cross the distance too.
- With snap points, project where the fling would come to rest and snap to the nearest point
  from there, not from where the finger left.
- Past an end, resist: `d * (1 - 1 / (x * 0.55 / d + 1))` (`Elastic`); a way it can't go
  stretches a little (`Swipe.blocked`). Never a hard stop. Let-go springs back on `STRETCH` or
  `GLIDE`; a fling into an end bounces, capped (`Elastic.bounceMax`).
- A miss snaps back fast. A hold that confirms fills linearly while held and lets go fast.
- New gesture code goes into `Swipe`, `Elastic`, `Detach` or a new design component, never a
  panel. Test it on a real touchpad.

## 7. Performance on Qt

- The budget is 8.3 ms a frame on eDP-1 (120 Hz). Design against that.
- Springs run on the GUI thread, at `afterAnimating`, under the threaded render loop. Anything
  the GUI thread does while something moves delays that frame: JS in `onValueChanged`, model
  resets, `createObject`, `Loader`s, big bindings, core snapshots. Bind visuals straight to
  `spring.value`; keep per-frame handlers to a line; allocate nothing per frame.
- Fixed, non-interactive loops that must stay smooth while the GUI thread is busy (a spinner)
  use an Animator (`RotationAnimator`, `OpacityAnimator`, `ScaleAnimator`, `XAnimator`): they run
  on the render thread. Never for anything interruptible or touched by a finger.
- Another window animating from the GUI thread costs a key-driven panel ~3 refreshes
  (`src/shell/CONTEXT.md`, "Frame pacing"). Don't start bar motion while the launcher is open unless it's the launcher's own.
- `layer.enabled` makes an offscreen texture the item's size: memory plus a pass, re-rendered
  whenever anything inside changes. Turn it on only while moving (`Presence.cache`) or for
  group opacity while disabled. Never permanently on a big item.
- Blur is the compositor's (`BlurArea`, ext-background-effect). Never Qt's `MultiEffect` blur on
  anything that moves or is large; never a moving thing over a blurred full-screen layer.
  Presence turns blur off once a leave is half faded (`blurGate`); keep that for new surfaces.
- Shadows are `Shadow` (a shader with two layers). Animate uniforms only, never its `room`.
- Long lists: `ListView` with delegates, not a `Repeater` making every row (the emoji grid let go
  on close for a reason). Make heavy things on open, let them go on close (`PanelSlot`).
- Name the cause before a fix, then measure: `MARS_UI_TIMING=1` (presented times) or `=2`
  (sync/render/swap/present per frame). Count missed refreshes between animating frames. Final
  numbers come from eDP-1; a headless output's frame callbacks are timer-driven.
- Smooth while idle is not proof. Check with the launcher typing, a toast arriving and
  the gallery animating beside it.

## 8. Feedback and states

- React on press, not release: the pressed fill (`Tokens.selected`) shows at once; a control
  with `sinks` sinks to `PRESS_SCALE` on `PRESS`. Commit on release inside the control.
- Hover: a fill (`Tokens.hover` on a resting fill, `hoverBare` on a bare control), tinted on
  `stateMs`. Hover never moves layout and never scales, except a control's deliberate `lift` and the
  dock's icons, which are drawn moved and scaled in place.
- Hover doesn't choose. In a pick list the keyboard's choice and the pointer's hover are
  separate (browse mode).
- Keyboard selection and focus move instantly. No fade on a row the arrow keys just reached.
- Anything a mouse can press in Settings, Tab can reach.
- Focus is visible on anything the keyboard can reach: fg at `Tokens.selected` (rows, menu
  entries) or the field's accent edge. The chosen row is fg at `selected`, never the accent.
  Accent means on; orange means waiting on you; red means danger or off.
- Disabled: faded as one picture (`layer.enabled` only while disabled) at `disabledAlpha`
  (primary) or half. No hover, no press. If the reason isn't obvious, the tooltip says it.
- Tooltips: first one after 500 ms, neighbours after 60 ms while browsing (`Tip`).
- Waiting: show it in place (a spinner in the row, a pending fill), only if it lasts past about
  300 ms. Errors go inline under the thing that failed, in plain words.
- Done: if an action finishes and nothing visible changes, say it's done, in place (a tick in the
  row); a long job the user may have left gets a notification. If the result is already on
  screen, add nothing.
- Something that can't be undone takes two steps: a menu heading asking and the choice again,
  or Enter twice (the launcher's confirm rows). No dialog boxes.
- Arrow cursor on buttons, I-beam in fields. No pointing hand.

## 9. Type, spacing, colour

- Every label is `Txt` with a `role` (figure, display, specimen, headline, title, strong, sub/meta, caption,
  header, minor, empty, error/danger, accent, body) or `Glyph`. A panel names what a line is; it
  never sets a pixel size or weight. Sizes are the seven tokens; nothing between them.
- An icon the Nerd Font lacks (our own mark, a one-colour custom icon) joins Mars Icons
  (`fonts/marsicons.py`) and is shown with `Glyph`, never as an `Image`. `Image` is for pictures
  that come at runtime: app icons, album art, wallpapers, thumbnails.
- Numbers that change or line up use `num` (tabular figures).
- Colours only from `Theme` roles, and fg/bg with a token alpha (`Theme.alpha(Theme.fg,
  Tokens.selected)`). No hex and no raw alpha in a panel. A new colour need becomes a role or
  token first.
- Corners are knobs: `window`, `card`, `control`, `small` (and `pill`, a capsule). Every rounded
  box is a `RoundedBox`, the same curve as the card shaders; `Rectangle` only fills square.
  A control's corner comes from its height (`Tokens.controlCorner(h)`, `smallCorner(h)`), so a
  taller one is rounder by the same share. Text pills use `Tokens.pillCorner(h)`, which the
  Sharp corners setting squares; only things round by nature use `Tokens.pill`.
- Corners nest concentrically. A container declares `Concentric.radius` (Glass, menus, groups,
  inset cards, an app window); an item inside it takes `Concentric.minimum` (its knob) and gets,
  per corner, the container's radius minus its distance from that corner, never below the knob.
  An item with one radius (a picture, a shadow, a focus ring) reads `Concentric.largest`. Never
  write `card - pad` by hand. Spacing is `pad`, `cardPad`, `gap`, `textIndent`, `leadIcon`. A
  new kind of space becomes a token.
- Every floating surface is `Glass` (ground, hairline, shadow, blur). Nested cards and blocks
  (`Group`, `InsetCard`) use `Concentric.minimum: Tokens.block` with `corner: Concentric.largest` and a nearly opaque
  `ground`. Shadows only from `Tokens.shadow*`.
- Text on glass stays at full role strength; never fade text below `tertiaryAlpha` to look
  quiet.

## 10. Reduce motion

One switch, `Tokens.reducedMotion`, read only by design components, never in a panel
(`qml/design/CONTEXT.md`, "Reduce motion"). `tools/check` fails on a panel that reads it, and on a raw
animation or an endless loop in a file that never asks it (a second one in a file that does is yours
to see, as is a panel's repeating `Timer`).
- Arrivals and leaves become `FADE` only (no scale, no lift, no fly home). So do slides (`Pages`,
  `SlideStack`), room opening (`Reveal`, `Grow`) and what covers the screen (`CoverPose`).
- Every other `Spring` is at its place on the next frame. Mark one `essential` when it isn't
  movement (progress, a tint, an opacity on another feel) or when something hides or destroys
  itself as it ends. A forgotten mark shows as a cut, never as movement.
- What the finger does stays 1:1; let go, nothing passes its place.
- Loops that say something is happening go on (spinners, progress, the caret); those that decorate
  stop (`OnScreen.decorates`). The `Marquee` stops and elides.
- Never "no feedback": press fills, tints and fades stay, and where the movement was the message a
  still mark says it (`Shake`'s red edge).

## 11. Worst-case content

Every component must hold up with real data at its worst, tried through the same door the data
comes in (core, a dev core with made-up data, the gallery), never by editing the component.
- Long text: decide per field. Wrap names and titles the user identifies things by (two lines,
  `maximumLineCount`); elide secondary lines at the end (`elide: Text.ElideRight`); elide file
  names, paths and addresses in the middle (`ElideMiddle`). Elided text shows the full value in
  a tooltip or a detail page. Never cut numbers, times or anything compared.
- Unbreakable strings (emails, URLs, hashes): `Text.WrapAtWordBoundaryOrAnywhere`.
- Rows: text columns can shrink to nothing; leads, badges, switches and trailing buttons never
  shrink and never get pushed out.
- Zero items: every list has its empty line (`Txt { role: "empty" }`) or an empty glyph.
  One item: counts say "1 device", not "1 devices". Huge: a `maxHeight`, then it scrolls
  (`ScrollBox`); thousands of rows means a `ListView`.
- Non-Latin text: Geist lacks CJK, Arabic and Thai; check the fallback renders, that tall
  diacritics aren't clipped by a tight height, and that right-to-left text aligns naturally.
- Emoji: `Tokens.fontEmoji` and `emojiScale`. JS never slices strings by code unit for initials
  or truncation (a ZWJ sequence or flag breaks into pieces).
- Numbers: locale formatting, no `NaN`, `undefined` or long float tails on screen, levels clamped.
- Missing data: a topic core doesn't have shows nothing (not fake data); `Core.stale` shows the
  last state while core restarts. A missing picture falls back to an icon of the same size.
- Big text settings and long translations: buttons size from their content, never a fixed width.

## 12. Review checklist

Before calling a ui change done:
1. Look or motion added in a panel that belongs in `qml/design/`? Any second way of doing a
   thing the design system already does?
2. Every animation has a named purpose and fits its frequency. Keys inside a panel cause no
   motion.
3. Every feel is a `Feels.<name>` chosen by meaning; no new ms, no response/damping numbers,
   no `SpringAnimation`/`NumberAnimation` with an easing for motion.
4. Overshoot checked in pixels where it should show, absent where it shouldn't.
5. Only transform, opacity, colour or shader uniforms animate; no width/height/anchors outside
   the room-openers.
6. Re-trigger it mid-flight, twice fast, open while closing: it turns, never restarts or jumps.
7. Input works from the first frame; nothing waits for a motion to finish.
8. Entrances scale from the trigger and from 0.90 or more; leaves mirror them, faster, no bounce.
9. Gestures: 1:1 while held, grab offset kept, speed handed to the spring, distance or flick,
   rubber band at the ends. Tried on a real touchpad.
10. `layer.enabled` only while needed; no blur under moving things; no work per frame in JS.
11. Frames measured with `MARS_UI_TIMING` on eDP-1 at 120 Hz, under load if it runs while
    typing.
12. Press, hover, focus, disabled and pending states all present and from tokens.
13. Text through `Txt` roles, colours through `Theme`, sizes and spaces through `Tokens`.
14. Worst case tried: long, unbreakable, empty, one, thousands, non-Latin, emoji, missing.
15. Reduce motion handled in the design component, not the panel.
