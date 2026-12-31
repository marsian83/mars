# Slop catalog

A finding belongs to exactly one type. "Not slop" matters as much as the signs: a false alarm costs
more than a missed line.

## test-cannot-fail: Test that cannot fail
Green whatever the code does: always true, never reached, silently skipped or never run.
- Signs: `is_ok() || is_err()`, `or True`; an assert after the raising call; `! cmd` in the middle of a
  shell test; `grep -q x f && fail || ok`; asserts in a loop over an empty list; an early return when a
  tool is missing; a file no runner picks up.
- Not slop: a named "does not crash" test; a skip that is reported as a skip.
- Proof: name the line it claims to cover and show that breaking it leaves the test green.

## test-check-too-weak: Test that checks too little
It could fail, but a wrong value passes.
- Signs: only `is_ok()`, "not empty", "not null" or "some error"; the name promises more than is checked.
- Not slop: existence is the whole promise; a stronger check follows or lives in a helper.
- Proof: give one wrong result it would accept, that no other test catches.

## test-repeats-the-code: Test that repeats the implementation
The expected value comes from the same formula, constant or source text as the code.
- Signs: the rule computed again in the test; grep in a source file as a behaviour test; a constant
  compared with its own literal; exact wording that is no contract.
- Not slop: values worked out by hand; a stored or wire format; a security setting; two files that must
  agree; an openly named repo-wide rule check.
- Proof: show the shared rule, and a harmless edit it rejects or a real break it misses.

## test-of-mock-or-library: Test of a mock, or of a library
No project code shapes the asserted value.
- Signs: the function under test is patched; the result is compared with the mock's own return value;
  derive round trips.
- Not slop: the mock stands for the network, clock, hardware, D-Bus or root while real code runs.
- Proof: trace the asserted value back to where it is made.

## duplicate-tests: Duplicate or near-identical tests
Same path, same kind of input, same check.
- Signs: bodies that differ in one literal; behaviour of shared code tested again by each user of it.
- Not slop: different branches or edges; one tests the unit and one the wiring; a named bug's test.
- Proof: list branch, input and assertion of each, and name the one that stays.

## wrapper-does-nothing: Wrapper that does nothing
Used, but only passes its arguments on.
- Signs: a body of one call; a script that runs one command with `"$@"`; an `Item` around one child.
- Not slop: it fixes a type, unit, default or policy; it is a boundary (FFI, D-Bus, QML, root, plugin,
  test seam); its name explains a step; it shortens many calls.
- Proof: list all callers and show that each could call the target directly, in fewer lines.

## comment-repeats-code: Comment that repeats the code
True, but the next line already says it.
- Signs: `// increment the counter`, "Step 1" over clear lines, the same reason given twice.
- Not slop: a reason, unit, limit, order, quirk or SAFETY note; public API docs; text a tool reads.
- Proof: nothing is lost without it.

## comment-tells-history: Comment about the change, the plan or the chat
How the code came to be, not what is true now.
- Signs: "used to", "no longer", "moved from"; phase or finding numbers; a defence against a design
  nobody sees.
- Not slop: the past still limits the code (saved data, an upstream bug, an approach known to fail).
- Proof: if a present rule hides in it, keep that as a present fact.

## unneeded-legacy-support: Support for old versions nobody has
Still accepts an old name, format or path that nothing can use.
- Signs: aliases for a format that never shipped; old and new path both tried; branches for versions
  below the lowest supported one.
- Not slop: the old form shipped and may be on a disk, on a phone or in a running daemon.
- Proof: git history and release tags. If it shipped, the user decides.

## handling-impossible-case: Handling for a case that cannot happen
A state the types, an earlier check or the platform already rule out.
- Signs: a `Result` that is always `Ok`; a null check on a pointer just used; `?.` on a checked value; an
  empty check before a loop.
- Not slop: input from a file, socket, device, person or other version; a root helper's second check; QML
  references during creation and teardown.
- Proof: follow every caller and show that no input or order of events gets there.

## hidden-error: Hidden or swallowed error
A real failure turned into an empty or normal-looking answer.
- Signs: `let _ =`, `.ok()`, `unwrap_or_default()`; `2>/dev/null`, `|| true`; `except: pass`; `pcall` with its
  error dropped; a failed query read as "nothing there".
