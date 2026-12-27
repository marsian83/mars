# lock: our own lock screen

`LockScreen` holds the ext-session-lock (`SessionLock`, `src/shell/CONTEXT.md`). The core
checks the password (`core/daemon/src/modules/lock/CONTEXT.md`) and reads the finger
(`core/daemon/src/modules/fingerprint/CONTEXT.md`). The look is `LockFace`
(`qml/design/PARTS.md`).

There is a lock surface on every output, but Hyprland gives keyboard focus to only one of them (the
focused output's, and it moves with the pointer). So the typed password is `LockScreen.secret`, and
every face shows it: the dots appear on every screen, and moving the pointer mid-password
doesn't split it.

## What it says

`LockTold` gathers it from the topics, followed only while the lock or a veil is up; `idle`'s
`lock_screen` is followed always, so the message is there on the first frame. Each thing has its
own place, so none pushes another out: your message at the top edge; under the clock what keeps
the computer awake (the first reason and "+2 more"; Stay Awake comes first) and then the
notifications, where a long reason is cut and they never are; the field's place, with
failures under it; music at the bottom; camera and microphone top right. The notifications are
nothing, how many, or the icons of up to five apps and how many, as `lock_screen.notifications` says;
never who or what, and nothing at all in a quiet time (`notify`'s `quiet`).

## Other people

With two or more people who can sign in (`users/lock`), your name stands under the clock, the line
moves down under it, and the others are at the foot (`LockPeople`): above the music's pill while
music shows, and gone while its card is open. With one, nothing of this is made. A pick is
`users.show`: that person's own desktop comes to the front with its own lock screen, and this one
goes `behind` (the core's session module). From the pick on the typed password is cleared, the
field takes nothing while the answer is awaited, and the fingerprint reader is let go, since the
reader is the front person's. Everything but the wallpaper and the camera and microphone line gives
way to the picked person's face (`LockOpening`): when their desktop has to start, the screen is
handed over before it draws, and the last picture stands still for up to 2 s. So nothing on it
turns, and "Opening desktop…" comes `lockOpeningNoteMs` after the pick, which a switch to a desktop
that already runs (about 0.16 s) is over before. Typing here again, or 30 s with this desktop still in front (the
other's never came), takes the reader back. Tab reaches them from the field, Escape goes back to it.

## Fingerprint

`fingerprint.unlock` and `fingerprint.events` are followed only while the lock is held. The
`FingerprintMark` sits in the field's place, made with the face, inside a `Lift` (its shadow)
that draws only while the mark is visible: shown while the state is
`waiting`, nothing is typed and no check runs; the first dot takes its place and clearing brings
it back. `reading` gives it the reading look. Every other state shows no mark: the password is the
only way in, and nothing says why. `fingerprint.matched` tints the mark and leaves at once (it
stays shown under the leave); `fingerprint.missed` takes the wrong-password path, the same shake
(the mark shakes with the field's place) and the same counted line.

## Camera, microphone and screen in use

While an app reads a camera, a microphone or the screen, `LockPrivacy` says so in the top right
corner with a "Turn Camera Off" button, and a "Mute Microphone" one while a microphone an app
reads isn't muted (`audio.microphones` with `mute: true`), and never which app: names stay
behind the password. It is on the veils too, so it doesn't appear only once the lock is in place.
There is no way to turn the camera back on or unmute from here; the keys or the panel do. A
refusal of either replaces the line until the next try (`privacyRefused` names which).

## Veils: the motion around the lock

A lock surface hides the desktop from its first frame (Hyprland draws black under it), so the
way in and out can't be drawn on it. Both go on veils: one `lockveil` overlay layer per output,
input-transparent, with the same `LockFace` and no field. The faces live all the time (the
wallpaper decoded, as the lock surfaces' are) and only their windows come and go: a fresh face
draws its first frames without the wallpaper. Where the bar's time is gets read each time a
veil shows (the bar registers its icons after the faces are made). Hyprland must not animate the layer
(`no_anim` in hypr's windows.lua): unlocking shows the veil on its first frame.

- In: a veil starts at `cover` 0 (the bar's time where it is) and goes to 1, on a spring
  (`open lock`, started once every veil has drawn a frame, or it would jump) or under four
  fingers. Only once it has settled at 1, identical to a lock surface
  at rest, does `SessionLock.lock()` run; Hyprland keeps drawing the veil until our lock surfaces
  have drawn, then the lock. At `Locked` the veils go. A refused lock takes the veil back off.
- With Reduce motion on a veil's face is drawn as the lock's at rest and `cover` is its opacity
  (`CoverPose`), so the bar keeps its own time under it. Only a veil binds it: a lock surface never has
  an opacity, whatever `cover` is.
- Out: an accepted password or finger maps veils at 1 behind the lock and waits for each to swap
  a frame, then unlocks (an accept that lands while the stage is still `Locking` unlocks once
  `Locked` arrives): the next frame Hyprland draws is the veil, and it springs to 0, the
  clock landing on the bar's time, which stays hidden while any veil is up (`Shell.shown` has
  `lockveil`).
- An output plugged or unplugged while the veils are up makes every veil anew (the model is the
  output list), so "every veil drew" means every face now present is among the drawn ones, never a
  count, and the step under way runs again once the set has settled (`Qt.callLater`): a veil made
  while the lock is held starts at 1, a cover waits for the new veils' frames and springs again, a
  way out springs the new ones off. With no veils left the unlock goes ahead and the way out ends
  at once.
- The veil's springs only start after the unlock: a window under the lock gets no frames, and a
  spring on a window that doesn't present jumps to its end.
  The stage leaves `Locked` at that same moment (held ends, `lock` leaves `Shell.shown`), and the
  wallpaper, stepped back since `Locked`, settles forward then (qml/wallpaper/CONTEXT.md).
- The gap between "looks locked" and "is locked" is the settle of the spring (~0.3 s after the
  backdrop is opaque). Sleep and idle locks do not wait for it (`open lock now`, below).

## SUPER + four fingers down

`hypr.rise` with `super` (the mars-swipe plugin asks Hyprland when a swipe begins) and four
fingers going down. The first move seen stands for the begin (the stream keeps only the latest).
`cover` follows 1:1 over `lockTravelMm` (36 mm), stretching past 1 (`Elastic`'s formula); a
veil already moving is caught where it is. Let go: a flick down past `lockFlickMmS` locks, a
flick up cancels, otherwise past half locks; the finger's speed goes on into `COVER`. The
overview ignores SUPER swipes down.
While the session is locked the overview takes no swipes (the core reads the touchpad and
doesn't know about the lock). Hyprland's own gestures still run under the lock, unseen.

## Locking at once

`open lock now` (`mars-screen-lock now`: hypridle's idle and sleep locks) skips the veils:
nobody is watching, and sleep waits for `locked`. When the compositor turns locked while we
don't hold the lock (a ui started after a crash or a deploy while locked), we lock at once and take it over (`allow_session_lock_restore`).
Only the change to locked counts: right after our unlock the topic still says locked.
