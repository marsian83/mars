# mars-plymouth

The start-up screens drawn before the disk is open: the splash and the disk passphrase. They
are a Plymouth script theme, white on black, and never use the theme's colours.

## Words

**Splash**:
The Mars mark on black, with the horizon under it once start-up takes longer than 1.2 s.
_Avoid_: boot logo, loading screen

**Mark**:
The Mars logo in white: the cap full, the band below it at 64%.
_Avoid_: logo (in code names), icon

**Horizon**:
The short curved line under the mark. As the loader, a light rises at its left end, glides
across, sets at the right and rests; as the field, it holds still and the dots sit on it.
_Avoid_: progress bar, spinner, arc (the asset is named arc.png, the idea is the horizon)

**Disk passphrase**:
The screen that asks for the passphrase of an encrypted disk: the drive glyph, the label, the
field. It hands on to the splash in place: the dots lift away, the light starts along the
horizon, and the drive glyph crossfades into the mark.
_Avoid_: unlock screen, login, password prompt

**Recovery key**:
The key saved at install, typed in place of the passphrase. The screen shows it as a grid of
64 cells that fill as letters are typed, never the letters.
_Avoid_: backup key, rescue code

**Resolve**:
The end of the splash: the loader finishes its pass and fades, then the mark fades, leaving
black for the greeter to fade in over.
_Avoid_: quit (Plymouth's quit is the moment the theme stops drawing), outro
