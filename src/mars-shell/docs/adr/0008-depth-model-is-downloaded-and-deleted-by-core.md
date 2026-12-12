# The depth model is downloaded and deleted by core, not installed by a package

The model lives in `$XDG_STATE_HOME/mars/models/`. With Depth effects on and the model
missing, core downloads it from a pinned URL and checks its sha256. The ISO carries the same file
in its state seed and the installer copies it into the new account's home, so first boot needs
no internet. Once the feature has been off for 24 hours,
a mars-cleanup job deletes the model.

A package installing to `/usr/share` was agreed first, then dropped. Deleting a package's file
needs root, so deleting the model after a day off would mean a password prompt. A downloader
is needed anyway, for turning the feature back on and for machines that only `git pull`.
