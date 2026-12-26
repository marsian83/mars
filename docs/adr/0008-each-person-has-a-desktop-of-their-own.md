# Each person has a desktop of their own

A computer can have several people (Settings > Users), and each one's desktop is a session of
its own on a terminal of its own, with its own lock screen. The lock screen lists the others;
picking one brings that person's desktop to the front, still locked, and their password is typed
there. Whoever was there before stays signed in and locked.

There is still no greeter (0002 holds): a person's own lock screen is their login, drawn with
their own wallpaper and theme. What a greeter would add is one more program that sees every
password. Here no password crosses an account: the desktop being left never sees the next
person's, since it is no longer in front when it is typed.

A program can't move the front of the seat to another person's desktop, or start one, on its
own. A root helper does (`/usr/lib/mars/root/desktops`), only for the desktop in front, only
while that one is locked, and only to one that is locked too. So a desktop that isn't in front
is always locked.

What this costs: a second desktop's memory (about 700 MB before any app), and a desktop left
behind keeps running its apps. What acts on the whole computer (sleeping when idle, the lid, the
power mode, the fingerprint reader, a laptop's own keys) follows only the desktop in front.

Whose lock screen the computer starts with is whoever used it last, or a person an administrator
chose. A generator decides it at each boot. Next in line is the account the installer enabled,
then anyone who can sign in, so a removed account never leaves a computer that starts to nothing.
"Used" means signed in to: picking someone and leaving their lock screen changes nothing. A
desktop that can't start gives its place to another person's, at that boot only.

Status: accepted, 2026-12-25. Changes 0002, which had one person and one session per machine.
