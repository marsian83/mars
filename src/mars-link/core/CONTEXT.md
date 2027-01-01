# mars-link-core

The running side of the link, shared by both ends: the laptop daemon (`../daemon`) and the
Android app (through `../android`). It owns the sockets, the clock and the state folder, and
drives `mars-link-proto` (see `../proto/CONTEXT.md` for the wire formats and handshakes).
Nothing in it knows about D-Bus, JNI or a UI: callers talk to it through `NodeHandle` and
hear back through `Notice`s.

## Shape

- `Node::start(NodeConfig { state_dir, name, direct_group, longest_between_rounds })` (inside a tokio runtime) opens the
  store, binds the link listener and the beacon sender, and returns the node, a cloneable
  `NodeHandle` and the `Notices` receiver (`recv().await`). `Node::run` is the hub loop; dropping it stops
  everything. `direct_group` is the laptop's Wi-Fi Direct group (name, passphrase), put into
  every pairing code; devices pass `None`.
- `hub/` owns all state (pairs, links, the pairing window, the beacon schedule) in one task.
  Everything else is a small task that reports to it over one channel (`HubEvent`): the TCP
  listener, each dial, each link, each beacon socket, a join attempt, and the handle's
  commands. Handshake crypto runs inside the hub (a few Curve25519 operations); socket waits
  never do.
- `carrier.rs`: a link runs over any byte stream (`Carrier`, a boxed `AsyncRead + AsyncWrite`):
  TCP, or a USB cable or Bluetooth LE channel the caller opened. `Via` is which kind (`Network`,
  `Cable` or `Bluetooth`), used to pick lanes and links. `LinkKind` is what callers show: `Cable`,
  `Wifi`, `WifiDirect` or `Bluetooth` (`as_str`: "cable", "wifi", "wifi_direct", "bluetooth";
  `via()` maps it back). A network link records its
  own end's address when it comes up and, from that, the local interface it runs over
  (`networks::interface_of`). It is `WifiDirect` when that interface is the one the caller
  named with `NodeHandle::set_direct_group_interface` (the laptop's daemon names `ap0` while
  its group runs; nothing on a device does, so a device always says `Wifi`). Never decided
  from an address range: the hotspot and setup network share the group's subnet.
- `link_task.rs` carries one link: a reader and a writer around the session's opener and sealer,
  run side by side (a writer stuck on a full socket never stops the reading, so two transfers
  in opposite directions can't deadlock), flushing after each message (a USB writer only sends
  on flush). The writer has three queues, taken in this order: the live one (16 messages, audio
  records: `../audio`), the normal one (`send`, 64 messages, never waits) and the bulk one (4
  messages). A message already being written is never cut, so live audio waits at most for one
  file chunk (64 KiB) or display frame plus what the kernel holds (`TCP_NOTSENT_LOWAT`).
- `NodeHandle::lane(key)` hands out the best link's bulk queue (`Lane`, `reserve`/`send` wait for
  room: that is the backpressure; `try_send` never waits and says `Full` or `Closed`, for
  display frames, which are dropped rather than queued). `NodeHandle::live_lane(key)` hands out
  the live queue the same way, used only with `try_send`: late audio is dropped, not queued.
  A lane belongs to one link; when that link ends it is closed,
  and the caller asks again (`../files` does, every 250 ms, so it follows the cable). Network
  sockets have `TCP_NOTSENT_LOWAT` 128 KiB, so a small message never waits behind megabytes the
  kernel queued.
- The crypto crates (chacha20, poly1305, snow and friends) and proto build at opt-level 3 in the
  otherwise size-optimised release profile: at "s" one core sealed and opened 130 MB/s, at 3
  about 500.
- Links are kept per device and per `Via`: at most one network link and one cable link, both
  up at once. `send` refuses a message over `MAX_MESSAGE_LEN`, which would end the link at the
  other side, and goes over the best (cable, then network, then Bluetooth); when the cable goes
  the network link is already there, so the device never shows as unlinked. A Bluetooth link
  only stands in until another comes: it isn't made beside one, and gives way to one. A new handshake over the same `Via`
  replaces the old link. Messages from the two links are not ordered against each other.
