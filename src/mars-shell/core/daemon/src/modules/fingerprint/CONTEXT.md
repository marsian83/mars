# fingerprint: the reader, Settings > Fingerprint, the lock screen's touch

The contract (topics, commands, refusals, events) is INTERFACE.md 3.1o4. Facts the code can't show:

## One owner

- `owner.rs` is the only place that decides who holds the reader: an enrol (`enrolment.rs`), a
  remove (`removal.rs`) or the lock screen's verify (`unlock.rs`, run by `unlocking.rs`). Two
  modules retrying Claim against each other is what this replaced (the verify used to live in
  `lock`). Every fprintd call runs in a task that reports back as a `Heard`; tasks carry a
  generation (`run` for the verify) so news from a task the owner gave up on is dropped.
- The lock or the unlock prompt in `ui.shown` ends an enrol (dropping `Enrol` drops the task's
  stop sender: EnrollStop, Release) and refuses new ones (`busy`); unfollowing `fingerprint` ends
  an enrol the same way. The lock ends a remove too (dropping `Removing`): its password ask has no
  time limit, so a claim kept through it would cost the lock its fingerprint. The remove's task
  drops its bus connection mid-call (fprintd frees the claim). The delete may have happened by
  then, so after a cancel or any failure the task lists the prints again and answers from that.
- A polkit prompt's pam_fprintd holding the reader makes our Claim fail with AlreadyInUse: the
  verify asks again every 2 s flat (not the 1-30 s backoff of other failures); an enrol or remove
  answers `busy`.

## fprintd (1.94)

- `Claim("")`/`ListEnrolledFingers("")`: the empty name is the caller. Claim and listing need
  polkit `verify` (yes at the seat). `EnrollStart`, `DeleteEnrolledFinger`,
  `DeleteEnrolledFingers2` need `enroll`, which asks the user's password inside the call: those
  three go with ALLOW_INTERACTIVE_AUTHORIZATION and no time limit (fprintd main asks only with the
  flag), every other call has `CALL_LIMIT`. A dismissed ask is PermissionDenied.
- `fingerprint.enrol` publishes `enrol` in `starting` at once and is answered only after Claim,
  listing (the first free slot is chosen there, not from the page) and the properties, so the
  reply means `authorizing` is shown. Those calls (each up to `CALL_LIMIT`) share one deadline 5 s
  inside the command's timeout: past it the start's connection is dropped (the claim with it),
  the caller gets `failed` and the page a failure. The lid is read in the enrol's task, off the
  owner loop. Stopped or replaced in `starting`, the start is dropped at once with its connection
  (fprintd frees a claim that lands after) and answers `canceled`. Settings shows a failed start
  in the adding view and only a refusal in its banner, so a refused retry ends a failed `enrol`.
- `num-enroll-stages` that can't be read or is 0 or less is `touches` null: the ring can't fill.
- `num-enroll-stages` already counts the duplicate check's first touch. EnrollStart on an
  enrolled slot deletes it first, which is why the slot is always a free one.
- After a done EnrollStatus fprintd still wants EnrollStop before Release.
- `finger-present` arrives by PropertiesChanged; it becomes `reading` (enrol while scanning,
  unlock while waiting).
