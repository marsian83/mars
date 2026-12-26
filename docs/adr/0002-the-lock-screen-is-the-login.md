# The lock screen is the login

A Mars machine boots to the desktop with no login prompt and no greeter:
`mars-session@.service` starts the owner's session on tty1, Hyprland starts locked
(`--locked-cmd`, so it is locked before it reads a key), and the shell's own lock screen takes
that lock over. The password typed there is the first one of the boot.

A greeter would be a second program showing the same screen: it runs before the session, as
its own user, in its own compositor, and cannot read the theme and wallpaper in the home
folder. Mars has one user per machine and one session, so there is nothing for it to choose,
and it would start two compositors where one does.

What this costs: the session and its autostart apps are already running behind the lock, and
the keyring opens when the password is typed at the lock screen, not at login (a fingerprint
leaves it closed until something asks). A session that cannot start hands tty1 back to the
login prompt; a shell that cannot draw the lock leaves the screen black and locked, and the
way in is another terminal (Ctrl+Alt+F2).

The unit is named for the account (`mars-session@NAME`) and does not take systemd's
`display-manager.service` name: systemd refuses that alias for a unit with an account after
the @, and one without it would read the account from a generated file and run as root when
the file is missing. It is skipped while a display manager is enabled.

Status: accepted, 2026-12-03. Changed by 0008, 2026-12-25: a computer can have several people, each
with a session and lock screen of their own. There is still no greeter.
