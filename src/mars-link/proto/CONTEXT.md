# mars-link-proto

The private link between the laptop and the user's phones and tablets, written once and used on
both ends through `mars-link-core` (`../core`), which the laptop daemon and the Android app
(`../android`, JNI) both run. It does no I/O: callers own the sockets and the clock and pass
bytes and `SystemTime` in. Keep it that way: the wire formats stay testable without sockets.

## Wire formats

Nothing on the wire names the software, a device or a key. A stranger sees random bytes and gets
no answer.

- **Beacon** (UDP, broadcast or unicast): 24-byte nonce, then XChaCha20-Poly1305 of {sent time
  in ms, 8; link port, 2; flags, 2} with its 16-byte tag, then 0-64 random bytes. 52-116 bytes.
  Flag bit 0 marks an answer to someone else's beacon, so two sides never answer each other in a
  loop. Accepted within 2 minutes either side of the receiver's clock, each nonce once.
- **Beacon key**: HKDF-BLAKE2s(pair secret, info "mars-link beacon" + sender's public key), so
  each direction has its own key and a side can't mistake its own beacon for the peer's.
- **Ports**: everything listens inside `LINK_PORTS` (41000-41255), the one range the laptop's
  firewall opens, to private addresses only (`root/apply.sh`, chosen 2026-11-19 over a
  root helper opening exact ports or the laptop never listening). Within it nothing is fixed.
- **Bluetooth PSM**: `BLUETOOTH_PSM` (0xC5), the L2CAP LE channel the laptop listens on for
  pairing and links when the network can't reach it. Fixed: the device finds the laptop by its
  presence UUID and connects to this PSM.
- **Beacon port**: 41000 + HKDF(pair secret, "mars-link beacon port" + UTC day number) mod 256.
  It changes at UTC midnight; a receiver listens on today's port and, near midnight, the
  neighbouring day's. Two pairs may share a port; the receiver tries every key anyway. The link
  and pairing listeners take any free TCP port in the range.
- **Pairing beacon**: the beacon format, sealed with HKDF-BLAKE2s(one-time secret, "mars-link
  pairing beacon" + "laptop" or "device"), so each side opens only the other's. Its port is
  41000 + HKDF(one-time secret, "mars-link pairing beacon port") mod 256, fixed for the code's
  life. The laptop's is sealed per receiver with that receiver's IP as associated data
  (`seal_to`, opened by `BeaconInbox::accept_addressed_to`). The laptop's carries its pairing port, the device's answer the TCP port it waits on
  (`../core/CONTEXT.md`, "Pairing").
- **Pairing code** (the QR code's text): `mars-link:1:` then base64url of the laptop's key (32),
  the one-time secret (32), then entries: an address (tag 4 or 6, the IP, a 2-byte port) or the
  direct group (tag `g`, then name and passphrase, each a length byte and UTF-8).
- **Presence id**: HKDF(public key, info "mars-link presence"), 16 bytes with UUID version 4
  bits, shown as a UUID. The laptop advertises it over Bluetooth LE; nothing else about it is
  sent, and only paired devices know which key it came from.
- **Stream** (TCP or a USB cable): records of a 2-byte big-endian length and up to 65535 bytes. The first record
  each way is a handshake message, the rest are Noise transport messages. A record's plaintext
  starts with a marker (1 = last chunk, 0 = more follow), so a message spans
  as many records as it needs, up to `MAX_MESSAGE_LEN` (8 MiB). A longer one ends the link
  (`SessionError::TooLong`): without a limit, a paired device that never sends the last chunk fills
  the other side's memory. The largest real ones are album art (4 MiB, 5.6 MiB as base64) and
  copied text (1 MiB, up to 6 MiB escaped in JSON); files go in chunks.

## Handshakes

- **Link**: `Noise_KKpsk0_25519_ChaChaPoly_BLAKE2s`, prologue "mars-link link 1", psk = the pair
  secret. Both sides already hold each other's key, so no key travels, even encrypted. The
  answerer tries each paired device's key on message 1 (60 bytes; the dialer's TAI64N time is its
  payload) and refuses a time no newer than the last one it accepted from that device. The
  caller stores that time per device. The dialer's clock is only compared with itself. Message 2
  is 48 bytes.
- **Pairing**: `Noise_IKpsk1_25519_ChaChaPoly_BLAKE2s`, prologue "mars-link pairing 1", psk = the
  QR code's one-time secret. The device knows the laptop's key from the QR code and sends its own
  key encrypted. psk1 rather than psk2: with psk2 the laptop can't tell a
  wrong secret until after it has answered, so anyone holding the laptop's key could make it show
  a confirm prompt; with psk1 message 1 already proves the secret.
- **Pair secret**: each side puts 32 random bytes in its pairing message (with its name, at most
  64 bytes, cut on a character boundary and at any NUL). The secret is HKDF(device bytes + laptop bytes, salt =
  handshake hash, info "mars-link pair secret"). Not the handshake hash alone: anyone who records
  the handshake can compute that hash.
- **Received name**: shown in the pairing prompt and kept as the device's label, and a tampered
  app doesn't run the sender's `shortened`. So `cleaned_name` strips control, invisible,
  formatting and bidirectional characters (they could forge a convincing prompt), caps the
  length, and refuses a name with nothing visible left, which would ask the user to approve a
  device with no name.
- **Description**: the device's pairing message may carry, after its name, a NUL and up to 2048
  bytes the caller chose (the app: its model and screen as JSON). It rides inside the sealed
  payload, so the crypto is the same; a name never holds a NUL, so a message without one (an
  app from before) reads as no description. A longer one is left out, never cut. The laptop's
  reply carries none. Buffers are 4096 bytes, far under Noise's 65535.

## Sessions

`Session` splits into a `Sealer` and an `Opener` around one `StatelessTransportState`, each with
its own nonce counter, so a reader and a writer can run on different threads or tasks. The stream
keeps order, so the counters stay in step; a forged or reordered record fails to open and the
caller drops the link. Rekeying is a new handshake (the dialer redials every hour over the
network; a cable link lasts as long as the plug).
