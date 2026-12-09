-- multimedia keys for volume and LCD brightness, with mars-osd's pop-up (it shows on
-- the focused monitor by itself). key(ID, KEYS, ...): KEYS is one combo or a list of them.
mars_bind_group("Media keys")

local function key(id, keys, desc, demo, cmd, opts)
    opts = opts or { repeating = true, locked = true }
    opts.id = id
    opts.description = desc
    opts.demo = demo
    hl.bind(keys, hl.dsp.exec_cmd(cmd), opts)
end

key("media.mute", "XF86AudioMute", "Mute", "osd-mute", "mars-osd volume mute")
key("media.mic-mute", "XF86AudioMicMute", "Mute microphone", "osd-mic", "mars-osd mic mute")

key("media.volume-up", "XF86AudioRaiseVolume", "Volume up", "osd-volume-up", "mars-osd volume up")
key("media.volume-down", "XF86AudioLowerVolume", "Volume down", "osd-volume-down", "mars-osd volume down")
key("media.volume-up-fine", "ALT + XF86AudioRaiseVolume", "Volume up precise", "osd-volume-up", "mars-osd volume +1")
key("media.volume-down-fine", "ALT + XF86AudioLowerVolume", "Volume down precise", "osd-volume-down", "mars-osd volume -1")

key("media.brightness-up", "XF86MonBrightnessUp", "Brightness up", "osd-brightness-up", "mars-osd brightness up")
key("media.brightness-down", "XF86MonBrightnessDown", "Brightness down", "osd-brightness-down", "mars-osd brightness down")
key("media.brightness-up-fine", "ALT + XF86MonBrightnessUp", "Brightness up precise", "osd-brightness-up", "mars-osd brightness +1")
key("media.brightness-down-fine", "ALT + XF86MonBrightnessDown", "Brightness down precise", "osd-brightness-down", "mars-osd brightness -1")

-- Keyboard backlight keys. A driver that steps the light itself sends no key for it; one
-- that sends these leaves the stepping to the desktop.
-- The Galaxy Book's own hotkey steps twice per press: mars-kbd-backlight-hotkey.service.
-- Fn+F11 (camera) and Fn+F12 (Fn lock) are ACPI-only there too: mars-fn-keys.service.
key("media.keyboard-light-up", "XF86KbdBrightnessUp", "Keyboard light up", "", "mars-osd kbd up")
key("media.keyboard-light-down", "XF86KbdBrightnessDown", "Keyboard light down", "", "mars-osd kbd down")
-- The one-key kind steps through every level, off after the brightest, as the Galaxy Book's.
key("media.keyboard-light", "XF86KbdLightOnOff", "Keyboard light", "", "mars-osd kbd cycle", { locked = true })

-- Touchpad keys. Keyboards that send the key as a chord hold Ctrl+Super with it (the
-- touchpad shortcut of another system): xkb reads it as XF86TouchpadToggle where udev's
-- hwdb maps it to F21 (the Galaxy Book's Fn+F5, root/etc/udev/hwdb.d), and as F24 where
-- the firmware sends F24. restore runs on every config load, which forgets the state.
key("touchpad.toggle", { "XF86TouchpadToggle", "CTRL + SUPER + XF86TouchpadToggle", "CTRL + SUPER + F24" },
    "Toggle touchpad", "osd-touchpad", "mars-toggle-touchpad", { locked = true })
key("touchpad.on", "XF86TouchpadOn", "Touchpad on", "osd-touchpad", "mars-toggle-touchpad on", { locked = true })
key("touchpad.off", "XF86TouchpadOff", "Touchpad off", "osd-touchpad", "mars-toggle-touchpad off", { locked = true })
hl.exec_cmd("mars-toggle-touchpad restore")

-- The camera key turns every camera off and on (the system camera service, src/mars-camera),
-- as the Galaxy Book's Fn+F11 does through mars-fn-keys; the camera-access keys that say on or
-- off set it so. Without the service it only says the camera can't be switched off.
key("media.camera", { "XF86WebCam", "XF86CameraAccessToggle" }, "Toggle camera", "", "mars-toggle-camera",
    { locked = true })
key("media.camera-on", "XF86CameraAccessEnable", "Camera on", "", "mars-toggle-camera on", { locked = true })
key("media.camera-off", "XF86CameraAccessDisable", "Camera off", "", "mars-toggle-camera off", { locked = true })

-- The screens key (Fn+F7 on many laptops, a picture of a screen) opens how the screens are
-- arranged.
key("shell.arrange-screens", "XF86Display", "Arrange screens", "", "mars-shell open settings arrangement", {})

-- XF86RFKill (airplane mode) has no bind: the kernel's rfkill-input turns every radio off
-- and on by itself, and a bind would flip them back.

-- Requires playerctl
key("media.next", "XF86AudioNext", "Next track", "media-next", "mars-osd player next", { locked = true })
key("media.pause", "XF86AudioPause", "Pause", "media-play", "mars-osd player play-pause", { locked = true })
key("media.play", "XF86AudioPlay", "Play", "media-play", "mars-osd player play-pause", { locked = true })
key("media.previous", "XF86AudioPrev", "Previous track", "media-previous", "mars-osd player previous", { locked = true })

-- Lid: suspend, or clamshell mode when an external monitor is connected.
-- mars-clamshell reads the real lid state, so both edges run the same thing.
hl.bind("switch:on:Lid Switch", hl.dsp.exec_cmd("mars-clamshell lid"), { locked = true })
hl.bind("switch:off:Lid Switch", hl.dsp.exec_cmd("mars-clamshell lid"), { locked = true })

-- Power key -> suspend (hypridle locks before sleep). logind would power off by
-- default; autostart.lua holds a handle-power-key inhibitor so it ignores the key.
hl.bind("XF86PowerOff", hl.dsp.exec_cmd("mars-sleep"), { id = "media.sleep", locked = true, description = "Sleep", demo = "sleep" })
