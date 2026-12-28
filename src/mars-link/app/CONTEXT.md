# The Android app, as laptops carry it

`mars-link.apk` and `mars-link.apk.version` are the app every laptop serves on its setup network
and pushes to linked phones and tablets (`../daemon/src/setup/CONTEXT.md` and
`../daemon/src/files/CONTEXT.md`, "Updating the app"). Both are committed, so a laptop without the Android SDK gets the
app by `git pull`; `../install.sh` copies them to `$XDG_DATA_HOME/mars/link/`.

## Making a new one

`build.sh` (only on the laptop with the app's source and the SDK) runs `assembleRelease` in
`${MARS_LINK_APP:-~/dev/mars/mars-link}` with the SDK at `${MARS_LINK_SDK:-~/Android/Sdk}` (not
`ANDROID_HOME`: it may point at an SDK whose licences aren't accepted) and
writes the two files here: the APK, and
`versionCode=`, `versionName=`, `sha256=` lines. Commit both together. The release APK is about
6 MB (R8 with narrow keep rules: `@LoadablePlugin` classes and `LinkCore`'s natives).

## The app's identity

- Application id `com.marslinux.link`, label "mars-link". The Gradle `namespace` and the Kotlin root package
  are the same name. Package-keyed spots follow the id
  (`${applicationId}.fileprovider`, `BuildConfig.APPLICATION_ID`, `context.packageName`).
- Phones get the release build only. The debug build is `com.marslinux.link.debug`, signed with
  the SDK's own debug key, for adb work on a test device; it is never served or
  pushed, and it can't update or be updated by the release build.
- Signed with the mars-link release key, which lives outside every repo:
  `${XDG_CONFIG_HOME:-~/.config}/mars-link/signing/release.jks` (PKCS12, alias `mars-link`,
  EC P-256) and `release.pass` beside it (the store and key password), folder 0700, files 0600.
  Gradle looks there, or in the folder named by the Gradle property `marsLink.signing` or
  `MARS_LINK_SIGNING`; without the key a release build stops with a message, never falling back
  to the debug key. Android only installs an update signed by the same key: losing it means
  every phone reinstalls by hand and pairs again. Back it up.

## Versions

- `versionName` comes from `version.properties` in the app's repo (starts at 0.1.0); bump it by
  hand for changes people notice.
- `versionCode` is the minutes since 2026-01-01 00:00 UTC at the moment the release build is
  configured, so every build is higher than the last, two laptops building minutes apart never
  collide in practice, and an Int holds it for about 4000 years. Debug builds stay at 1.
- The daemon only ever pushes a higher versionCode than the device reports; Android refuses a
  lower one anyway.

## On the phone (`backends/mars/AppUpdates.kt`)

- The app sends its versionCode as `appVersion` in `mars.capabilities` on every link.
- An offer with `app` never goes to Downloads: `AppUpdates` takes it into
  `files/update/<versionCode>-<sha256>.apk` (refused when not newer than the app and any update
  already waiting, or without room for it plus 64 MiB), checks the SHA-256 when it ends, and
  keeps the newest. Leftovers are checked again when the app starts.
- It installs only while the screen is off and no file transfer runs (checked on screen off,
  when an update arrives, and when a transfer ends), so an update never drops a link in use:
  a PackageInstaller session with `USER_ACTION_NOT_REQUIRED`, `INSTALL_REASON_USER` and
  `PACKAGE_SOURCE_OTHER`. The app restarts itself after (`MY_PACKAGE_REPLACED`).
- Android skips the confirm step (12+) only when all hold: "Install unknown apps" is allowed
  for mars-link, the manifest declares `UPDATE_PACKAGES_WITHOUT_USER_ACTION`, the app updates
  itself, and the new APK targets a recent enough SDK (on Android 17 it must target 35 or more;
  the bar rises each year, the app targets 37). Otherwise Android answers
  `STATUS_PENDING_USER_ACTION` and the app posts a silent "Update ready" notification that opens
  the confirm screen; it never opens UI on its own. A declined confirm isn't asked again until
  the app restarts; a failed install drops that APK.
- Settings › "Check for updates" (`AppUpdates.check`, state in `AppUpdates.checked`): sends
  `mars.update.check` to every linked laptop and waits 10 s for `mars.update.latest`; newer →
  "Downloading", else "Up to date", no answer → "The laptop didn't answer" (a laptop not yet on
  this daemon). After a check the update installs with the screen on (still not during a file
  transfer), and when Android wants a confirm it opens the confirm screen instead of the
  notification. An update already waiting installs at once.
- "Install unknown apps": the last of the pairing flow's asks (after background use) opens
  Settings for it when it isn't allowed, the welcome screen lists it, and Settings shows an
  "Allow updates from the laptop" row until it is.

## Speaker and microphone (`backends/mars/sound/`)

The laptop uses this device's speaker and microphone (`../audio/CONTEXT.md` is the contract).
The app lists `mars.audio.speaker` and `mars.audio.microphone` in `incomingCapabilities` and
`mars.audio.state` in `outgoingCapabilities`, and sends `mars.audio.state` on every change and
when a link opens (`Sound.kt`; one worker thread owns the state).

### Speaker

- `Sound.start` runs one thread on `LinkCore.nextAudio()` (`Speaker.onRecord`). A new `stream`
  id gets a fresh `OpusDecoder`: MediaCodec `audio/opus`, 48 kHz stereo, CSD-0 an OpusHead with
  pre-skip 0, CSD-1 codec delay 0, CSD-2 seek pre-roll 80 ms (LE u64 ns), async callbacks on its
  own thread. The packet's play-at (device ns) rides the codec as `presentationTimeUs`
  (play-at / 1000), so each decoded block comes back with its time. Blocks already over
  (`play-at + length < now`) are dropped when they come out.
- `SpeakerOutput` is the playback thread (priority URGENT_AUDIO). It starts with the first packet and ends after
  3 s with no packet: the track, the decoder and the Wi-Fi lock are released and the state is
  `idle`. `AudioTrack`: USAGE_MEDIA, CONTENT_TYPE_MUSIC, PERFORMANCE_MODE_LOW_LATENCY, 48 kHz,
  stereo, 16-bit, stream mode, no audio focus request. Buffer 960 frames (20 ms), grown by
  240 frames per underrun up to 3840. Writes are 240 frames (5 ms), blocking. AudioTrack, not
  AAudio: the Kotlin side has no AAudio API, and a LOW_LATENCY AudioTrack takes the same fast
  mixer / MMAP path on the devices that have one.
- `SpeakerSync` (pure, unit-tested in `SpeakerSyncTest`) decides what the next written frame is.
  `AudioTrack.getTimestamp()` (frame position + CLOCK_MONOTONIC ns) gives the time the next
  written frame will be heard: `stamp.ns + (written - stamp.frames) / 48000`. The error is that
  minus the play-at of the input sample the resampler would write next (`+` = would be heard
  late). Input blocks sit in a 64k-frame ring, each with an anchor (ring index, play-at).
  - A first block, a starved ring, or a block whose play-at is more than 2 ms off the end of the
    one before (a lost packet, a clock step) sets "realigning": silence is written (error < 0)
    or input is skipped (error > 0) by exactly the error, until |error| < 1 ms. Gaps and quiet
    become silence by placement; late audio is cut, never queued.
  - Three consecutive 5 ms chunks with |error| > 20 ms realign the same way.
  - Otherwise a cubic (Catmull-Rom) resampler consumes `1 + r` input frames per output frame.
    `r` = median of the last 32 chunk errors (160 ms) / 2 s, dead band 0.2 ms, clamped to
    +/- 0.1 %, smoothed 5 % per chunk. A steady hardware-clock difference of 150 ppm settles
    below 1 ms (test).
- `outputLatencyMs` is the time from writing a frame to hearing it (`heard - now`, smoothed
  2 %), sent when it moves by 3 ms or more. It includes the AudioTrack buffer and the HAL
  but not the speaker, the DAC, or a Bluetooth route (a Bluetooth sink's timestamps are not
  trusted).
- `nextAudio` carries no device: the name shown for "playing sound from" is the laptop that last
  linked, last asked for the microphone, or the first linked one.
- On Android 17 (SDK 37) with target 37 a background app's playback is silenced; `speakerMayPlay`
  treats a missing while-in-use as "allow" (below) from SDK 37 up and drops the records until it
  is granted.

### Microphone

- `{"on": true}` (`MicrophoneCapture`): `AudioRecord` VOICE_COMMUNICATION (the device's echo
  canceller and noise suppression apply when the same device plays), 48 kHz mono 16-bit, 20 ms
  reads; a MediaCodec `audio/opus` encoder at 64 kb/s, async output; codec-config buffers are
  skipped; every output buffer is one microphone record, `stream` new per start, `sequence`
  from 0, sent with `LinkCore.sendRecord` (a full lane drops it). `{"on": false}`, the link
  ending, or an error closes both at once.
- An `AudioRecordingCallback` watches this recording: silenced by another app = state `busy`.
- No RECORD_AUDIO = `denied` (the permission is asked in the pairing flow, after notifications;
  the welcome list names it). Opening the app after granting it makes the next request work.

### Getting while-in-use (WIU)

Android gives a foreground service microphone access (11+) and, on 17, background playback only
when the service has while-in-use capability, which comes from being (re)started while an
activity of the app is visible. The service the boot receiver starts has none.

- `SoundAccess.watchActivities` (in `LinkApp.onCreate`): every activity resume calls
  `BackgroundService.startWhileVisible` (a `startForegroundService` on the running service) and,
  when that worked, sets `hasWhileInUse` (a process-local flag; a new process starts without).
- `BackgroundService.refreshForeground` calls `startForeground` with `connectedDevice`, plus
  `microphone` once `hasWhileInUse` and RECORD_AUDIO are both true. It runs in `onStartCommand`
  and before a capture starts. Never `stopForeground`: the capability lives as long as the
  service record. A `SecurityException` means there was no WIU: the flag is cleared and the
  service stays `connectedDevice`.
- No WIU when the laptop asks (microphone, or speaker audio on SDK 37+): a heads-up notification
  on the `sound` channel, "<laptop> wants to use the microphone" or "<laptop> wants to play
  sound here", with an Allow action (also the tap target) that opens `AllowSoundActivity`, a
  transparent trampoline. Its resume calls `startWhileVisible` and finishes at once. State is
  `allow` meanwhile; when WIU arrives (`Sound.accessChanged`) a waiting microphone request starts
  by itself and a waiting speaker goes back to `idle` so the next record plays. The ask times
  out after 2 minutes and a speaker ask repeats at most every 2 minutes.
- Manifest: `FOREGROUND_SERVICE_MICROPHONE`, `RECORD_AUDIO`, service type
  `connectedDevice|microphone`. A boot-started service never has the microphone type (Android 15
  refuses it from BOOT_COMPLETED).

### While active

- The ongoing notification's text is "Playing sound from <laptop>" or "<laptop> is using the
  microphone" (expanded text keeps the link line). Not shown while a laptop-music media
  notification replaces it.
- `SoundLock`: a `WifiManager` lock held while playing or recording, `WIFI_MODE_FULL_LOW_LATENCY`
  where `isLowLatencyModeSupported`, else `WIFI_MODE_FULL_HIGH_PERF`. Per the framework's docs
  low-latency mode only takes effect while the app is in the foreground with the screen on;
  with the screen off it behaves like a normal lock (not measured here).
- Audio content is never logged.

## Camera (`backends/mars/camera/`)

The laptop uses this device as its webcam; the packets and the kind-4 record are in
`../camera/CONTEXT.md`, "Contract". `Camera.kt` owns the state (one worker thread, like
`Sound.kt`) and sends `mars.camera.state` on link and on every change; `CameraFlow.kt` is the
pure state machine, `CameraCapture.kt` runs Camera2 straight into the H.264 encoder's input
surface, `FrameGate.kt` drops frames, `CameraChoice.kt` picks size, rate and rotation.
- The camera runs only between `mars.camera.start` and `stop` (from the laptop that started
  it) and is released on link loss. Wi-Fi lock and a partial wake lock only while open.
- While-in-use access: the microphone's Allow trampoline (`SoundAccess.Kind.Camera`); the
  foreground service adds the `camera` type only with while-in-use and CAMERA granted.
- Encoder: CBR (VBR when unsupported) 6 Mb/s on Wi-Fi, 12 on the cable (checked at start),
  keyframe every 2 s, priority 0, latency 1, no B-frames, SPS/PPS before every keyframe.
  Rotation goes in the record (clockwise to upright); the device never turns the picture.
- Drops: a full live lane, or 45 frames beyond the last ack (only once acks arrive), drops
  until the next keyframe and asks the encoder for one (at most every 15 frames).
- Another app taking the camera or an error gives `busy` (policy gives `denied`); while busy
  and still wanted it watches for the camera to free up and reopens.

## The device's face (`backends/mars/Face.kt`)

Laptops draw a linked device in its home-screen wallpaper's colours, never its picture.
- Colours: `WallpaperManager.getWallpaperColors(FLAG_SYSTEM)` needs no permission and works for
  live wallpapers. `OnColorsChangedListener` (registered while the provider runs) is the only
  change signal: `ACTION_WALLPAPER_CHANGED` isn't delivered to manifest receivers.
- Some phones answer null (seen on a Galaxy S26 Ultra, Android 17); the device then sends its
  system palette, `system_accent1_500`, `accent2_500` and `accent3_300` (Android 12+), which the
  system derives from the wallpaper and any app may read.
- No picture: since Android 14 reading the wallpaper image needs All files access or a system
  permission (checked in `WallpaperManagerService`, Android 16 and One UI 8.5), and the person
  chose no extra permission and no re-picking a photo after every wallpaper change.
- Packet: `mars.face` (device → laptop, on every link and colour change):
  `{"colours": ["#rrggbb", ...up to 3]}`.

## Device info (`backends/mars/info/`)

Battery, storage and model for the laptop: `info/CONTEXT.md`.

## Notifications on the laptop (`backends/mars/notify/`)

The device's notifications show on linked laptops with their actions and reply; the packets and
the laptop's side are in `../daemon/src/notifications/CONTEXT.md`. A laptop gets them only when
its `mars.capabilities` answer lists `mars.notification` (`LaptopNotifications.laptopAnswered`).
- `NotificationsListener` is a `NotificationListenerService`: "Notification access", granted in
  Android's own list. A sideloaded app may find it greyed out as a restricted setting until App
  info › ⋮ › "Allow restricted settings"; the app can't tell, so Settings shows both rows while
  access is missing. On by default (the listener still runs only once access is granted):
  Settings › "Notifications on the laptop" has the switch and one switch per app that has
  posted (`NotifyChoices`, kept with labels in preferences).
- Bound only while the switch is on and a laptop that takes notifications is linked
  (`requestRebind`; `requestUnbind` 30 s after the last one left). Android binds it again when
  the app's process restarts while still listing it as unbound, and then ignores an unbind;
  `NotificationsListener.stop` asks for a rebind first, which puts that right. Off, or access taken away,
  clears every laptop with an empty `active`, also one that links later.
- A link replaced while the laptop stayed linked (`linkReplaced`) may have lost packets, so
  everything goes again, the capabilities too (a lost introduction left the laptop with no notes
  and no calling); so does a send the link refused, 5 s later. The newest 40 notes go,
  oldest first, after the `active` that lists them. One posted over a minute ago goes silent, so
  the laptop files it without a toast; a newer one keeps its own `silent`, since the first send
  may be the one that was lost (`NotifyRules.isNews`).
- What travels (`NotifyRules`, pure, `NotifyRulesTest`): not our own, not ongoing or a
  foreground service, not a group summary, not media, importance LOW or above (MIN/NONE stay),
  some words. Apps the laptop's Inbox already shows start off: `NotifyRules.INBOX_COVERED`, the
  one list. `VISIBILITY_SECRET` (the notification's or the channel's override) sends only the app
  and "New notification", no actions.
- Actions: the first non-contextual action with a free-form `RemoteInput` is the reply; up to 3
  others become buttons, never contextual (suggested) ones. One whose PendingIntent opens an
  activity (known from Android 12) is left out on 12 and 13 and from 14 travels in `screens`,
  apart from `actions`, so a laptop that doesn't know the list shows what it did before. The
  action id is its index and travels with its label (`NotifyRules.label`, cut as the laptop
  cuts it); when pressed, the live notification's action
  at that index is used if its label still matches, else the first with that label, else nothing
  (`NotifyRules.matching`). A reply fills the RemoteInput (source free-form) and sends the
  PendingIntent; the laptop hears `.replied` (with `error` when the send throws). Actions and
  replies are sent through one helper that, from Android 14, allows the PendingIntent to start
  its activity from the background. An update whose MessagingStyle ends with the user's own
  message (the reply echoed into the conversation) is remembered but not sent, nor with a resend.
- A pressed `screens` button is read, never opened: its PendingIntent is sent with
  `MODE_BACKGROUND_ACTIVITY_START_DENIED` and an `OnFinished`, which Android hands the Intent
  that was sent, whoever the sender is (`PendingIntentRecord.sendInner`). An `ACTION_VIEW` of an
  http or https address (by `OpenLink.host`'s rule) or of a `geo:` or `google.navigation:` link
  (`NotifyRules.laptopLink`) goes back as `.pressed {key, action, url}`, as it was read: the
  laptop opens the web address, and turns the map link into a web map of its choosing. Anything
  else goes back without `url`.
  Tried on Android 16 (SM-X820) with a listener app in the background: 40 reads of 40 gave the
  whole link and no screen opened, also for links Chrome and Maps would have taken.
  - Sending with `MODE_BACKGROUND_ACTIVITY_START_ALLOWED` opens nothing either while this app is
    in the background (`BAL_BLOCK`): a listener has no leave to open screens. So a screen inside
    an app can't be opened from the laptop, and the laptop says to continue on the device.
  - A click on the note itself is the action `tap`: the notification's `contentIntent`, read the
    same way. It is offered (`opens`) only from Android 14 and only when that opens an activity:
    one that runs the app's own code would run it. Never for a secret notification.
  - An app built for Android 13 or older that is on screen itself still opens the link on the
    device as well: its own leave counts whatever the sender asks.
  - **Open notifications here** (Settings, per laptop, Android 14 and later, off by default): a
    companion association lets the app open screens from the background (tried on Android 16,
    SM-X820: blocked without one, opened with one; drawing over other apps was not needed for
    this, and an association made by the app itself, `setSelfManaged`, is for system apps only).
    Turning it on sends `mars.marker.show` (the laptop advertises its marker for 2 minutes,
    whether or not the device is linked over the network) and asks Android once, filtered on that
    laptop's presence id, so the prompt finds it without Bluetooth pairing or the laptop being
    discoverable; and on its address once bonded (`BluetoothHid.bondedAddress`): while the
    pointer's LE link to the laptop is up, the prompt's scan never sees the marker. Offered only to a laptop that lists `mars.marker.show`, which also means it
    reads the answers below. A screen read with no laptop link is then sent again, allowed to
    start, while the device is awake and unlocked: `.pressed {opened: true}`; locked or asleep,
    nothing opens: `{locked: true}`. A `FLAG_ONE_SHOT` one, spent by the read, gets the plain
    answer. Turning it off for the last laptop, or forgetting that laptop, ends the
    association; the permission is the app's, not one laptop's, so the per-laptop switch is ours.
  - A `FLAG_ONE_SHOT` PendingIntent is spent by the read; that button, or
    a tap on that notification, is dead on the device after.
- `silent`: importance LOW, an update with `FLAG_ONLY_ALERT_ONCE`, or the batch a link opens
  with (also sent again when the laptop asks with `.resend`, after its notification server
  restarted). Each key's last content is remembered, so an unchanged repost sends nothing.
- Icons: the app's launcher icon at 96 px, PNG, hashed like the face's picture (`ShortHash`),
  sent only when a laptop asks; an ask it can't serve is answered with no `png`. Labels and
  icons need package visibility: the manifest's `<queries>` for launcher apps (no
  `QUERY_ALL_PACKAGES`); an app without a launcher shows its package name and no icon.
- One worker thread owns the state; contents are never logged.

## Calls on the laptop (`backends/mars/call/`)

Showing, answering and placing phone calls from the laptop: `calls/CONTEXT.md`.

## Ringing (`backends/mars/ring/`)

- `mars.ring {ring: true}` plays the phone's ringtone (the alarm tone when it has none) on the
  alarm stream at full volume, looped, with vibration, and shows a notification with Stop.
  `false`, Stop, swiping the notification away or `LONGEST_RING_MS` (1 min) ends it and puts
  the alarm volume back. The alarm stream is what sounds on silent; Do Not Disturb set to block
  alarms keeps it quiet.
- The app answers with `mars.ring.state {ringing}`, again whenever that changes, and again when
  a laptop that asked announces itself anew while the phone still rings.

## Links and text from the laptop (`backends/mars/OpenLink.kt`)

- `mars.url.open {url}`: Android 10+ blocks activity starts from the background, so the app posts a
  heads-up notification "Open link from <laptop>" (channel "Links from laptops") with the host;
  tapping opens the link in its default app. Only http/https with a host, at most 8 KiB
  (`OpenLinkTest`); anything else is dropped.
- `mars.text` (the laptop's `SendText`) goes on the clipboard with a toast "Copied from <laptop>";
  ordinary clipboard sync stays silent (below).

## Clipboard (`backends/mars/clipboard/`)

The contract is `../daemon/CONTEXT.md`, "Clipboard". The app talks to a laptop only once that laptop's
`mars.capabilities` lists `mars.clipboard` (`ClipSync.capabilitiesTold`). Settings has a per-laptop
"Clipboard" switch (on by default); switching it tells that laptop its capabilities again, with or
without `mars.clipboard`, so neither side sends what the other drops. What the person
sends on purpose ("Send clipboard", share sheet text, the laptop's `SendText`) always goes; share
sheet text first checks the laptop speaks `mars.clipboard` ("can't take copies yet").
- `ClipSync` (one worker thread owns the state): the last copy's key (`text:` / `picture:` +
  SHA-256), when it was made, and the copy itself. Key and time persist in SharedPreferences, so a
  restart still knows what is newer; the copy itself is not kept, so nothing goes out on a link
  open until the next copy. A copy with the known key is never sent again, so what the laptop just
  set doesn't go back; the link-open rule is the daemon's (newer only). Copies to and from all
  linked laptops; nothing is relayed between laptops. Contents never logged.
- Pictures (`ClipPictures`, `ClipStore`): sent and received as clipboard file transfers (one
  file, `clipboard` on the offer, at most 16 MiB, `image/*`), kept off Downloads and the transfer
  notifications: `FileTransfers` hands every notice to `ClipPictures.took` first, which knows a
  sent transfer before any of its notices are looked at. Copies live in `cache/clipboard/` (the
  newest 4 kept, so a clipboard history's older pictures still paste) and go on the clipboard
  through `${applicationId}.fileprovider`.
- Reading: Android 10+ lets only the focused app read the clipboard. So the person sends by hand:
  "Send clipboard" on the ongoing notification, the quick settings tile and the home screen (`SendClipboardActivity` reads while focused).
- No accessibility service: it was the only way to notice a copy in the background, but declaring
  one gets a downloaded APK blocked by Play Protect and a store review refused.

## Finding the laptop's group

- `Presence` scans (LOW_POWER, filtered, a PendingIntent to `LaptopSeenReceiver`) for the
  presence id of every laptop with no network link that has a group or no link at all. On a
  sighting (once per 10 s) it joins the group, and opens a Bluetooth link to the device sighted
  when there is no link (`BluetoothChannel.link`). A failure comes back on the same intent as `EXTRA_ERROR_CODE`: the scan is started again
  30 s later, doubling to 10 min until the next sighting. It is also started again after a failed
  join, when Bluetooth comes back on, and on screen-on when it is older than 5 min.
- `Nearby` doesn't wait for a sighting: while the phone holds a Bluetooth connection to a laptop
  its scan may never see that laptop's marker (seen for two hours on Android 17 with a classic
  connection up, and with the pointer's LE link up). The laptop's Bluetooth address (from
  `mars.bluetooth`'s greeting, kept in preferences so a restarted app has it) is enough to open
  the channel: `BluetoothChannel.link` straight to that address for a laptop with no link, and
  `Core.nearby`, the core's one round now (the same call the laptop makes; how often a round
  goes out is the core's rule, one per 2 minutes, and `NearbyPace` paces only the channel).
  When (`NearbyPace`, pure, `NearbyPaceTest`): a Bluetooth connection to that address coming up (ACL connected,
  either transport); a network joined (behind a one-way router the laptop hears nothing of it
  otherwise); a link just lost (2, 8 and 20 s later under a 30 s wake lock, since a
  restarted laptop is back within seconds and a sleeping phone's timers don't run); the app
  starting (once); and the screen coming on, by the sign there is of the laptop: a Bluetooth
  connection to that address up, once a minute; else the phone on the Wi-Fi it was on when that
  laptop was last linked (`NetworkPlace.wifi`, kept per laptop), every 5 minutes; else nothing, so
  a phone away from the laptop does no work. The second sign is there because connections are
  known only from ACL broadcasts and the GATT list: Android has no call that says a classic
  connection is up, so an app restarted while one is up (every app update) doesn't know of it.
  A laptop whose address was never told is left to `Presence`.
- `ScanGate` (`ScanBudget`, pure, `ScanBudgetTest`): Android refuses a 5th scan start inside 30 s
  per app (SCAN_FAILED_SCANNING_TOO_FREQUENTLY), and an app that never looks at the error keeps a
  dead scan forever. Every scan start goes through the gate: at most 4 per 30 s, and
  `BluetoothHid`'s bonding scan only while 2 are left for `Presence`; a refused start is retried
  when the window allows.
- `DirectGroup.join` asks Android for the real group first (`requestGroupInfo`), so a stale
  "connected" never blocks a join. `Rejoin` (pure, `RejoinTest`): in the laptop's group with no
  link for 30 s, the app leaves the group and joins again, then 60 s, 120 s, ... up to 8 min
  apart while it lasts; outside the group it stops after 3 tries (sightings take over). A link
  starts it over.
- Look again (home screen: tapping an unlinked laptop's picture, or the round ↻ button on its
  row when there are several; `ui/link/LookAgain.kt`): `Reach.lookNow` asks the core to
  `lookNow` (announce at once), restarts the marker scan in low-latency mode for 20 s
  (`Reach.LOOK_MS`, then back to low power), clears the join wait and the scan backoff, resets
  `Rejoin` and leaves and joins that laptop's group (not while the phone's hotspot is on), and
  reopens the cable. The screen says "Looking…" until the laptop links or 20 s pass, then "Not
  found" until it links or the next look. The laptop has the same control (`LookNow`).
- `LinkLog`: a 200-line ring (in memory and `files/link.log`) of group changes with their
  reasons, join failures, scan starts and failures, marker sightings (one a minute), link changes
  and process starts. On every link the new lines go to the laptop as `mars.debug.log`
  `{lines: [...]}`; after a restart the saved lines count as new. Only the laptop's own group is
  named; any other is "another group", and no network or address is ever written.

## Pairing and links over Bluetooth (`backends/mars/BluetoothChannel.kt`)

When Wi-Fi can't reach the laptop (a guest network, a router that blocks the way), pairing goes
over Bluetooth LE. `readCode` gives the laptop's `presence` id, the core's `bluetoothChannel` op the
L2CAP PSM; the laptop advertises the presence id, connectable, and listens on that PSM.
- `LaptopPairing.pairWith` runs `BluetoothChannel.carryJoin` beside the blocking `join` and
  cancels it when `join` returns; the result never waits for it. It scans once (LOW_LATENCY, a
  `ScanCallback`, filtered on the presence id, through `ScanGate`) for as long as the core's
  `joinReaching` says the join still looks (polled every 0.5 s; never true within 2 s means Wi-Fi
  already reached the laptop), so the core alone owns the deadline; and only while
  `joinReaching` is true opens `createInsecureL2capChannel(psm)` and hands it over with
  `offerJoinCarrier {fd}` (the core closes an fd it doesn't take). No BLUETOOTH_SCAN/CONNECT or
  Bluetooth off: skipped.
- `BluetoothChannel.link` opens a fresh channel to a device (scanning first if none is given)
  and calls `openBluetooth {fd, laptop}`, in the background, one at a time per laptop; failures
  only go to `LinkLog` ("bluetooth") and the next sighting or `Nearby` tries again. A `join`
  answer with an empty `address` paired over Bluetooth and links at once to the device found; after that the
  sightings above open it (after a restart, or when Wi-Fi drops).
- The core can't use a `BluetoothSocket`, so the app bridges it: `createSocketPair()`, one end
  detached and handed over, two pump threads (16 KiB, flush per write) copy between the socket
  and the other end. Either side ending shuts the pair down and closes the socket, so the other
  pump and the core both see the end.
- A row with `via: "bluetooth"` is linked but not on the network: Presence keeps scanning for
  it, `Rejoin` keeps trying the group, and the screens say "over Bluetooth".

## The network it is on (`backends/mars/NetworkPlace.kt`)

Every network change goes to the core through `Core.networksChanged()` (the provider's network
callback, the group coming or going, joining a group while pairing), never a bare
`networksChanged` request. A network joined goes through `Core.lookNow` instead, with
`Nearby.joinedNetwork` beside it: joined is when its IPv4 address and route arrive
(`onLinkPropertiesChanged`; `onAvailable` can come before them, and a look then finds no
network; the Bluetooth try waits 2 s, so a join that links over Wi-Fi never opens one), and the same network left and rejoined counts again. Addresses are
compared as text: a `LinkAddress` also holds its lease times, so a renewal would look like a join. It names the Wi-Fi network the device is on as `"<subnet> via
<gateway>"` (the first Wi-Fi network's IPv4 address and default route, else the active one), so
the core can remember the laptop's subnets per network and reach the laptop from a guest network
(`../core/CONTEXT.md`, "Other subnets"). Only `ACCESS_NETWORK_STATE`; no SSID or BSSID, which
would need location.
