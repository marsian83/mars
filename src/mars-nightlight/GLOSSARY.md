# mars-nightlight

The night light: a small daemon that warms the screen's colour on a schedule, through Hyprland's
colour-transform protocol. mars-core writes its settings and shows its state in Settings.

## Words

**Night Light**:
The screen turning warmer at night, set on Settings > Arrangement, with a schedule, a warmth and
a preview. Defined here in full; mars-shell's glossary links to it.
_Avoid_: blue light filter, night shift, night mode

**Warmth**:
How warm the screen goes, as a colour temperature in kelvin (1000-6500, default 3400). Lower is
warmer.
_Avoid_: strength, intensity, temperature (when meaning the weather)

**Schedule**:
When the light is on: Off, Sunset to Sunrise (warm from sunset until sunrise) or Custom (from
one clock time to another).
_Avoid_: mode (Sunset mode is said in the code, but Schedule is the setting; "Sunset" alone for the choice)

**Edge** (code word):
An instant the schedule turns the light on or off: at most two per local day.
_Avoid_: switch time, trigger

**Ramp**:
The 30 minutes after an edge in which the screen moves gradually to warm or neutral, so nothing
jumps. Sunrise's ramp starts 30 minutes before sunrise.
_Avoid_: fade (the 700 ms fade is the short one for toggles and previews), transition

**Fade**:
The 700 ms change when the light is toggled, previewed, or woken after a ramp.
_Avoid_: ramp (the slow one, 30 min)

**Shade** (code word):
The colour the screen has at a given moment, between neutral and full warmth.
_Avoid_: tint, filter

**Hold**:
A manual on or off that disagrees with the schedule. It ends by itself the next time the
schedule agrees (plus its ramp), so nothing jumps.
_Avoid_: override (the daemon's file is still named so), snooze, pause

**Place** (for the sun):
Where the sun times are computed for: latitude and longitude from settings, else the time zone's
own point. Some zones (UTC, Etc/*) have none, and Sunset then runs the Custom window.
_Avoid_: location, region; the VPN's Place (mars-shell's)

**Preview**:
Showing a warmth now while the slider is dragged; it lasts 2 s after the last preview.
_Avoid_: test, demo
