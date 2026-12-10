# firewall

Settings > Firewall (INTERFACE 3.25d). Facts the code can't show:

- ufw's state is root's: `ufw status` needs root, and a rules file a user can read today may be
  root-only on another install. So every read and change goes to `/usr/lib/mars/root/firewall` over
  `/run/mars/firewall.sock` (`mars-firewall.socket`, one process per connection, `util/root_socket.rs`).
  The socket is open to every user: `status` answers anyone ("ok " and the state as JSON; a
  field core doesn't know is skipped, one it needs and doesn't get makes it unavailable), and
  the helper asks polkit about each change's caller itself (pkcheck on the peer's pid, start
  time and uid, held to the process by a pidfd), so polkit's ask is drawn by core's own agent.
  One request per step: `on`, `off`, `block`, `unblock`.
- Who may: `com.marslinux.firewall.protect` (on, block) is yes for the seat;
  `com.marslinux.firewall.open` (off, unblock) is yes for wheel at the seat (the rule in
  `root/etc/polkit-1/rules.d/50-mars-firewall.rules`, the same as mars-vpn's Local Network) and an
  admin's password for anyone else. A refusal or a dismissed ask comes back as "denied".
- A step already in effect answers "ok" without asking. `firewall.set` with both keys sends
  `blocked` first, so turning on and blocking never lets anything in between.
- Block all is one `deny in on + from any` rule at the top of ufw's rules, not a removal: every
  allowance stays and comes back with unblock. `+` (every interface) makes it a rule ufw tells
  apart from a plain `deny from any`, so unblocking never deletes the person's own. The helper
  finds it by that shape and leaves it out of `allowed`. `blocked` needs it first in each rules
  file ufw uses; first in only one (set while IPv6 was off) reads false, yet `unblock` deletes it
  and apply puts it first in the other, so the switch never claims a state ufw doesn't hold. A row's `place` ("On the hotspot") is the helper's: it knows
  which interface is the hotspot's.
- `changing` lists the keys of the running `firewall.set` in the order it changes them (kept
  beside its task, from its steps), so the page spins only those switches and holds the other.
- Nothing runs at start, and nothing while no one follows the topic. Following it reads once and
  watches (inotify, the list is `WATCH` in root_half.rs) `/etc/ufw`, where ufw writes `ufw.conf`
  and its rules files on every change however it was made (a terminal, the pacman hook for an
  app's allowance), and `/etc/default/ufw` (IPv6 on or off changes what Block all needs): a burst
  of writes is one read 150 ms after the last. Core's own change reads the state when the change is done, so
  what ufw writes meanwhile is no reason for another read: events are skipped while a change
  runs, a timed read waits until none does, and one due or in flight when a change starts is
  dropped.
- Core's waits sit a little past the helper's own limits, and name them: a change waits past
  `mars-firewall@.service`'s TimeoutStartSec (a password ask), a read past
  `mars-firewall.socket`'s PollLimitIntervalSec (a paused socket answers after it): the
  `READ_WITHIN` and `PASSWORD_ASK_WITHIN` every root socket shares (util/root_socket.rs).
- Routed is denied; the hotspot's forwarding on ap0 is a pair of route rules, not a row (`allowed`
  lists incoming rules only).
- The allowances Mars keeps (Mars Link, the hotspot's DHCP and DNS on ap0 and its forwarding,
  LocalSend and SSH while installed) are ufw app profiles and rules `/usr/lib/mars/root/firewall apply` puts in place
  (from root/apply.sh and the pacman hook), with ufw's first turning on (by apply, or by `on`
  before apply ever turned it on: one rule either way, the allowances first and ufw turned on
  only once every one is in place, else `on` answers which failed); the helper's docstring says
  which and why. Core only shows them.
- What the helper can't do reaches the page as a sentence, not its raw text:
  `RootFailure::is_not_set_up` (util/root_socket.rs) is "isn't set up yet" (`unavailable`), and
  the helper's own "ufw is not installed" is matched here. A connection reset before an answer
  is not "not set up": systemd also resets connections past the socket's MaxConnections, so a
  busy socket and a failed `mars-firewall@.service` both read "didn't answer" (`failed`), and
  the next read tries again.
- `MARS_SYSROOT` moves the socket and the watched folders for tests.