- Notices: `DevicesChanged`, `PairingRequest { name, device, description }`, `PairingEnded`,
  `PairingCodeChanged { code }`, `Message { peer, message }`. Messages are opaque bytes here; the packet format above them
  belongs to the callers.
- The notice queue is bounded without losing anything that matters (`notices.rs`). Messages
  (file chunks, display input, audio) are never dropped: at most 256 places wait for the caller,
  a message taking one per 128 KiB it holds (`places_for`), so 32 MiB at most, and a
  link's reader takes a place before passing one to the hub and waits when there is none, so a
  slow caller slows the sender through TCP instead of filling memory. The hub itself never
  waits on the caller, and once the caller drops `Notices` everything is let go as before. `DevicesChanged` right after a waiting `DevicesChanged` is folded into
  it (the caller reads the state when it handles one), and a `PairingCodeChanged` right after a
  waiting one replaces its code; nothing else folds, and order is kept.
- That back-pressure only holds for short stalls. A caller stuck for more than 40 s leaves the
  peer facing a zero window, and the peer's `TCP_USER_TIMEOUT` (`connections.rs`) aborts the
  link; the message a reader held and its unread bytes go with it. "Never dropped" is about the
  queue, not about a stalled daemon.
- Callers must never await a link's writer (`Lane::send`/`reserve`) inside the `Notices` loop:
  with readers parked on a full queue, two opposite transfers would then deadlock across the two
  machines. Use `node.send` (`try_send`) there and reserve lane room in a task of its own, as
  `files` does.
