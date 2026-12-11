# viewer

The picture and PDF viewer's window process (INTERFACE 3.1q.1). Facts the code can't show.

- `mars-ui --app viewer` is started and watched like the explorer's `files` process: the
  generic part (held requests, ready, leaving, lock-file adoption) is
  `settings::window_process::WindowProcess`, which the explorer uses too. Change that piece for
  both, not a copy.
- The viewer is warm-started when the explorer's process becomes ready, because opening a
  picture from Files is the common way in and a cold start is slow under load. The module
  follows the `explorer` topic and acts on the false-to-true change of `ready` only; acting on
  every state would start it again each time it quits. A core restart is such a change too, so
  the warm start is `start_hidden`: its scope is noted `Intent::NoWindow`, or the launch module
  would draw a launch card for a window that isn't coming.
- The window process quits on its own when it has no window and Files isn't running. A warm
  start therefore costs nothing once Files closes.
- Paths are cleaned with `drives::uri_path::absolute_path`, as the explorer's are, so a path
  means the same in both.
- The window process may quit as idle only after the answer to `viewer.ready`. Requests held
  during a cold start are sent as events before that answer (a client's events and replies share
  one outbox), so the answer means the first window is already asked for. Checking earlier
  quit a process started for one file before the file arrived.
