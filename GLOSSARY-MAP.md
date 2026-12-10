# Glossaries

- [mars-shell](src/mars-shell/GLOSSARY.md): the desktop shell (core, the bar and its panels,
  launcher, lens, lock screen, notifications, Settings, Files) and the apps on its design system,
  such as the Store and the Calculator. Words for all of Mars (Mars, Update, Feature) are here.
- [mars-camera](src/mars-camera/GLOSSARY.md): every camera, its presets and look, and the camera
  key (Fn+F11); the gate, the indicator and auto framing are planned and marked so.
- [mars-link](src/mars-link/GLOSSARY.md): phones and tablets: pairing, reach, the link, the
  app, and what moves over it (files, clipboard, sound, camera, extend, pointer sharing).
- [mars-inbox](src/mars-inbox/GLOSSARY.md): the Inbox: accounts, views, chats, messages,
  replies, reactions, polls, Status posts and mail.
- [hypr](src/hypr/GLOSSARY.md): the Hyprland plugins: swipe, throw and park, morph, shake,
  pointer glide, the click dent, drag reports, the placeholder card, the caret, window glass
  with all its presets, and the Copilot key.
- [mars-nightlight](src/mars-nightlight/GLOSSARY.md): the Night Light: schedule, warmth, ramps
  and holds.
- [mars-dictate](src/mars-dictate/GLOSSARY.md): hold-to-talk dictation: the pill, units of
  speech, cleanup, the word list, snippets and hearing.
- [mars-undo](src/mars-undo/GLOSSARY.md): taking back a system update: the undo point, tries,
  the check, cut-off updates.
- [mars-iso](src/mars-iso/GLOSSARY.md): building the ISO: build root, bundle, pack and the live
  session.
- [mars-plymouth](src/mars-plymouth/GLOSSARY.md): the start-up screens before the disk opens:
  the splash, the mark, the horizon, the disk passphrase, the recovery key and the resolve.

## How they connect

- mars-shell is the face of the others: its core has a module per project (camera, link,
  inbox, dictate, the night light), and its UI draws their panels, pages and notifications.
  A word shown there is still defined by the project that owns the concept.
- mars-camera takes the phones and tablets mars-link offers as cameras; mars-shell draws its
  Settings > Camera page and its indicator.
- mars-link's drag shelf and Devices panel live in mars-shell; its direct group shares the Wi-Fi
  card with mars-shell's hotspot.
- hypr shares the overview's pinch and the feels with mars-shell, and its window glass is what
  the shell's glass surfaces ask Hyprland for.
- mars-dictate types through hypr's mars-caret input-method program (the caret plugin only
  reports where the caret is) and hears recordings for mars-shell's lyrics.
- mars-inbox is drawn by mars-shell's Inbox panels and window; its accounts, chats and
  notifications reach the shell through the core's inbox module.
- mars-iso's build root is Mars's published packages (the `mars` meta package from [mars]), the
  same packages every machine updates by.
- mars-undo's Notification is a mars-shell notification; it expects the disk layout and boot image
  the installer makes, which mars-iso's build root will carry.
