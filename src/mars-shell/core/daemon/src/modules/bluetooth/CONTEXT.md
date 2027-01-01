# bluetooth

`bluetooth` (INTERFACE 3.8) reads the adapter and devices from BlueZ's object manager
on the system bus (`util/objmgr.rs`), as the bar's Bluetooth source and the Bluetooth panel show
them. `view.rs` holds the device kinds, glyphs, battery, the panel's rows and lists, the
details page and the bar's Bluetooth source. Golden-tested by `goldens/bluetooth.jsonl`
(recorded over made-up BlueZ objects).

## Reading

GetManagedObjects with NO_AUTO_START (asking never starts bluetoothd) and BlueZ's signals.

## The radio's soft block (soft_block.rs)

BlueZ refuses Powered while the kernel holds the radio's rfkill soft block (`off-blocked`), and
systemd-rfkill brings a block back on every start, so without help the switch could never turn
Bluetooth on again. Turning it on lifts the block first: one `struct rfkill_event` (index, type,
operation, soft, hard) written to `/dev/rfkill`, which the seated user may write. BlueZ refuses
only when a hardware switch holds the radio.

## Acting (actions.rs, agent.rs)

A core that may act exports `org.bluez.Agent1` at `/com/marslinux/shell/bluetooth_agent` once and
registers it (`KeyboardDisplay`) whenever the object mirror goes from no BlueZ to BlueZ. It never
calls RequestDefaultAgent: RegisterAgent alone puts an agent in BlueZ's default queue (the first
one registered heads it, later ones wait behind), and mars-link's agent asks to head it only while
its pairing window is open, then unregisters, so BlueZ falls back to this one. Another agent that
registered first (a terminal's) keeps Connect's questions; this core doesn't take them from it.

Being registered all the time means BlueZ hands this agent every request, from any device, and
the adapter stays bondable. So `answers_for` is the whole gate, and it answers only bluetoothd's
name owner:

- the device of a pairing this core started: every question, authorisation (Just Works consent,
  AuthorizeService) granted without a prompt;
- a device this core is connecting: code questions only. A device that lost its key re-pairs
  inside Connect and asks for a numeric comparison (BlueZ sends Connect's auth to the default
  agent; the bonding agent is used only for Pair). The prompt says `again: true` (the device is
  still Paired here).
- everything else is Rejected: strangers, and authorisation for untrusted devices, which mars-link
  relies on to keep phones' audio out (src/mars-link/bluetooth/CONTEXT.md).

BlueZ refuses a Just Works re-pair of a paired device before asking any agent
(`JustWorksRepairing=never`), so headphones and speakers that lost their key only ever fail
Connect with `br-connection-key-missing` / `le-connection-key-missing`. That marks the row
`forgot` while it stays paired and not connected, and the ui offers Pair Again: RemoveDevice,
then Pair once discovery finds the device unpaired at its path. BlueZ drops the old object before
RemoveDevice replies, so only an object seen after the reply counts. For 2 min it waits for the
device (pairing only while the panel shows, so closing it to reach the device is fine), and the
state carries `note`; bluetooth.cancel_pair, the adapter going off, or acting on the device by hand
stops it; not found, `error`. It is never automatic, and never matches by name: a device spoofing
the address fails Connect the same way, and a Pair this core starts accepts Just Works without
asking, so a same-named stranger (or an LE device back under a new private address) is left in
the list for the user to tap.

It discovers (SetDiscoveryFilter `DuplicateData: false`, then StartDiscovery) while `bluetooth`
is shown and the adapter is on, and stops when the panel goes.

- Pair, then Trusted, then Connect, one pairing at a time. Calling it off (prompt.cancel,
  .cancel_pair, the panel closing) sends CancelPairing.
- One prompt at a time: a question from another device while one is open is Canceled, so a
  connect asking for a code never cancels a pairing's prompt.
- Prompts `bt.confirm`, `bt.pin`, `bt.passkey` wait for prompt.answer; `bt.pin_shown` and
  `bt.passkey_shown` are only shown (BlueZ is answered at once) and go when the pairing ends.
  With the panel hidden BlueZ gets `Canceled "the panel closed"`; authorisation is granted.
- Rows carry `busy` (connecting, disconnecting, pairing, forgetting) and the words for a failure for 8 s
  (`error`); those replies are `{connected|disconnected|paired, error?}`. Power and forget
  failures answer `failed` and stand as `error` in the state for 8 s.
- The front door's `send bluetooth connect|disconnect|pair|forget NAME` finds the device by name or
  address (case-insensitive) and does what a click does.

## Connected (bearers.rs)

`Device1.Connected` is true while any link to the device stands. Once the LE side of a dual-mode
speaker is bonded as well as its classic side, BlueZ reconnects the LE link whenever the speaker
advertises: measured on a Marshall Emberton II, `Device1.Connected` was true again 0.5 s after a
disconnect, with no audio link. (`Device1.PreferredBearer = "bredr"` stops that reconnect; nothing
here sets it or counts on it.)

BlueZ also exports each link on the device's path (seen in 5.88), `org.bluez.Bearer.BREDR1` and
`org.bluez.Bearer.LE1`, with their own `Paired`, `Bonded` and `Connected`, signalled like any
other property; the object mirror keeps every interface, so they need nothing more.
`bearers::connected` is the one answer to "is it connected", for the rows, `bluetooth.paired`,
the bar, the sounds and all that reads `Dev::connected` (the nearby card, the `forgot` mark, the
front door), and through those topics for the extensions' wake and the launcher:

- A device that plays over classic audio is connected while its classic bearer is. That is one
  that lists Audio Sink (110b) or Handsfree (111e), has a `Bearer.BREDR1` that is `Paired`, and
  lists no LE Audio service (Audio Stream Control 184e, Broadcast Audio Scan 184f, Published
  Audio Capabilities 1850). Audio Source (110a) is not one of them: it is what a phone lists,
  and a phone held over LE alone is connected.
- Every other device goes by `Device1.Connected`: one with LE Audio plays over its LE link, one
  whose classic side isn't paired has no classic link to wait for, and a bluetoothd without
  bearer objects is read as before.

The commands call `Device1.Connect` and `Device1.Disconnect` whatever `connected` says.
Disconnect ends both links. Connect on a dual-mode device with one link up connects the other
(org.bluez.Device(5): "Connect the disconnected bearer if already connected"), so a click on a
speaker whose LE link alone is up brings its audio up. Only the front door looks first
(`connect` when not connected, `disconnect` when connected), by the same answer as the row.

## Sounds

`device-added` / `device-removed` when any device turns connected / not connected (Connected
above), on any adapter; the first mirror after the module starts (or after bluetoothd went away)
is only the baseline. A reconnecting LE link of a classic speaker is therefore silent.

## Naming and order

- A device's name is its Alias, else Name, else Address, else "?" (the bar
  says "a device", `bluetooth.paired` says "Device").