- `DeviceView`: `key`, `name`, `link` (`Option<LinkKind>`, none when unlinked; `is_linked()`,
  `via()`), `address`, `presence` (the device's Bluetooth marker, see below), `direct_group` (on
  a device: its laptop's group, from the pairing code). Its JSON (camelCase, read by the app)
  keeps `via` (null, "network", "cable" or "bluetooth") and has no `link`. `NodeHandle::device(key)` is the
  one lookup of a single device; `devices()` lists them all.
- State lives in the folder the caller gives, mode 0700: `identity` (the 32-byte private key)
  and `pairs.json` (each device's key, name, pair secret, last accepted handshake time, last
  address, and on a device the laptop's direct group), and `networks.json` (other subnets, see
  "Other subnets" below). All are written with
  `write_private_atomic` (exported for the daemon too): 0600 into `NAME.new`, fsync, rename.
  `lock(&mutex)` (exported) takes a std mutex and uses a poisoned one as is.

## Finding each other

- Networks: every up, non-loopback interface with a private IPv4 address. The broadcast address
  is computed from the netmask: the hotspot's `ap0` reports its own address as broadcast. The
  core never watches for changes itself: callers call `networks_changed` (the daemon from
  rtnetlink) or `networks_changed_in(place)` (the app from Android's network callbacks, since
  apps can't bind netlink, naming the Wi-Fi network it is on: see "Other subnets").
- Joining a network restarts announcing: a beacon per pair without a network link to each
  network's broadcast address and the pair's last address, at that pair's beacon port, every 2 s
  doubling to the caller's `longest_between_rounds`, stopping once every pair has one (a cabled device still gets a network link,
  so pulling the cable loses nothing). A lost link restarts it too, and so does an interface
  running again with the address it had (`Interfaces::running`, host-only bridges left out, since
  a container starting is no network joined): the network list never
  changed then, and links through it are left to live or die by themselves.
- The laptop's rounds stay 30 s apart because a device that rejoins behind a one-way router can't
  say so, and the datagram to its last address is what finds it. So an address inside the direct
  group is never kept as the last one: broadcast already reaches the group. (Only the laptop
  knows which interface the group is on; a device keeps the laptop's group address.) The app's slow to
  5 min: a device knows when it joins and looks then. Only the sweep of other subnets, hundreds of
  datagrams, slows to 5 min (`Announcing`: `rounds` and `sweeps` each have their own pace).
- A device without a network link telling other networks than it last told (it joined one while
  linked over Bluetooth) restarts announcing too, also when the laptop knew them all. Leaving a
  network tells an empty list, so coming back to the same one is a change.
- `look_now` (a person pressed "look again" on either end, or the app joined a network) reads the networks again and restarts
  announcing at once, whatever changed: the next round goes out now, then 2 s doubling as above.
- `nearby(peer)` (the caller saw a Bluetooth connection to that paired device: the daemon when
  one comes up, the app each time `Nearby` tries): with no network link to it, one round goes
  out now and the pace stays as it was, at most once per 2 minutes per device (`NearbyLooks`),
  since a sleeping device's Bluetooth link can come and go every few seconds. A phone on Wi-Fi
  was seen to answer a round only while awake (six rounds 5 minutes apart unanswered, the next
  answered in a second once it was in hand; why is not known); a Bluetooth connection coming up
  is when it is likely awake.
- A dead network link is noticed three ways. The stream ends or fails (the other side closed it,
  or its interface went away). A local network disappearing ends every network link to a peer
  inside it at once: the laptop's direct group restarting takes `ap0`'s address away, and
  nothing else would tell that socket. TCP keepalive (25 s idle, 3 probes 5 s apart) and a
  40 s limit on unacknowledged data catch the rest; without the limit, a send into a dead link
  waits out Linux's retransmits (about 15 minutes) and the link looks alive all along.
  Linux lets that limit end keepalive too: once it has passed, the first unanswered probe ends
  the link, whatever the probe count. So the three probes must all fit inside it (25 + 2 × 5 <
  40): with 30 s idle and 20 s, a single lost probe ended a quiet link.
- Receiving: one UDP socket per beacon port in use (each pair's ports for yesterday, today and
  tomorrow, so a midnight or a clock a little off never misses), redone at each UTC midnight.
- Each node has one sending socket (an ephemeral port, also read: answers come back to it) and
  the listening sockets. `Heard` says which one a datagram came in on.
- On a valid beacon (`Sight::reaction` in `hub/discovery.rs`):
  1. Heard on the sending socket: it answers a beacon of ours, so this side dials the address
     it came from at the link port inside it ("dial toward whoever answered").
  2. An announce from outside every local network: answered from the socket it was heard on to
     its source address and port, whatever the keys, and this side waits to be dialed. A
     stateful router lets that answer back as return traffic; a dial from here would be a new
     connection the router may block (guest to main).
  3. Otherwise, as on one network: the side with the smaller public key dials; the other
     answers an announce with an answer beacon to the sender's beacon port and waits.
  A beacon from a device that is already linked still leads to a dial: it means the device lost
  the link, and the new handshake replaces the stale one.
- The dialer redials every hour (rekey); a failed redial is retried a minute later. Across a
  one-way router that is the side that can open connections, so rekeys keep working.
- Everything listens inside `LINK_PORTS`, which `root/apply.sh` opens in the laptop's ufw to
  private addresses only.

## Other subnets

Broadcasts never cross subnets, so a device on a guest network never hears the laptop on the
main one. Each side remembers that a subnet exists, never an address (DHCP moves those).

- Telling: a core message `{"networks": {"subnets": ["192.168.1.0/24"]}}` on every link
  opened and to every linked peer when the local networks change, both directions. It lists the
  node's own subnets except the direct group's interface, only private IPv4 with a prefix from
  /22 to /30 (`Subnet::worth_reaching`, `subnets.rs`).
- Keeping (`KnownSubnets`, `networks.json`, 0600, never sent anywhere): per place, the subnets
  peers said they were on, each with when it was last told (unix seconds), not counting this
  node's own subnets; at most 8 per place (the oldest goes); refreshed at most once a day, so a
  rekey doesn't rewrite the file; dropped after 60 days untold. A corrupt file is logged and
  started empty.
- The place (`place.rs`): what the caller named (`networks_changed_in`: the app sends
  `"<subnet> via <gateway>"` of its Wi-Fi network), else, on Linux, the default route's gateway
  from `/proc/net/route` and its hardware address from `/proc/net/arp`:
  `"192.168.1.0/24 02:00:00:00:00:01"`, or `"192.168.1.0/24 via 192.168.1.1"` while the
  gateway's address isn't resolved. No SSID: the core can't read it, and the gateway's hardware
  address with the subnet already tells networks apart. No default route: no place, nothing
  kept or reached.
- Reaching: each sweep, with any pair unlinked, every host of the place's kept subnets
  (skipping any overlapping a local network) gets each unlinked pair's sealed announce at that
  pair's beacon port, from the sending socket, paced over about a second (`BeaconSockets::sweep`;
  a new sweep cancels one still going). A /24 is 254 datagrams of ~100 bytes per pair. The pace
  starts as the rounds' does but slows further: 2 s doubling to 5 min, restarted on joining a network, a new place or
  a lost link, stopped when all are linked.
- Across a router that passes main to guest only: the laptop's announce reaches the device, the
  device answers back from its listening socket (rule 2 above), the reply passes as return
  traffic to the laptop's sending socket, and the laptop dials (rule 1). The device's own
  sweeps into the main subnet are dropped by such a router and cost only those datagrams.

## Cables

The caller finds and opens the cable; the core only runs the handshake and the link over it.
The device speaks first (it knows which laptop it is plugged into: the laptop's key arrives
with the cable), so `NodeHandle::open_cable(carrier, laptop)` on the device dials and
`NodeHandle::accept_cable(carrier)` on the laptop answers. Both return the other side's key once
linked, or `LinkFailed` (`NotPaired`, `Refused`, `Io`). Cable links are never rekeyed (one
stream per plug); they end when the cable does.

Before the handshake each side greets: an empty record. Android's accessory can only be read
with a blocking read that nothing cancels, and either side can open it again while the other's
old link still reads it (the app restarted, the daemon restarted). So:
- The laptop greets when it opens the cable and answers every greeting while it waits for the
  first message, with no time limit (on a first plug the person is still answering Android's
  dialog; unplugging ends the wait with an error).
- The device greets and waits, with no time limit, for a greeting back before it sends its
  first message, so that message always reaches a side that is listening: a message sent into
  the old link would be lost and leave the device's read hanging, which keeps Android from
  opening the accessory again.
- A greeting on a running link means the other side opened the cable afresh: the link ends.
  Greetings are skipped while waiting for the handshake reply.

## Bluetooth

For a device the network can't reach either way. The callers open the channel (an L2CAP LE
channel on proto's `BLUETOOTH_PSM`: the daemon listens, the app connects); the core only reads
it. No greetings: nothing reopens a Bluetooth channel under a waiting read.
- Laptop: `NodeHandle::accept_bluetooth(carrier)` reads the first record. While a pairing window
  waits for its first request and that record is a `JoinRequest` for it, it is the window's
  join attempt (paired with no address: `Route::Bluetooth`); otherwise it is a link initiation.
  A waiting attempt, from either way, stops the window's own task (`PairingWindow::hold`), so
  the window doesn't expire under the person's prompt; `PairingExpired` carries the window's
  number and ends only that window, and only while nothing waits.
- Device: `join` also takes a carrier handed in with `offer_join_carrier` (false, and the carrier
  is dropped, unless a join is still looking for the laptop: `join_reaching`). Whichever way
  reaches the laptop first is used, so on a shared network Wi-Fi wins. Paired that way, the
  device's `address` for the laptop is empty and the app opens a link with `open_bluetooth`.
- Later the app opens a link with `open_bluetooth` whenever it sees the laptop's marker and has
  no link to it, so a Bluetooth link stands in after a restart or a lost Wi-Fi too.
- `open_bluetooth` refuses with `LinkFailed::AlreadyLinked` while the device has a Cable or
  Network link, checked when it starts and again once the handshake is done, so the device opens
  one only with no other link. A Bluetooth link the laptop answers while it still holds a Network
  link (dead, not yet noticed by keepalive) ends that Network link there. Every new Bluetooth
  link to a peer without a Network link restarts announcing on both sides: the other end is
  awake and here. A new Cable or Network link ends the Bluetooth one.
- The link carries the device's networks as any link does: the laptop keeps the subnet and
  looks at once (a newly learned subnet restarts announcing), dials the device across a
  one-way router, and the Bluetooth link gives way.
- No live lanes over Bluetooth (`lane` refuses `LaneKind::Live`): a few hundred kB/s carries
  messages and files, not sound or screens.

## Presence

`PublicKey::presence_id()` (proto) derives a random-looking UUID from a key. The laptop
advertises its own over Bluetooth LE; a device scans for its laptop's (`DeviceView::presence`)
and joins the laptop's direct group when it sees it. Derived, so it costs nothing to share.

## Pairing

Two halves, one per role; both end in the same `add_pair` (store, beacon ports, announce).

- **Laptop** (`hub/pairing.rs`): `start_pairing` opens a TCP listener for 5 minutes and returns
  the pairing code text (the QR code's content): this machine's key, a one-time secret, every
  local address with that port except those on a host-only bridge (a bridge with no port that
  has a device behind it: Docker's, libvirt's, Waydroid's; no phone can be on one, and anything
  in a container still finds the laptop by beacon), and the direct group (so a device on a network that can't reach
  the laptop joins the group first and pairs over it). The first message sealed with the secret raises
  `PairingRequest`; strangers and wrong secrets are dropped silently and the window stays open.
  `answer_pairing(true)` stores the pair, with the address it came from as the first place to
  beacon. The name sent back is the one given to `Node::start`, or since then to
  `NodeHandle::set_name`.
  The request's `description` is the device's bytes as given (proto CONTEXT.md, empty from an
  old app). While a request waits, its connection is watched: the device closing it (the person
  backed out, the app died) ends the window (`PairingEnded`), so a later Pair can't store a
  pair the device never got. A wake-up with nothing to read is not a close: tokio's
  `readable()` can wake spuriously, and taking that for a close ended waiting requests at
  random (the device then saw `Refused`). `pairing_closes_at` is the window's end (5 minutes after it opened).
- **Device** (`hub/joining.rs`): `join_described(code, description)` (`join` sends none) tries the code's addresses, those on one of this
  device's networks first, 5 s each to connect. The first that answers gets the pairing message,
  and the device waits up to the 5-minute window for the person at the laptop to confirm. A
  closed stream means declined, expired, or a wrong code (the laptop never says which).
  `JoinFailed::Unreachable` when no address answered and the laptop didn't dial in (below).
- **Across a one-way router** (a device on a guest network that can't open a connection to the
  laptop): while its window is open and nobody waits on it, the laptop adds a pairing beacon to
  every announce round and sweeps it into the place's kept subnets ("Other subnets"), rounds
  capped at 8 s apart instead of 5 min. It is sealed with a key from the one-time secret
  (`LaptopPairingBeacons`/`DevicePairingBeacons`, `pairing_beacons.rs`, proto `BeaconKey::for_pairing`), once per swept
  host with that host's address bound in (`Sweeping::AddressedTo`), and carries the pairing
  listener's port, sent to `pairing_beacon_port(secret)`. A device opens it only with one of
  its own addresses, so a neighbour can't pass its copy on and pose as the laptop. A joining device listens on
  that port (added to its beacon ports) and on a TCP port of its own for the whole attempt; on
  the laptop's beacon it answers back from the socket it heard it on, carrying that TCP port,
  and the reply passes the router as return traffic. The answer is not bound to an address: the
  device can't choose the source address its reply leaves from (a VPN or a second network moves
  it), and replaying it needs the device's own Wi-Fi traffic. The laptop, hearing the answer on its
  sending socket, dials that port (`PairingWindow::dial_answerer`, again after 6 s if asked) and hands
  the stream to the window as if accepted: the device still speaks first, so the handshake is
  unchanged. The device takes a connection only from an address its beacon came from, runs this
  beside the direct attempts (first stream wins) and waits 20 s more after they all fail. Each
  join has an id: a later join replaces the listening, and an earlier one ending leaves it. It
  only reaches subnets some paired device once told the laptop about (with none, each round logs
  so); a never-seen network needs the direct group or Bluetooth.
- The code's addresses are the networks at the moment. While a window is open, every network
  change makes the code again with the same secret and port, and a different text goes out as
  `PairingCodeChanged`: the laptop's group comes up seconds after the code was shown, and the QR
  code is redrawn with its address instead of the code waiting for it.

## The laptop's group, told over the link

A message whose first byte is 1 is the core's own (0 is a file chunk, 2 a display frame, 3 an
audio record, `{` a caller's packet) and
never reaches the caller: JSON after the byte, `{"directGroup": {name, passphrase}}` or
`{"networks": {"subnets": [...]}}` (above). One a side doesn't know is logged and dropped.
A node with a group of its own (a laptop) sends it on every link it opens, as its first message;
a node without one (a device) stores it on that pair, so a device paired while the code carried
no group (or an older group) learns it on the next link and `DeviceView.directGroup` follows
(`DevicesChanged`). The group is fixed for a node's life (the daemon reads it at start), so a
changed group reaches every device with the links made after the restart. An app from before
gets the message as a packet it can't parse and drops it.

## Tests

`connections.rs`: a failed accept is tried again after a pause (`accepted`, used by every accept
loop here and in the daemon), at once when only that one connection failed.
`link_task.rs` unit tests: live messages go before small and bulk ones queued earlier, a full
live lane refuses at once, and the writer ends with the link after what was queued live.
`notices.rs`: repeats in a row fold and nothing else does, a full queue holds a reader until the
caller takes one, nothing waits once the caller is gone, a waiting caller hears a later notice. `pairing_window.rs`: the watch stays
quiet while the device waits and fires when it closes. `private_file.rs`: whole, 0600, nothing
left beside it. `subnets.rs`: which subnets are worth reaching, hosts, learning per place,
the 8-per-place cap, the once-a-day refresh, 60-day expiry, the file's JSON; `store.rs`: kept
subnets survive a restart in a 0600 file. `place.rs`: the default route with the lowest metric,
the gateway's hardware address only from a complete entry on its interface. `beacon_sockets.rs`:
a sweep spreads over about a second (paused clock), and an answer sent from a listening socket
to the source comes back on the sender's socket. `hub/discovery.rs`: the reaction table (same
network unchanged, from elsewhere answered back, an answer to one's own beacon dials).

`one_way_tests.rs` stands two nodes in for two subnets behind a router that passes one way only,
without root: the "main" node has no listening sockets and refuses incoming connections (the
router dropping guest to main), no local networks and a kept loopback subnet `127.0.0.0/30` for
its place; the "guest" node's only local network is a made-up `127.0.2.0/24`, so main's beacons
come from elsewhere. The link comes up only if main sweeps, the guest answers back to the
source and main dials. Breaking the answer-back rule fails it. The rig (`hub::Rig`, set with
`Node::rig` before `run`) exists only in test builds.

`tests/two_nodes.rs` runs two nodes in one process: one opens pairing, the other joins from the
code (and keeps the laptop's group and presence), both see the link come up, and messages go
both ways (one of 200 KB, spanning records). A second test plugs a cable (two in-memory pipes
with a task between them), sees both sides move to it, then pulls it and sees both fall back to
the network link that stayed up. A third: a cable to an unknown laptop is refused. The nodes
share the machine's beacon ports (SO_REUSEADDR), so it needs a private network up. A fourth
pairs with a laptop that has no group, starts the laptop again with one, and sees the device
learn it on the new link.
