# accessibility (INTERFACE 3.1i1)

The switches of settings.toml's `[accessibility]`. Reduce motion is one switch for the shell, Hyprland,
the plugins and apps: this module owns the choice, and what reduced means is each part's own business.

The zoom keys are bound by Hyprland alone (`hypr/bindings/zoom.lua`, `tests/hypr-zoom/run`; the steps are
mars-zoom's), so core only keeps the choice and has that file run again. Nothing is done at a start:
Hyprland read the file itself. A core stopped between writing the choice and telling Hyprland leaves the
keys as they were until Hyprland reloads or the switch is set again.

The same sound in both ears is a step of the audio module's output chain (its CONTEXT.md). That module
reads the choice itself, each time it finds PipeWire and when it is told `audio.same_sound`, so a core that starts with
it on finds the chain it left running and doesn't rebuild it.

Reduce transparency is worked out in one place for core, `Settings::windows_in_effect` and
`browser_is_translucent` (`theme/settings_file/transparency.rs`), and once more by each part that reads
settings.toml without core: `hypr/window-choices.lua` (`tests/hypr-glass/run`) and mars-theme. What was
chosen is never rewritten, so turning it off needs nothing put back. The windows and apps modules are told and
read the file again; they turn it off themselves, by asking for `accessibility.set`, when someone picks
something that lets the desktop through. It covers what is Mars's to draw: windows, panels, the bar, menus,
the launch card, Ghostty's own background, and Zen's grounds (a running Zen's window stays see-through until its next start,
so its sheet covers what shows the desktop until then). An app that makes its own window
see-through still is, and so are the shades laid over the whole screen (the pinch, the overview, the switcher, behind a sheet or the file picker).
An opacity in user.lua doesn't undo it: `hyprland.lua` sets Solid's again when everything has loaded. When
Hyprland can't be told, the shell and Ghostty change before the windows do; Hyprland's next load and the next
change in Settings > Windows make up for it, and so does core's next start while it is on.

The flash is one wash on every screen for somebody who doesn't hear (`flashes.rs`). It stands in for a sound that
may be made, not for one that is: an app that plays its own sound, or a burst that makes one sound, still flashes, and
muted speakers change nothing. Whether an app may is notify's to say, in one place (`Center::announce`: Play a Sound
off is no flash). Rings are told by sounds (`sounds.ring`), so their cards and the call's say `flashes: false` or
aren't notifications. 1.1 s between two is far from three a second, where flashing can harm. There is no red to pick.

## Reduce motion

apps.rs sets the two dconf keys apps read. The person's own values, "never set" included, go into
`$XDG_STATE_HOME/mars/apps-before-reduce-motion.json` before either key is touched, and only a value the
person sets later takes the place of one: so a crash, a restart or a reboot can't lose them, and the next
start finishes what was cut short. It lies in the person's own state folder for a dev core too, as the
keys are theirs either way. No note and the switch off means dconf isn't asked at all.

The apps are told beside the commands, always the latest choice, so a slow dconf holds up no reply and
no later set. One that refuses is a line in the journal and not a failed set: the switch, the shell and
Hyprland are changed by then, and so are apps that ask the portal. Apps that read the keys get theirs at
the next set or core's next start. `told` in the note is true only while both keys are ours: putting them
back starts by making it false, so an "on" after an "off" that stopped halfway tells the apps again.
dconf gives up on its service after 25 s, but the service still does what it was asked once it wakes. So
there is no shorter limit here, and while `told` is false both keys are written even if they read right:
the last write is the last choice. A start that can't read settings.toml says off and leaves Hyprland and
the apps as they are.

Hyprland and its plugins read the choice themselves, in `hypr/motion.lua`
(`tests/hypr-motion/run`); core only has that file run again. A start does it too while the switch is
on or the apps' note is still there: a change was cut short, or nothing changes. If Hyprland can't be
reached the verb answers `failed`, the choice stays saved, and asking again or the next login or reload
follows it.
