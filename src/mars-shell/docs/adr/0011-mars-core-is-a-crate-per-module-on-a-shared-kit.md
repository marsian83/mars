# mars-core is a crate per module on a shared kit

The daemon was one crate of 233,000 lines, so any edit compiled all of it again: once for a
build, once more for its unit tests and twice more for the lints, minutes each time with
several sessions building.

It is now several crates. `mars-core-kit` holds what every module is built on (the hub,
mailboxes, the module contract, options, the shared system code). Each module is a library
crate that depends on the kit and on the modules it uses. The `mars-core` binary keeps main,
the listeners, the supervisor and the registry. An edit compiles its own crate, the crates
above it and a link. Modules move out one at a time; one that hasn't yet still lives in the
binary's crate.

What follows from it, and would look odd without the reason:

- A module never names a module that uses it: cargo refuses a cycle. A piece two modules share
  moves down into the kit or a crate of its own, and a call upward becomes a hub topic or
  command.
- The kit can't name a module's types, so state modules share (notify's quieters, the file
  modules' boards) is made by the registry and handed to each module that uses it when it is
  constructed, not carried in `Ctx`.
- A crate's `cfg(test)` is on only in its own tests. What other crates' tests need is ordinary
  public API, or lives in `mars-core-testkit`, and a helper process is started with the program
  that answers it named by the caller.

Rejected: a few big crates by area (files, desktop, network), which stay tens of thousands of
lines each and leave the modules inside free to grow cycles again; and a `test-support` feature
on the kit, which builds everything above it twice, once for builds and once for tests.
