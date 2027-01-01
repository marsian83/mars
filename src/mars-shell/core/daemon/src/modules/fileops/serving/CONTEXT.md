# fileops serving

The owner task: the job list, every `fileops.*` verb, job states, rows and the summary. The work
itself (threads, helpers, walking, undo, journal) is in `../CONTEXT.md`.

## Files

- `mod.rs`: `Serving`, the select loop, `Finished` (what spawned tasks hand back), notes from job
  threads, the clash-list topic, tick, forget, `start_ready` (lanes) and `publish`.
- `verbs.rs`: the one table from verb to handler (`answer`), the steering verbs (pause, resume,
  cancel, start_now, answer, dismiss/discard), `windows_gone`, clipboard offers.
- `admitting.rs`: `admit` → `check` (admission.rs) → `admitted` (new job, or a reused id on a
  rerun; queued archive edits coalesce).
- `making.rs`: `new_folder`/`new_file` (a new folder inside an archive is an archive edit).
- `rerunning.rs`: interrupted rows from the journal, `continue`, `retry`, an undo row requeued.
- `undo_jobs.rs`: `undo` jobs, keeping and taking undo tokens.
- `prompts.rs`: archive password prompts.
- `../job_row.rs` is `Job` with what it shows; `../job_life.rs` its transitions (start, enter,
  ask, end, pause, resume, cancel, answer) and `Control`.

## Job states

`Job.phase` is a `Phase`: what core acts on (queued, scanning, running, asking, flushing, done,
failed, canceled, interrupted). Pause is `Job.paused` beside it, set only while a `Control`
exists. A row shows `Job::shown_phase`, a `ShownPhase`: the stored one, or `paused` (scanning,
running or flushing while paused), or `stalled` (running with no bytes for 15 s). Only rows and
the summary read `ShownPhase`; cancel asks it whether a helper child is stalled.

## Reruns

`retry` and `continue` rerun `Job::rerun`: sources not settled clean (`Work::settled` →
`Note::Settled`, troubled on any code but `kept_both`, `metadata`, `replaced_for_good`), clashes
answered as before (`answered.rs`), missing sources ignored. A troubled root a copy, duplicate or wrapping extract landed
goes as `partly_landed`: the rerun merges into it (`landed_folder`, `same_item` else `changed`),
never a fresh name; Undo then finds that folder `changed`. A wrapping folder that landed before
a halt is still settled troubled (`landed_then_halted`). A rewritten archive is settled: no
retry. Retry needs a failure and a source left; an undo row is requeued in place;
`Serving.readmitting` refuses a second press or a dismiss until admission answers; the rerun
takes the first run's undo tokens.

- Recorded folders on a stallable mount are not touched by the core: `CutOff.parts_on_mounts`
  goes to a helper (`fileops.remove_parts`, 10 s without an answer kills it), and what it
  couldn't remove arrives later as problems on the `interrupted` row. Such a journal is deleted
  only once the helper has answered; a helper that couldn't start or was killed keeps it, as
  does a crash before the answer (the next start sweeps again). Until that sweep
  (`Finished::Swept`) ends, `Job::unswept` holds the row: no actions; continue/discard refuse.
  A sweep task that panics still ends `Swept`, a `failed` problem per folder (`swept_safely`).

## Zero idle cost

The owner task holds only the job list. No thread, timer or file handle exists while no job
runs: the 250 ms tick is armed only while a job scans, runs or flushes (not asking or paused);
finished rows go after 10 minutes (kept until `dismiss` with problems/`left_in_both`).

## Admission

The checks before a job exists (`not_found`, `into_itself`, `read_only`; admission.rs) and
`new_folder`/`new_file` are the only fileops work left in the core on any mount. They run on a
blocking thread (`answered_unless_stalled`); past 2 s one with no path on a stallable top is
still waited for, else it is `unavailable` (a late folder still appears; a panic: `failed`) and
holds those tops (`StuckTops`, counted) until its thread returns (`Finished::Unstuck`): anything
there is then `unavailable` with no thread (`waits_on`; a dead mount parks one).

## Rows, actions, notes

A row's `actions` (`Job::actions`) are the verbs `verbs.rs` and `rerunning.rs` take in its shown
phase; `Job::can_retry`/`can_continue` are the tests `retryable`, `continuable` and the row
share: change one with the other. `row_states_tests.rs` pins the row, summary, note and tests of
every stored phase in every shape. `end_note.rs` words a row's `outcome` (plus
`Job::why_it_waits`) and the one notification a `failed` or problem-holding `done` end posts
(`Job::kept_until_dismissed`, also keeping the row past 10 min), from `job_ended` and
`start_ready` (a job that couldn't start). Key `mars-fileops-JOB`; dismiss/discard and a
readmitted retry/continue withdraw it. Show comes back as `fileops.note_answered` and opens the
`fileops` panel. The summary's `troubled` is `Job::waits_for_the_user` (bar icon stays).

An ask (clashes or a password) is shown only in the window its job is tagged with.
`fileops.windows_gone {prefix}` (from the explorer module when its process leaves or ends) marks
every unended job of those windows `Asks::Nobody`: asking now is canceled, and a later
`Note::Asking`/`Password` cancels instead of asking. Cancel, not `skip`: it is what Escape
answers and frees the asking job's lane.

## Arriving rows

- `ArrivalBoard` (`util/arrivals.rs`) is made in `modules::every_module` and handed to `files`
  and `fileops`, the one state the two tasks share. fileops replaces its contents on every
  publish (fraction rounded to 1%). On a change `files` looks only at open folders whose own
  arrivals changed: when only fractions moved it replaces just those rows in place
  (`Hub::edit_list`); anything else edits the rows the arrivals touched. Empty when idle.
- `fileops.summary` is computed on every publish from the job rows. Each job's sidebar `place`
  is looked up once, at admission.
- The worker announces the current top item of a copy or cross-device move only when its name is
  free in `into` (the temp is shown as that name) or both are folders (merging). A name taken by
  a file, duplicates and links never arrive (a row id is never shown twice).
