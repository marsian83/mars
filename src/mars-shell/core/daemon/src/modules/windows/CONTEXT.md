# windows (INTERFACE 3.1i)

Settings > Windows: the layout (Tiling, Scrolling, Floating), spacing, focus follows the pointer, the mars-press dent, the mars-fling2snap
throw and how far it carries; also the mars-shake switch Settings > Pointer shows, whose choice
stays the `shake-off` state file the plugin's Lua and the `mars-shake` script read. The choices live in settings.toml because Hyprland's Lua reads
them there at each config load (hypr/.config/hypr/window-choices.lua, through
mars-settings.lua's line reader). To apply a change core runs that same file again (`mars_run_again`
in hyprland.lua), so the Lua is the only place that knows a spacing's pixels, a carry's seconds or an
option's name; core knows the choice names, and reads the gaps and the carry back from Hyprland
for the state.

Glass (glass.rs): the numeric keys hold the values in effect, not only a Custom's, so
Custom opens on the numbers of the choice it came from. The presets' numbers, windows' and
panels', live once in `hypr/.config/hypr/glass-presets.toml` (installed as
`$MARS_PREFIX/share/mars/hypr/glass-presets.toml`). Core reads the installed file once at start,
not a copy built in, because core and the hypr files ship in different packages and update apart;
it publishes them as `glass.presets` and `panel_glass.presets` for the UI's samples. A missing or
broken file is logged and every preset reads as Frosted (a copy in glass_presets.rs that a test
holds to the repo's file): the windows keep Mars's usual look and every setting still works, where
refusing glass changes would leave the published numbers with nothing to stand on.
window-choices.lua reads the file beside itself (mars-settings.lua's reader, given the path) only
for a missing key, since Hyprland loads before core at login. The Lua owns what each number does
to Hyprland. App names and icons for classes (`solid_apps`, `windows.open_apps`)
come from `desktop::installed_apps()` (named_app.rs), as Activity's do, and are looked up again when
`apps.installed` changes, as an app installed since names a class that had no name. Without a saved `solid_apps`,
the list is Mars's own, in `hypr/.config/hypr/solid-apps` (installed as
`$MARS_PREFIX/share/mars/hypr/solid-apps`): window-choices.lua reads it beside itself and core
reads it once at start, so the two never disagree and an update's new list reaches everyone who
never edited theirs (core writing the list into settings.toml would freeze it, and Hyprland loads
before core at login). The always-solid apps are
one named window rule: windows.lua declares "mars-always-solid" once with its opacity effect, and
window-choices.lua re-declares it with only name, match and `enabled`. Hyprland 0.57 appends the
effects of a named rule on every re-declaration (position and object are kept, `enabled` toggles
it, the match is replaced), so adding the effect there would grow the rule at each change. The
declaration sits last in windows.lua because a named rule keeps its first place and later rules win
over earlier ones (the zen and steam rules would otherwise undo it). `windows.open_apps` offers only
classes `windows.set` would take, and answers `full` with no apps once the list is at its cap.
Ghostty keeps its text solid (terminal_glass.rs): core writes the focused number (1 when
it is always solid) into `theme/ghostty-glass` and sends SIGUSR2 when the text changes, before the
Lua runs, and window-choices.lua fades only an unfocused Ghostty, by others/focused, in
`mars-terminal-glass` (an opacity effect added again wins over the earlier ones).
Reduce transparency (accessibility/CONTEXT.md) makes both glasses Solid without touching their keys:
`chosen` is the file's, `in_effect` what is published and what the terminal follows. A change is always
worked out from `chosen`, so a slider or Follow windows goes on from the person's own numbers. The panels'
edge is caught up from `chosen` too, as the Lua uses none while Solid.
Panel glass (panel_look.rs, Settings > Bar & Panels): `panel_glass` is "clear" by default. Core
writes the numbers in effect to the `panel_*` keys with each choice, and while following whenever a
`windows.set` leaves them different from what following gives, so window-choices.lua only reads
them. A missing key reads as the chosen preset's number (Clear's for Custom or an unknown
choice), or as the windows' own while `panel_glass` is "follow", in both core and the Lua; a
missing windows' key reads as the chosen `glass` preset's (Frosted's for Custom or an unknown
choice). Panels have no blur of their own: they use the windows', or Frosted's while the windows have none
and the panels show glass (the Lua's rule, published as `panel_glass.blur` for pictures of the desktop). The shell's glass ground (`ground`, `others_ground`,
`panel_glass.ground`) is derived here once, from the opacity, never in QML: below Frosted it falls
fast to a floor of 10 with the mars-glass lens (it darkens what is behind) and 45 without it,
where a light ground over little blur can't be read; a panel ground under the floor reads at it.
Loaded plugins and `lens_draws` (mars-glass's status `drawing`: hooks in, which stay out while no
option is on or hooking failed) come from the `hypr.plugins` registry, followed and published again
on each change; windows publishes nothing before its first value, so the floor never starts wrong. A glass change
from `windows.set` publishes with the old value until the plugin's `marsstatus` line is read.
Gaps and carry are read on each publish and on `windows.hyprland_reloaded` (internal; the hypr
module tells it on `configreloaded` or reconnect). Per-frame fallbacks (a colour-managed draw goes
plain) are out of the registry's reach. Whenever mars-glass's loaded state is first known or
changes (Hyprland may list it only after its own reload), core catches up a settings file whose
`panel_edge` is missing or out of step with the panels' ground in effect,
in the file in effect only, so a trial's ground never reaches the saved file.
Layout (layout.rs): Tiling, Scrolling or Floating and the one option each has. Hyprland
has no floating layout, so Floating is dwindle under the named rule `mars-floating-layout` (float),
declared and toggled the way `mars-always-solid` is, with `mars-no-maximize` off so apps may
maximize; the mars-float plugin places those windows (its `workspaces` option, `*` or empty), and
`float_installed` says it is loaded.
Not part of `hypr`: that module reads Hyprland, this one keeps saved choices.