- Not slop: failure is the expected answer; the cause is logged and the loop goes on; a missing optional
  file means the default.
- Proof: name a real failure and what the user or caller then sees.

## same-logic-several-times: Same logic written several times
One of the project's rules or helpers in more than one place.
- Signs: a new helper beside an older one; the same regex, path or conversion twice; look or motion set by
  hand where a shared component has it; copied test set-up.
- Not slop: different errors, timing, rounding or rights; parts that must stay apart (root helpers,
  plugins, processes, languages); plain tables; a shared version as long as the copies.
- Proof: compare line by line, and name where the one version lives.

## dead-code: Dead code
Nothing reaches or reads it, or only its own tests do.
- Signs: `allow(dead_code)`; a setting written and never read; a CSS rule for a class nobody has; a flag
  that is always false; an unused dependency.
- Not slop: reached by name from elsewhere (callers.md); a parameter a trait or signal needs.
- Proof: search the plain name in every language and the sibling repos.

## speculative-options-and-abstraction: Options and layers for a future that never came
Made to vary, always used one way.
- Signs: a trait with one implementation; a property every user leaves at its default; a registry with one
  entry; a flag nobody sets.
- Not slop: a test fake uses it; it breaks a crate cycle; it is a public extension point.
- Proof: list every implementation, caller and passed value.

## hand-written-library-code: Hand-written code for what a library already does
Own version of something the language, toolkit or an existing dependency does.
- Signs: flag loops where argparse is; own JSON or date parsing beside the crate; a timer where a
  `Behavior` would do.
- Not slop: the library lacks something needed; it would be a new dependency for a few lines; a root
  helper avoids it on purpose.
- Proof: name the exact replacement in the version in use, and compare the edge cases.

## needless-state-copies-work: Needless state, copies or work
Right result, but stored, cloned or worked out for nothing.
- Signs: `clone()` of a value not used again; `collect()` then `iter()`; a property set in `onXChanged`
  where a binding would do; the same file read twice in one run.
- Not slop: an `Arc` handle; a move into a task; a draft or drag value; a measured cache.
- Proof: show the simpler form holds, and how often the code runs.

## finished-work-leftovers: Leftovers of finished work
From a migration, trial or bug hunt that is over.
- Signs: one-time steps that still run; debug output; `_old` files; commented-out code; docs or test names
  for things that are gone.
- Not slop: a machine that updates after a long gap still needs the step.
- Proof: the commit that finished the work, and that every supported install is past it.

## symptom-patch: Fix that hides the symptom
The fault is real and its cause stays.
- Signs: `sleep` before something is ready; a few-ms timer so a size settles; a quiet return on a bad
  index; a branch for one app; a retry without a limit.
- Not slop: debounce, backoff or animation; a named bug in another project.
- Proof: name the cause or the signal to wait for. Without one, report it as a question.

## second-layer-for-same-job: Second layer for a job already done
Two mechanisms for the same event or value.
- Signs: a retry around a client that retries; a poll beside a change signal; a copy kept to skip updates
  the hub already skips.
- Not slop: the first layer misses this case; a privilege boundary.
- Proof: show the first layer's code for the version in use, covering the same failure.

## fake-or-stub-result: Fake or unfinished work that reports success
It says done and did nothing.
- Signs: "for now", "placeholder"; demo rows when the source is empty; a setting with no effect.
- Not slop: it fails loudly; a named test fake or demo mode.
- Proof: follow a real user action to it.

## guessed-facts: Code built on a guessed fact
A wrong or unchecked claim about an API, path, version or number.
- Signs: "likely", "should be"; a flag, signal or option the tool does not have.
- Not slop: a cited source or a measurement; a value tuned by eye.
- Proof: the correct fact from the source or manual of the version in use.

## type-and-lint-checks-switched-off: Type and lint checks switched off
Mistakes the compiler or linter would catch are let through.
- Signs: a wide `allow`; `property var` for a value that is always an int; `as any`; a decision made by
  searching the project's own error text.
- Not slop: one item with a reason; truly open JSON; an outside program that gives only text.
- Proof: name the type that fits every value in use.