- A dual-mode device can name its LE side apart: an Emberton II reads "EMBERTON II [LE]" over
  LE, and BlueZ then shows that as both Name and Alias, so the name would change with the link
  last used. A trailing " [LE]" is dropped from the name the device sent, wherever a name is
  read (rows, bar, `bluetooth.paired`, prompts, the front door, the product name match, the
  twin's name). BlueZ's Alias equals Name until the person sets one, so an Alias that differs
  from Name is theirs and is kept whole, " [LE]" included.
- Some dual-mode devices keep a second, fixed random address for LE (measured: a Marshall
  MAJOR V, where the Emberton II's LE side merges into the classic object). BlueZ then holds two
  paired devices. `le_sides.rs` takes the LE one out of the mirrored objects as they arrive, so
  no row, bar entry, sound or extension ever sees it: a paired device at a random address whose
  sent name ends in " [LE]", next to a paired one at a public address on the same adapter with
  that name. Forgetting the device removes its LE side first.
- The panel reads the first powered adapter (else the first); its devices are those on that
  adapter. The bar's devices are every connected one, on any adapter.
- The other devices keep their order until the set of them changes; then they are put in path
  order and sorted nearest first by RSSI with a stable sort.
- A device's battery is a number (`battery`, as BlueZ last reported it) with the shared charge fields
  (`util/charge.rs`), `low` at Lock & Sleep's `warn_at` (idle/CONTEXT.md); the ui draws the mark
  and the percent.
- A connected device with no `Battery1` gets the kernel's level and charging state
  (kernel_charges.rs): its HID driver registers a power supply of its own, as hid-playstation does
  for a DualSense, and `device/uevent`'s `HID_UNIQ` is the device's Bluetooth address. Levels are
  read when such a supply comes, goes or announces itself, and when the panel opens, because
  hid-playstation announces no change on kernels up to at least 7.3. Reading some supplies asks the device
  over the air, so it is done off the module's loop. hid-nintendo gives a rough level and no
  percent, so its controllers show none.
- The same reading says when a paired device is on a USB cable instead (`by_cable`: its `HID_ID` is
  on bus 0003). BlueZ calls such a device disconnected, so its row says `wired` and "Connected by
  cable". The bus is checked because a supply outlives a wireless disconnect for a moment.
- The details pages walk every paired device in path order; the rows put the connected ones
  first, so the goldens compare the pages by path.

## Products (products/, dressing.rs)

`share/mars/data/devices/` is a copy of the public mars-devices repo's `index.json` and
`art/generic/`, with `source.json` naming the commit it came from (refresh all three together).
A device's product, first match wins:

- **Advert**: one decoder per scheme reads the device's advert into the scheme's key (index.json
  `keys.<scheme>`) and whether the device is in pairing mode. A device can send more than one
  scheme; the first (Fast Pair, Samsung, Apple) whose key the catalogue lists wins, so an unlisted
  Fast Pair model never hides a listed Samsung one. See Decoders below.
- **Remembered**: `$XDG_STATE_HOME/mars/bluetooth-products.json`, address → product id, for paired
  devices recognised by their advert (a paired device stops sending the pairing advert). Entries go
  when a device is unpaired while its adapter is there. An adapter that goes (a dongle pulled out,
  bluetoothd restarting) takes its devices with it, and they come back paired. One unpaired while
  core wasn't running keeps its entry: that looks the same.
- **Model number** (model_number.rs): vendor and product from `Device1.Modalias` in index.json
  `keys.pid` (`usb:`) or `keys.btpid` (`bluetooth:`). BlueZ reads it from the device's own record, usually only once paired, so controllers,
  keyboards and mice, which send no pairing advert, get their product then. The vendor is a USB id or
  a Bluetooth company id, two registries whose numbers overlap, hence two lists. A number listed for several products is no match.
- **Name**: the longest product name (6+ letters and digits, case and punctuation ignored) inside
  the device's name, or a shorter one (4+) that is the whole name; a tie between products is no match, nor
  is a name that goes on to another model ("Smart Band 8 Pro" is not a Smart Band 8). Names a device
  sends that differ from its product's are listed in mars-devices `sources/more-ids.csv`. For display only: nothing that decides
  who is paired with ever goes by name (see Pair Again above).

Apart from the product, a paired device's `Device1.UUIDs` can name its extension: index.json
`services` lists `[uuid, brand, extension, categories]`, where `uuid` is a whole UUID or the
start of one (Soundcore ends its control service in the model), matched case-insensitively and
longest first, and `categories` are the kinds the brand's extension covers. A brand's
control protocol sits behind its own RFCOMM service, which BlueZ lists only once paired, so this
reaches models the list has no ID for. build.py writes the services of every built extension
except one marked `listed_only` (Galaxy Buds today), which is offered by product alone, so a
model it doesn't support never gets it through its service. Every other extension takes any
model of its service and shows what that model reports, or says it is unsupported. The product's
own extension wins; a product without one takes the service's only when both name the same brand.
A device with no product gets a `Shown` with no id, the service's brand (none without a service)
and the device's own name. Its kind, icon and generic picture come from the service's one category
that its BlueZ icon fits, else from its likely kind below; with neither it keeps BlueZ's kind and
gets the "other" picture. The row never claims a model.

### Likely kind (products/announced.rs, worded.rs, likely.rs)

BlueZ's `Icon` loses most of what a device announces (a car and a hearing aid become
"audio-card", a watch gets none), so the kind is read from the codes themselves, Bluetooth
Assigned Numbers' Class of Device and Appearance Values. Appearance is read first: it has codes for
earbuds, neckbands, soundbars and touchpads that the class lacks. Earbuds, neckbands and headphones
all commonly announce the class "wearable headset" or "hands-free", so those (and Appearance's
"headset") are only Audio, a kind with a neutral picture, until the name says more. The name's
words refine a code of the same family and never overrule one of another: a phone called "Bob's Tag"
stays a phone. A phone code with "watch" in the name is a watch, since some watches announce one.
Words such as Pro, Wireless, Tune, Live, Fit and Clip are left out because brands use them across
kinds; `likely_tests` measures the words against the listed products.

A pairing advert from an LE random address doesn't carry the public address audio pairs at over
BR/EDR. Its **twin** is the unpaired, named, public-address device whose name gives the same
product (or equals the advert's own name), nearest first; it takes the product, the advert's row
is hidden, and Connect on the advert's card pairs the twin. A pairing advert from a public address is the device to pair and looks for no twin
(Galaxy Buds). A device rotating its address can show two adverts at once: the strongest takes the
twin, and every advert of a product whose twin is taken, or that is paired here, is hidden. That
last rule is the only tie between paired AirPods and their status advert: they bond over BR/EDR
only, so BlueZ never resolves their LE private address and the advert stays a second device. An
unnamed advert in pairing mode with no twin is listed under the product's name; one that isn't in
pairing mode can't be paired, so it dresses a device only when that device sent a name. A name the
person gave (an Alias that isn't the address) is never replaced.

### Decoders (products/fast_pair.rs, samsung.rs, apple.rs)

Neither Samsung nor Apple documents its advert. The layouts come from open-source clients that
read their own devices, and from one capture of Galaxy Buds4 Pro in pairing mode; each rule below
says how sure it is.

The mirror shows `ManufacturerData` keyed by the company id in decimal, one entry per company:
BlueZ replaces the bytes when one report carries the id twice. Set-up Galaxy Buds send 0x0075 in
the advert and again in the scan response, so while the panel discovers (active scan) only the
scan response's 13-byte battery block is there, which has no model, and under the monitor's passive
scan only the advert. So the Samsung decoder reads the model from whichever part arrived.

- **Fast Pair**: ServiceData `0000fe2c-…` of exactly 3 bytes is the model ID, sent only in
  pairing mode. The longer form (account key filter, battery) can't be read without the owner's
  account key and is ignored. Fast Pair's own key-based pairing needs Google's anti-spoofing keys,
  so pairing is the ordinary Pair → Trust → Connect.
- **Samsung** (company 0x0075, Galaxy Buds): the key is a 16-bit id of model and colour (0x0167 =
  Buds4 Pro black), big-endian, in ServiceData `a7a473e9-…` bytes 0-1 and in a `42 09` status frame
  at bytes 12-13 (several clients agree), and in a `02 09` frame at bytes 28-29 (our capture only).
  Pairing mode is a `02 09` frame from a public address: one capture is all the evidence. Set-up
  buds send `42 09` from an address that changes every few minutes, and the service data in both
  modes. Paired buds name the same id at the end of a service UUID, `d908aab5-…-86a553dbXXXX`
  (seen on a Buds4 Pro and a Buds3 Pro here), so buds paired before, or renamed, are still known.
- **Apple** (company 0x004C, AirPods and Beats): the value is a run of `[type][length][payload]`
  records; type 0x07 with length 0x19 is proximity pairing (clones send other lengths and are
  left unread), wherever it sits in the run, but only one that starts the value counts as pairing
mode: that is all the monitor's pattern can watch. Payload byte 0 is 0x01 in a status frame, which every
  pair nearby sends while its lid is open or it is in use, whoever owns it: it names the model and
  never means pairing mode. 0x00 is read as pairing mode. That traces to one project and no
  published frame, and another reader says status frames cover pairing mode too, so it stands
  unconfirmed until AirPods are captured with the case button held. Any other first byte (0x07,
  seen from AirPods 4 on connect) isn't plaintext and is left unread. Bytes 1-2 are the model,
  little-endian, the same number as the Bluetooth product id.

Galaxy Buds send one advert per bud, each from its own address. ServiceData bytes 2-3 are the
**pair tag**: the last, then the second-last octet of the pair's Bluetooth address (one client and
our capture, where one bud's address ends with it). Unpaired devices with the same key and tag are
one product: the bud whose address the tag ends is kept, else one in pairing mode, else the
strongest. Every other is hidden, so there is one row, and a card that came for any of them pairs
the kept one.

Colours (products/colours.rs): index.json `colours` lists `[product, colour, [scheme:key]]` for each
colour with art of its own, in `art/<id>/<colour>/`. The colour comes only from the model number a
device sends, never guessed: a key no colour lists, or a device known by name, has the product's usual
picture, which is its most common colour. `Recognised.colour` carries it, a classic twin takes its
advert's, and bluetooth-products.json remembers it as `<id>/<colour>`.

Pictures: a product with `picture` 1 has `art/<id>/still.webp` in mars-devices, with 2 also
`intro.avif` (played once, ending on the still's frame). Each is fetched from
raw.githubusercontent.com at `source.json`'s commit into `~/.cache/mars/devices/<commit>/`
(mars-cleanup's `device-pictures` job keeps it small). The panel wants both for a paired device, whose
pages play the intro, and the still only for one that isn't; the nearby card wants both; a still waits up to a second for its intro before it counts as arrived, so the card
seldom swaps twice and a slow intro never keeps the still away. Until then, offline,
or with the `bluetooth-pictures` feature off, the category's generic picture is drawn. A failed
fetch is tried again when the device next changes, no sooner than 30 s after, twice as long each
time up to an hour; the panel opening or a new card for the device brings that back to 30 s, and
networkd reaching `online` clears it. No timer runs for it: nothing asks while no device changes.

## Nearby card (nearby/)

A new card whose pictures are arriving is held back (`on` stays false) until they are here or a
second has passed, so a kept or quickly fetched intro plays from the start instead of after a swap.

The `bluetooth-nearby` module (feature `bluetooth-nearby`) registers a BlueZ
AdvertisementMonitor1 when the core may act, so BlueZ watches for pairing adverts with the panel
closed: offloaded to the controller where it supports it (MSFT/AOSP extensions), else BlueZ's own
passive scan. Its `or_patterns` are service data with the 16-bit UUID 0xFE2C, and manufacturer
data that starts the way a pairing-mode frame does: `75 00 02 09` (Samsung) and `4C 00 07 19 00`
(Apple). The company id alone would match every Samsung television and phone and every pair of
AirPods in use nearby: BlueZ keeps a device for each advert a monitor matches and signals its
changes, which would wake the core for adverts that can't bring a card. An Apple proximity record
that sits behind another record is therefore not watched; it is still decoded once the panel
discovers. BlueZ offers the monitor
manager only with `--experimental` (`root/etc/systemd/system/bluetooth.service.d/mars-nearby.conf`;
it takes effect when bluetoothd restarts). Without it the module says so once and shows nothing.
BlueZ's D-Bus policy lets any local user reach all of org.bluez already, so the flag opens no new
route.

DeviceFound (RSSI above -60 dBm for 1 s) makes a device close; DeviceLost (below -85 for 6 s) takes
it away, and an untouched card with it. While the monitor is registered, an unpaired pairing advert
the mirror shows at -60 dBm or above is close too: after a controller hardware error bluetoothd can
stop calling DeviceFound for every monitor while its device tree still shows the advert with a live
RSSI. It counts once, when the mirror first shows it so, and until DeviceLost or the object leaves:
BlueZ keeps the last RSSI on the object after the adverts stop, so the value alone must not bring a
lost device back. The mirror is usually ahead of DeviceFound (the RSSI is there from the first
advert), so only a DeviceFound still missing 5 s on is warned about, once per advert. A card comes
for a close, unpaired device whose advert is in pairing mode and names a product nobody has paired
here, unless Not Now or Close declined that product this session; a connect that fails and is left
to time out, or one that finishes, leaves it free to come again. An offered card leaves when its
advert does. Connect waits up to 20 s for the twin (a classic inquiry and the name read that follows it take longer than 8 s; a dual-mode speaker paired through its LE advert address fails with Page Timeout) (the card on screen counts as the Bluetooth
surface being shown, so the bluetooth module discovers while it shows, and its pairing prompts are
answered from the card), then asks `bluetooth.pair` for the twin, else the advert itself; an advert
from a public address with no twin is paired at once. Stopping it (Not Now,
or 90 s without an answer) sends `bluetooth.cancel_pair` naming that device, so a pairing started
elsewhere goes on.

## Who uses a controller (controllers/)

A module of its own, `bluetooth-controllers` (INTERFACE 3.8.2), so that a controller's extension can
step aside for Steam or a game that sets the lights itself. The extension can't look: its unit hides
some paths (`InaccessiblePaths`), which gives it a user namespace of its own, and the kernel then
refuses it every other process's `/proc/PID/fd`. It is told only which kind of program it is, never
a name or a pid.

- Nodes: the HID devices whose driver is `playstation`, by `HID_UNIQ` (the controller's address, the same
  over USB and Bluetooth).
- Opens and closes come from inotify on each node, and nodes coming, going or getting their permission
  from inotify on `/dev`; 0.5 s after one, `/proc/*/fd` is read once. Nothing is polled, and with
  nobody following the topic nothing is watched.
- A program that uses only the kernel's gamepad never opens the node and isn't a user: it sets no
  lights.
