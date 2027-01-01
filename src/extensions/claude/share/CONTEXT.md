# claude's ui parts

Loaded by the shell from the manifest's `[[ui]]` entries: `ClaudeItem.qml` (the bar item),
`Claude.qml` (the panel) and `ClaudePopup.qml` (the card under the item). They import only
QtQuick and `Mars.Kit` (`tools/extensioncheck.py`), and reach the program through `Extension`:
topics `ext.topic("sessions")`, `ext.topic("summary")`, `ext.topic("remote_control")` and
`ext.topic("usage")`, the card's `ext.topic("popup")`,
commands `ext.call`.

- `Look.qml` holds every number the parts share; a size in the bar is `Kit.tokens.barSized`, so
  it follows the saved text size as the rest of the bar does.
- The item asks for `roomBefore` (Clawd's gap); the bar drops it when the item is first in
  its group.
- The tooltip's step lines refresh only while it shows: the item sets `ext.claude.tooltip`
  shown on hover. A right click jumps to the session at the top.
- `RemotePage.qml` and `UsagePage.qml` are the panel's two subpages. Every word that depends on
  state comes from the program; the pages hold only the fixed ones.
- `RemoteFolder.qml` is a folder's row on the Remote Control page. It opens on its chats: the running ones
  from `sessions`, then the saved ones, asked for as it opens and again when a running one comes or goes.
- The bar item also shows the percentage of the highest limit once the program publishes it (`usage.bar`),
  and a red Clawd while signed out, even with no session.
- The panel never sends `later` on open: the program sees `ext.claude.panel` shown.
- The card only shows while the program publishes `popup`. The program decides when (covered,
  fullscreen, already asking at start); the card draws the rows it names.

## Clawd (Clawd.qml)

The pixel crab. The grid and box (47 x 38) are the mascot's own SVG coordinates. It moves only
by stepping through poses on timers, a frame at a time like pixel art; nothing runs between
steps or while it is off screen. The bar's (`lively` false): a blink every 10-16 s, a leg
shuffle every 6-9 s while working. The panel's: blinks and glances, walks while working, lifts a
claw when a session needs you, snores while sleeping. `hop()` = a session finished, `wave()` =
one asks you. `mode` is one of `quiet`, `working`, `needs`, `sleeping`. Antialiasing is on
although it is pixel art: at scale 1.6 the cell edges fall between device pixels. It paints on a
Canvas, the one painted item the Kit offers.