- `GetDefaultDevice`: NoSuchDevice is `no-driver`; ServiceUnknown (the name can't be activated)
  is `not-installed`. A core restart drops our bus connection and fprintd releases the claim.
- VerifyStart("any") with several prints on a reader without identify checks only the first.
- The verify: `verify-no-match` is a miss (event `missed`, 10 rest it: `rested`); any other done
  status starts the scan again without counting (some drivers end a scan after 30-40 s). Misses
  are counted by `Unlocking`, not the task, for the whole lock (a hidden and shown prompt, the
  lid, a retry each start a new task); a miss arriving after its task was dropped counts, and
  may rest the reader, only if its run began in this lock (`lock_ended` starts a new first run).
  A match holds while the prompt shows: nothing (USB, fprintd's name, the switch) verifies again
  until the prompt is hidden and shown again, in case the UI never acted on `matched`.
- A VerifyStatus carries no claimant: one fprintd queued for the previous holder's verify can
  reach us after our Claim. The verify subscribes only after Claim succeeded and counts a status
  only if fprintd sent it after its VerifyStart reply (message serials from one sender rise).
- fprintd leaving the bus mid-verify (a crash, a package update, the resume hook's
  `try-restart fprintd`) ends the run like a silent stream: the watch tries again with its
  backoff (no VerifyStop/Release to a name that is gone).
- A final reading (matched, rested, no reader, no prints) ends the task, so the owner can start
  again: on any USB device change (a reader re-enumerating after resume may come back with the
  same listing) and, after `none` from fprintd, when a new owner takes fprintd's name (the task
  follows the name from before it asks, and any owner other than the one it saw then counts: its
  own activation of a fprintd without a device costs one more ask, then it waits). `rested` stays for the rest of that lock.
- Aborting the verify task (prompt hidden, lid shut, the 10th miss, the switch changed) sends no
  VerifyStop or Release: dropping the task drops its own bus connection, and fprintd drops a
  claim whose holder leaves the bus. The fake fprintd does the same and
  `hiding_the_prompt_mid_verify_gives_the_reader_back` checks it.

## Zero idle cost

At start: one sysfs scan and one netlink socket (USB add/remove uevents rescan; other
subsystems' messages are skipped on their bytes, util/CONTEXT.md "Kernel uevents"). libfprint's
hwdb is parsed once and again only when its mtime changes. fprintd is activated only while the
page follows `fingerprint` with a reader listed, while the unlock prompt shows with a reader
listed, the switch on and the lid open, by PAM, as a touch is offered
to an administrator prompt (`offer_touch`), or once when a reader only fprintd can confirm
is detected (Reader listing). No reader: never. The lid's
evdev node (the input device whose `capabilities/sw` has SW_LID) is open only while the prompt
wants the reader, opened before the lid state is read so a change between the two isn't lost.
Waiting for fprintd's name after `none` keeps one bus connection, only while the prompt shows;
if the evdev node can't be opened (no access), the /proc lid state read when the prompt
shows is all there is. `/etc/pam.d` is watched only while the page follows.

## Reader listing

`/usr/lib/udev/hwdb.d/60-autosuspend-fingerprint-reader.hwdb` is libfprint's list: ids under a
"# Supported by" heading, then "# Known unsupported devices". A reader the list calls
unsupported may still be served by a locally built libfprint: fprintd's GetDefaultDevice is
asked once per detection (until the scan names another device or none), and if it serves one
the reader is listed `supported`. A device the list doesn't name never reaches fprintd: guessing
by vendor woke it for docks and hubs. `ready` on the page is fprintd's word and wins. SPI readers
are never listed. `maker` is the device's sysfs `manufacturer`, else null. Paths go under
`MARS_SYSROOT` for tests.

## Names and switches

- Names live in settings.toml `[fingerprint.names]` keyed by slot (ADR 0010); the slot never
  means a finger. Every names write writes the whole table for the slots fprintd lists, and a
  page read that lists no print for a stored name writes it away (a print deleted elsewhere and
  added again starts unnamed; not after a failed listing, nor while a write is due). One writer
  (`names.rs`): a rename or a finished removal changes the page first, and the table written is
  the page's at that moment, one write at a time; so a rename made while a removal waits on its
  password is never written over. A removal ending while the page isn't followed drops its slots
  from the stored table instead.
  `[fingerprint] unlock` absent is on. `changing` lists each switch of a `fingerprint.set` in
  flight: one call can carry both, and the unlock change then waits on the admin password.
- An unnamed print shows "Fingerprint N", N the smallest number no other print shows (saved
  names first, then unnamed prints one by one in slot order), so adding, removing or renaming in
  any order lands on the same names; an unnamed print's number can move when a print is added
  before it in slot order.
- The administrator prompts switch's truth is /etc/pam.d/polkit-1: on when its first line starts
  with the marker `/usr/lib/mars/root/fingerprint` writes, read as the helper reads it (no link followed,
  a regular file, at most 64 KiB, UTF-8). Changes go over `/run/mars/fingerprint.sock`
  (`util/root_socket.rs`, as firewall): `admin-prompts on|off`, `offer-touch`. Answers:
  `ok`, `denied`, `refused: …`, `failed: …`; each `refused:` is matched whole (hand-changed
  polkit-1, fprintd missing), any other is shown as said. `admin_prompts_unavailable` comes from
  the files, not an answer: the socket missing, or a polkit-1 present without the marker.
- `offer_touch()` (`touch_offer.rs`) is the polkit module's way in (its fingerprint step); nothing
  else of this module is reachable from outside. It reads the switch first and is `SwitchedOff`
  without a socket call while it is off or unavailable; otherwise it asks `offer-touch`, which
  the root side grants only to the caller's own uid while its logind Display session is
  graphical, local, on a seat, active and not LockedHint, with no lid shut, and only when the
  caller runs under the user's `user@UID.service` (mars-core does) or that session's scope. The
  flag it writes names mars-core's pid and pidfd id, and the gate takes it only in a polkit helper
  started for a connection from that same process: the socket must be asked from mars-core
  itself, never a helper process. While that answer is on its way `offer_touch` also wakes
  fprintd (a call with no reply waited for): it exits after 30 s unused and takes 0.5 s or more
  to start, which the prompt would otherwise spend after PAM reached pam_fprintd. A refused offer
  woke it for nothing, and it exits again by itself. The answer is waited for 4 s at most: the gate takes the flag
  only while it is 10 s fresh, so the conversation the polkit module opens next must start well
  inside that.

## Tests (tests/fingerprint.rs, common/fprintd.rs)

The fake fprintd sits on a private system bus, never PAM. It logs each call and answers
`VerifyStart`/`EnrollStart` with scripted statuses 50 ms apart (`enroll-completed` lists the
slot). Claim can be refused AlreadyInUse, the password calls PermissionDenied. The claim is per
sender: others get AlreadyInUse or ClaimDevice, and a holder that leaves the bus, even before its
Claim returns, loses it (logged `Dropped`). `held_claims`, `held_asks`, `held_answers` hold Claim,
or DeleteEnrolledFinger before or after it deletes, on a `Notify`; `stray_match` sends
`verify-match` before Claim's and VerifyStart's replies; `leave` and `serve` stop and restart it.
The machine is a `MARS_SYSROOT`: the hwdb with one supported and one unsupported id, the reader's
sysfs when plugged, an open lid, settings.toml; `with_lid_switch` adds a SW_LID device whose node
is a FIFO the test writes evdev records into. Only the test's ui client changes `ui.shown`. The
root helper is a listener on `run/mars/fingerprint.sock` answering scripted lines; `ok` writes or
removes `etc/pam.d/polkit-1` as the helper would.

polkit.rs's fingerprint steps give the Nth conversation a script (`script-N`): lines are sent as
they are, `until NAME` waits for the test to create that file, `SUCCESS` ends it, else the usual
password ask follows. The switch is on with a marked `etc/pam.d/polkit-1` and a
`run/mars/fingerprint.sock` listener under `MARS_SYSROOT` that logs each `offer-touch` and answers
once, optionally only after the test creates a mark (an offer in flight). The fake helper ignores offers, so the tests check which offers core asked.
